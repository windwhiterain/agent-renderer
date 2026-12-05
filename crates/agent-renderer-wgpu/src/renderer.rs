use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::mpsc;

use agent_renderer_core::{
    BufferId, ColorAttachment, DepthAttachment, DrawPass, Graph, IndexFormat, LoadOp, Pass,
    PipelineId, RenderError, Resources, Target, TextureId, UniformBinding,
};

use crate::cache::{CachedBuffer, CachedTexture, sync_buffers, sync_textures, texture_format};
use crate::pipeline::PipelineCache;

/// A caller-owned realtime output, normally a swapchain texture view.
pub struct SurfaceTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct UniformKey {
    binding: u32,
    buffer: BufferId,
    version: u64,
    offset: u64,
    size: Option<u64>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct BindGroupKey {
    pipeline: PipelineId,
    generation: u64,
    index: usize,
    entries: Vec<UniformKey>,
}

/// A persistent wgpu renderer. GPU resources are retained until their CPU version changes.
pub struct WgpuRenderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    buffers: HashMap<BufferId, CachedBuffer>,
    textures: HashMap<TextureId, CachedTexture>,
    pipelines: PipelineCache,
    bind_groups: HashMap<BindGroupKey, wgpu::BindGroup>,
}

impl WgpuRenderer {
    pub async fn new() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|_| RenderError::Backend("no wgpu adapter is available".into()))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("agent-renderer device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
                experimental_features: wgpu::ExperimentalFeatures::default(),
            })
            .await
            .map_err(|error| RenderError::Backend(error.to_string()))?;
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            buffers: HashMap::new(),
            textures: HashMap::new(),
            pipelines: PipelineCache::new(),
            bind_groups: HashMap::new(),
        })
    }

    pub fn instance(&self) -> &wgpu::Instance {
        &self.instance
    }

    pub fn adapter(&self) -> &wgpu::Adapter {
        &self.adapter
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Creates or updates GPU resources after a structural resource change.
    pub fn prepare(&mut self, resources: &Resources) -> Result<(), RenderError> {
        self.sync_resources(resources)
    }

    /// Updates a persistent uniform buffer without allocating or replacing it.
    pub fn update_uniform(&mut self, id: BufferId, bytes: &[u8]) -> Result<(), RenderError> {
        let buffer = self.buffers.get(&id).ok_or(RenderError::MissingResource {
            kind: "uniform buffer",
            id: id.0,
        })?;
        if bytes.len() as u64 > buffer.buffer.size() {
            return Err(RenderError::IncompatibleResource {
                kind: "uniform buffer",
                id: id.0,
            });
        }
        self.queue.write_buffer(&buffer.buffer, 0, bytes);
        Ok(())
    }

    /// Renders a graph into a realtime target without reading pixels back.
    pub fn render_surface(
        &mut self,
        graph: &Graph,
        resources: &Resources,
        target: &SurfaceTarget<'_>,
    ) -> Result<(), RenderError> {
        graph.validate(resources)?;
        validate_extent(target.width, target.height)?;
        self.sync_resources(resources)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("agent-renderer frame"),
            });
        for pass in &graph.passes {
            match pass {
                Pass::Clear {
                    color_targets,
                    depth,
                } => self.clear_pass(
                    &mut encoder,
                    color_targets,
                    depth.as_ref(),
                    resources,
                    target,
                )?,
                Pass::Draw(draw) => self.draw_pass(&mut encoder, draw, resources, target)?,
            }
        }
        self.queue.submit(Some(encoder.finish()));
        Ok(())
    }

    /// Renders the same graph offscreen and returns PNG bytes.
    pub fn render_png(
        &mut self,
        graph: &Graph,
        resources: &Resources,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        validate_extent(width, height)?;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("agent-renderer still output"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.render_surface(
            graph,
            resources,
            &SurfaceTarget {
                view: &view,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                width,
                height,
            },
        )?;
        let bytes_per_row = width
            .checked_mul(4)
            .ok_or_else(|| RenderError::Backend("still image row size overflows".into()))?;
        let padded = bytes_per_row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("agent-renderer still readback"),
            size: u64::from(padded) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("agent-renderer still readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));
        let (sender, receiver) = mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| {
                RenderError::Backend(format!("waiting for still readback failed: {error}"))
            })?;
        receiver
            .recv()
            .map_err(|_| RenderError::Backend("still readback did not complete".into()))?
            .map_err(|error| {
                RenderError::Backend(format!("mapping still readback failed: {error:?}"))
            })?;
        let mapped = buffer.slice(..).get_mapped_range().map_err(|error| {
            RenderError::Backend(format!("reading still readback failed: {error:?}"))
        })?;
        let mut pixels = Vec::with_capacity(bytes_per_row as usize * height as usize);
        for row in 0..height as usize {
            let start = row * padded as usize;
            let end = start + bytes_per_row as usize;
            pixels.extend_from_slice(mapped.get(start..end).ok_or_else(|| {
                RenderError::Backend("still readback row is shorter than its extent".into())
            })?);
        }
        drop(mapped);
        buffer.unmap();
        encode_png(width, height, &pixels)
    }

    fn sync_resources(&mut self, resources: &Resources) -> Result<(), RenderError> {
        sync_buffers(&self.device, &self.queue, resources, &mut self.buffers)?;
        sync_textures(&self.device, resources, &mut self.textures)
    }

    fn resolve_color(
        &self,
        target: Target,
        output: &SurfaceTarget<'_>,
        resources: &Resources,
    ) -> Result<(wgpu::TextureView, wgpu::TextureFormat), RenderError> {
        match target {
            Target::Surface => Ok((output.view.clone(), output.format)),
            Target::Texture(id) => {
                let entry = self.textures.get(&id).ok_or(RenderError::MissingResource {
                    kind: "colour target",
                    id: id.0,
                })?;
                Ok((
                    entry.view.clone(),
                    texture_format(resources.texture(id)?.format),
                ))
            }
        }
    }

    fn resolve_depth(
        &self,
        depth: &DepthAttachment,
    ) -> Result<(wgpu::TextureView, wgpu::TextureFormat), RenderError> {
        let entry = self
            .textures
            .get(&depth.target)
            .ok_or(RenderError::MissingResource {
                kind: "depth target",
                id: depth.target.0,
            })?;
        Ok((entry.view.clone(), entry.texture.format()))
    }

    fn clear_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        color_targets: &[ColorAttachment],
        depth: Option<&DepthAttachment>,
        resources: &Resources,
        output: &SurfaceTarget<'_>,
    ) -> Result<(), RenderError> {
        let resolved = color_targets
            .iter()
            .map(|attachment| self.resolve_color(attachment.target, output, resources))
            .collect::<Result<Vec<_>, _>>()?;
        let color_attachments = resolved
            .iter()
            .zip(color_targets)
            .map(|((view, _), attachment)| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_color(attachment.load, attachment.clear_value),
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect::<Vec<_>>();
        let resolved_depth = depth
            .map(|attachment| self.resolve_depth(attachment))
            .transpose()?;
        let depth_attachment = match (resolved_depth.as_ref(), depth) {
            (Some((view, _)), Some(attachment)) => Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: load_depth(attachment.load, attachment.clear_value),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            _ => None,
        };
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("agent-renderer clear"),
            color_attachments: &color_attachments,
            depth_stencil_attachment: depth_attachment,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        }));
        Ok(())
    }

    fn draw_pass(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        draw: &DrawPass,
        resources: &Resources,
        output: &SurfaceTarget<'_>,
    ) -> Result<(), RenderError> {
        let resolved_color = draw
            .color_targets
            .iter()
            .map(|attachment| self.resolve_color(attachment.target, output, resources))
            .collect::<Result<Vec<_>, _>>()?;
        let color_formats = resolved_color
            .iter()
            .map(|(_, format)| *format)
            .collect::<Vec<_>>();
        let resolved_depth = draw
            .depth
            .as_ref()
            .map(|attachment| self.resolve_depth(attachment))
            .transpose()?;
        let depth_format = resolved_depth.as_ref().map(|(_, format)| *format);
        let pipeline_spec = resources.pipeline(draw.pipeline)?;
        let cached = self.pipelines.get_or_create(
            &self.device,
            draw.pipeline,
            pipeline_spec,
            &color_formats,
            depth_format,
        )?;
        let bind_groups = self.resolve_bind_groups(draw, &cached)?;
        let color_attachments = resolved_color
            .iter()
            .zip(&draw.color_targets)
            .map(|((view, _), attachment)| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load_color(attachment.load, attachment.clear_value),
                        store: wgpu::StoreOp::Store,
                    },
                })
            })
            .collect::<Vec<_>>();
        let depth_attachment = match (resolved_depth.as_ref(), draw.depth.as_ref()) {
            (Some((view, _)), Some(attachment)) => Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: load_depth(attachment.load, attachment.clear_value),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            _ => None,
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("agent-renderer draw"),
            color_attachments: &color_attachments,
            depth_stencil_attachment: depth_attachment,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&cached.pipeline);
        for (index, bind_group) in bind_groups.iter().enumerate() {
            pass.set_bind_group(index as u32, bind_group, &[]);
        }
        for binding in &draw.vertex_buffers {
            let buffer = self
                .buffers
                .get(&binding.buffer)
                .ok_or(RenderError::MissingResource {
                    kind: "vertex buffer",
                    id: binding.buffer.0,
                })?;
            pass.set_vertex_buffer(binding.slot, buffer.buffer.slice(..));
        }
        if let Some(indices) = draw.index {
            let index_buffer =
                self.buffers
                    .get(&indices.buffer)
                    .ok_or(RenderError::MissingResource {
                        kind: "index buffer",
                        id: indices.buffer.0,
                    })?;
            pass.set_index_buffer(index_buffer.buffer.slice(..), index_format(indices.format));
            if indices.count > 0 {
                pass.draw_indexed(0..indices.count, 0, 0..draw.instance_count);
            }
        } else if draw.vertex_count > 0 {
            pass.draw(0..draw.vertex_count, 0..draw.instance_count);
        }
        Ok(())
    }

    fn resolve_bind_groups(
        &mut self,
        draw: &DrawPass,
        pipeline: &crate::pipeline::CachedPipeline,
    ) -> Result<Vec<wgpu::BindGroup>, RenderError> {
        let mut groups = Vec::with_capacity(draw.bind_groups.len());
        for (index, group) in draw.bind_groups.iter().enumerate() {
            let layout = pipeline.bind_group_layouts.get(index).ok_or_else(|| {
                RenderError::InvalidGraph(format!("pipeline has no bind group layout {index}"))
            })?;
            let entries = group
                .entries
                .iter()
                .map(|entry| self.uniform_key(entry))
                .collect::<Result<Vec<_>, _>>()?;
            let key = BindGroupKey {
                pipeline: draw.pipeline,
                generation: pipeline.generation,
                index,
                entries,
            };
            let bind_group = if let Some(bind_group) = self.bind_groups.get(&key) {
                bind_group.clone()
            } else {
                let bind_group = self.create_bind_group(draw, index, group, layout)?;
                self.bind_groups.retain(|existing, _| {
                    existing.pipeline != draw.pipeline
                        || existing.index != index
                        || existing.entries == key.entries
                });
                self.bind_groups.insert(key, bind_group.clone());
                bind_group
            };
            groups.push(bind_group);
        }
        Ok(groups)
    }

    fn uniform_key(&self, entry: &UniformBinding) -> Result<UniformKey, RenderError> {
        let buffer = self
            .buffers
            .get(&entry.buffer)
            .ok_or(RenderError::MissingResource {
                kind: "uniform buffer",
                id: entry.buffer.0,
            })?;
        Ok(UniformKey {
            binding: entry.binding,
            buffer: entry.buffer,
            version: buffer.version,
            offset: entry.offset,
            size: entry.size,
        })
    }

    fn create_bind_group(
        &self,
        draw: &DrawPass,
        index: usize,
        group: &agent_renderer_core::BindGroupBinding,
        layout: &wgpu::BindGroupLayout,
    ) -> Result<wgpu::BindGroup, RenderError> {
        let entries = group
            .entries
            .iter()
            .map(|entry| {
                let buffer =
                    self.buffers
                        .get(&entry.buffer)
                        .ok_or(RenderError::MissingResource {
                            kind: "uniform buffer",
                            id: entry.buffer.0,
                        })?;
                Ok(wgpu::BindGroupEntry {
                    binding: entry.binding,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer.buffer,
                        offset: entry.offset,
                        size: entry.size.and_then(NonZeroU64::new),
                    }),
                })
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        Ok(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(&format!(
                "agent-renderer pipeline {} bind group {index}",
                draw.pipeline.0
            )),
            layout,
            entries: &entries,
        }))
    }
}

fn validate_extent(width: u32, height: u32) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::InvalidGraph(
            "render target dimensions must be greater than zero".into(),
        ));
    }
    Ok(())
}

fn load_color(load: LoadOp, color: [f32; 4]) -> wgpu::LoadOp<wgpu::Color> {
    match load {
        LoadOp::Clear => wgpu::LoadOp::Clear(wgpu::Color {
            r: f64::from(color[0]),
            g: f64::from(color[1]),
            b: f64::from(color[2]),
            a: f64::from(color[3]),
        }),
        LoadOp::Load => wgpu::LoadOp::Load,
    }
}

fn load_depth(load: LoadOp, depth: f32) -> wgpu::LoadOp<f32> {
    match load {
        LoadOp::Clear => wgpu::LoadOp::Clear(depth),
        LoadOp::Load => wgpu::LoadOp::Load,
    }
}

fn index_format(format: IndexFormat) -> wgpu::IndexFormat {
    match format {
        IndexFormat::Uint16 => wgpu::IndexFormat::Uint16,
        IndexFormat::Uint32 => wgpu::IndexFormat::Uint32,
    }
}

fn encode_png(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, RenderError> {
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|error| RenderError::Png(error.to_string()))?;
        writer
            .write_image_data(pixels)
            .map_err(|error| RenderError::Png(error.to_string()))?;
        writer
            .finish()
            .map_err(|error| RenderError::Png(error.to_string()))?;
    }
    Ok(data)
}
