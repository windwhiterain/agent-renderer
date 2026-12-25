use std::collections::HashMap;
use std::num::NonZeroU64;
use std::sync::mpsc;

use agent_renderer_core::{
    BufferId, ColorAttachment, DepthAttachment, DrawPass, Graph, IndexFormat, LoadOp, Pass,
    PipelineId, RenderError, Resources, Target, TextureId, UniformBinding,
};

use crate::cache::{
    BufferSync, CachedBuffer, CachedTexture, sync_buffers, sync_textures, texture_format,
};
use crate::pipeline::PipelineCache;

/// A caller-owned realtime output, normally a swapchain texture view.
pub struct SurfaceTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub width: u32,
    pub height: u32,
}

/// One uniform binding as a bind group sees it.
///
/// The key deliberately holds the buffer's identity version and not its content
/// revision: rewriting a buffer's bytes leaves the `wgpu::Buffer` handle in place,
/// so the bind group built against it stays valid.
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
    last_buffer_sync: BufferSync,
    bind_groups_created: u64,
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
            last_buffer_sync: BufferSync::default(),
            bind_groups_created: 0,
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

    /// Reports what the most recent resource sync did to the GPU buffer set.
    ///
    /// A frame that only wrote buffer contents through
    /// [`Resources::write_buffer`] reports `recreated == 0`: every GPU buffer and
    /// every bind group survived the frame.
    pub fn last_buffer_sync(&self) -> BufferSync {
        self.last_buffer_sync
    }

    /// How many bind groups this renderer has built since it started.
    ///
    /// A frame that rewrote buffer contents instead of replacing buffers leaves
    /// this count alone, because the cached bind groups stay valid.
    pub fn bind_groups_created(&self) -> u64 {
        self.bind_groups_created
    }

    /// Reads a tightly packed RGBA8 rectangle from a retained texture.
    ///
    /// The texture must have been created with `TextureUsage::copy_src` and
    /// must have completed its most recent render before this call.
    pub fn read_texture(
        &self,
        id: TextureId,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let cached = self.textures.get(&id).ok_or(RenderError::MissingResource {
            kind: "texture",
            id: id.0,
        })?;
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidGraph(
                "texture readback dimensions must be greater than zero".into(),
            ));
        }
        let texture_width = cached.texture.width();
        let texture_height = cached.texture.height();
        if x > texture_width
            || y > texture_height
            || width > texture_width - x
            || height > texture_height - y
        {
            return Err(RenderError::InvalidGraph(
                "texture readback rectangle is out of bounds".into(),
            ));
        }
        if !cached
            .texture
            .usage()
            .contains(wgpu::TextureUsages::COPY_SRC)
        {
            return Err(RenderError::IncompatibleResource {
                kind: "texture without copy_src usage",
                id: id.0,
            });
        }
        if !matches!(
            cached.texture.format(),
            wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb
        ) {
            return Err(RenderError::IncompatibleResource {
                kind: "non-RGBA8 texture",
                id: id.0,
            });
        }

        let bytes_per_row = width.checked_mul(4).ok_or_else(|| {
            RenderError::InvalidGraph("texture readback row size overflows".into())
        })?;
        let padded_row = bytes_per_row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("agent-renderer texture readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("agent-renderer texture readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &cached.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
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
                RenderError::Backend(format!("waiting for texture readback failed: {error}"))
            })?;
        receiver
            .recv()
            .map_err(|_| RenderError::Backend("texture readback did not complete".into()))?
            .map_err(|error| {
                RenderError::Backend(format!("mapping texture readback failed: {error:?}"))
            })?;

        let mapped = buffer.slice(..).get_mapped_range().map_err(|error| {
            RenderError::Backend(format!("reading texture readback failed: {error:?}"))
        })?;
        let mut bytes = Vec::with_capacity(bytes_per_row as usize * height as usize);
        for row in 0..height as usize {
            let start = row * padded_row as usize;
            bytes.extend_from_slice(&mapped[start..start + bytes_per_row as usize]);
        }
        drop(mapped);
        buffer.unmap();
        Ok(bytes)
    }

    /// Writes a uniform's bytes straight into an existing GPU buffer.
    ///
    /// Low-level escape hatch: it skips [`Resources`] entirely, so the CPU mirror
    /// keeps the old bytes and any later rebuild of this buffer uploads stale
    /// data. Frame loops should call [`Resources::write_buffer`] and let the next
    /// render upload the change, which keeps the buffer's identity and its bind
    /// groups intact.
    pub fn update_uniform(&mut self, id: BufferId, bytes: &[u8]) -> Result<(), RenderError> {
        let buffer = self.buffers.get(&id).ok_or(RenderError::MissingResource {
            kind: "buffer",
            id: id.0,
        })?;
        if bytes.len() as u64 > buffer.buffer.size() {
            return Err(RenderError::IncompatibleResource {
                kind: "buffer",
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
        self.last_buffer_sync =
            sync_buffers(&self.device, &self.queue, resources, &mut self.buffers)?;
        sync_textures(&self.device, resources, &mut self.textures)?;
        self.prune_bind_groups();
        Ok(())
    }

    /// Drops cached bind groups that can never be reused again.
    ///
    /// A bind group is stale when a buffer it names is gone or now carries a
    /// different identity version, or when the pipeline it was built from has
    /// been recompiled since. Everything else stays, because many draws may name
    /// the same pipeline and group index with different buffers: each of them
    /// owns its own cached group, and inserting one must not evict another.
    fn prune_bind_groups(&mut self) {
        let buffers = &self.buffers;
        let pipelines = &self.pipelines;
        self.bind_groups.retain(|key, _| {
            pipelines.is_live(key.pipeline, key.generation)
                && key.entries.iter().all(|entry| {
                    buffers
                        .get(&entry.buffer)
                        .is_some_and(|cached| cached.version == entry.version)
                })
        });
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
                self.bind_groups_created = self.bind_groups_created.saturating_add(1);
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
                kind: "buffer",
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
                            kind: "buffer",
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

#[cfg(test)]
mod tests {
    use super::*;
    use agent_renderer_core::{
        BindGroupBinding, BindGroupLayoutEntry, BindGroupLayoutSpec, BlendMode, BufferBindingType,
        BufferUsage, ColorAttachment, Graph, LoadOp, Pass, PipelineSpec, PrimitiveTopology,
        ShaderStages, Target, TextureFormat, TextureUsage, UniformBinding,
    };

    const FRAME_SIZE: u32 = 4;
    const UNIFORM: BufferId = BufferId::new(1);
    const PIPELINE: PipelineId = PipelineId::new(1);
    const OUTPUT: TextureId = TextureId::new(1);

    /// A full-screen triangle painted with one uniform colour.
    const TINT_SHADER: &str = r#"
struct Tint {
    colour: vec4<f32>,
};

@group(0) @binding(0) var<uniform> tint: Tint;

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(corners[index], 0.0, 1.0);
}

@fragment
fn fragment_main() -> @location(0) vec4<f32> {
    return tint.colour;
}
"#;

    fn tint(red: f32, green: f32, blue: f32) -> [u8; 16] {
        let mut bytes = [0u8; 16];
        bytes[0..4].copy_from_slice(&red.to_ne_bytes());
        bytes[4..8].copy_from_slice(&green.to_ne_bytes());
        bytes[8..12].copy_from_slice(&blue.to_ne_bytes());
        bytes[12..16].copy_from_slice(&1.0f32.to_ne_bytes());
        bytes
    }

    fn scene() -> Graph {
        Graph {
            passes: vec![Pass::Draw(DrawPass {
                pipeline: PIPELINE,
                vertex_buffers: Vec::new(),
                index: None,
                bind_groups: vec![BindGroupBinding {
                    entries: vec![UniformBinding {
                        binding: 0,
                        buffer: UNIFORM,
                        offset: 0,
                        size: Some(16),
                    }],
                }],
                color_targets: vec![ColorAttachment {
                    target: Target::Texture(OUTPUT),
                    load: LoadOp::Clear,
                    clear_value: [0.0, 0.0, 0.0, 1.0],
                }],
                depth: None,
                vertex_count: 3,
                instance_count: 1,
            })],
        }
    }

    /// The one pipeline every test draw uses.
    fn tint_pipeline() -> PipelineSpec {
        PipelineSpec {
            vertex_shader: TINT_SHADER.to_owned(),
            fragment_shader: TINT_SHADER.to_owned(),
            vertex_entry_point: "vertex_main".to_owned(),
            fragment_entry_point: "fragment_main".to_owned(),
            vertex_buffer_layouts: Vec::new(),
            bind_group_layouts: vec![BindGroupLayoutSpec {
                entries: vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    binding_type: BufferBindingType::Uniform,
                    min_binding_size: Some(16),
                }],
            }],
            topology: PrimitiveTopology::TriangleList,
            depth: None,
            color_target_blends: vec![BlendMode::Opaque],
        }
    }

    fn resources_with(colour: [u8; 16]) -> Resources {
        let mut resources = Resources::default();
        resources.insert_buffer(UNIFORM, colour.to_vec(), BufferUsage::UNIFORM);
        resources.insert_texture(
            OUTPUT,
            FRAME_SIZE,
            FRAME_SIZE,
            TextureFormat::Rgba8Unorm,
            TextureUsage::STILL_OUTPUT,
        );
        resources.insert_pipeline(PIPELINE, tint_pipeline());
        resources
    }

    /// Renders one frame into the output texture and reports the buffer sync.
    fn render(renderer: &mut WgpuRenderer, graph: &Graph, resources: &Resources) -> BufferSync {
        renderer.prepare(resources).expect("prepare resources");
        let sync = renderer.last_buffer_sync();
        let view = renderer
            .textures
            .get(&OUTPUT)
            .expect("output texture")
            .view
            .clone();
        let target = SurfaceTarget {
            view: &view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: FRAME_SIZE,
            height: FRAME_SIZE,
        };
        renderer
            .render_surface(graph, resources, &target)
            .expect("surface render");
        sync
    }

    /// Prepares the resources, renders one frame, and reads the top-left texel.
    ///
    /// Returns what the buffer sync did, which is the part these tests watch.
    fn frame(
        renderer: &mut WgpuRenderer,
        graph: &Graph,
        resources: &Resources,
    ) -> (BufferSync, [u8; 4]) {
        let sync = render(renderer, graph, resources);
        let texels = renderer.read_texture(OUTPUT, 0, 0, 1, 1).expect("readback");
        (sync, [texels[0], texels[1], texels[2], texels[3]])
    }

    #[test]
    fn a_content_revision_keeps_the_gpu_buffer_and_the_bind_group() {
        let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let graph = scene();
        let mut resources = resources_with(tint(1.0, 0.0, 0.0));

        assert_eq!(
            frame(&mut renderer, &graph, &resources),
            (
                BufferSync {
                    recreated: 1,
                    rewritten: 0
                },
                [255, 0, 0, 255]
            )
        );
        assert_eq!(renderer.bind_groups_created(), 1);

        for (colour, expected) in [
            (tint(0.0, 1.0, 0.0), [0, 255, 0, 255]),
            (tint(0.0, 0.0, 1.0), [0, 0, 255, 255]),
        ] {
            resources.write_buffer(UNIFORM, &colour).unwrap();
            let (sync, pixels) = frame(&mut renderer, &graph, &resources);
            assert_eq!(
                sync,
                BufferSync {
                    recreated: 0,
                    rewritten: 1
                },
                "a content revision must not rebuild the GPU buffer"
            );
            assert_eq!(pixels, expected, "the rewritten bytes must reach the GPU");
            assert_eq!(
                renderer.bind_groups_created(),
                1,
                "a content revision must keep the cached bind group"
            );
            assert_eq!(renderer.bind_groups.len(), 1);
        }

        resources.insert_buffer(UNIFORM, tint(1.0, 1.0, 1.0).to_vec(), BufferUsage::UNIFORM);
        let (sync, pixels) = frame(&mut renderer, &graph, &resources);
        assert_eq!(pixels, [255, 255, 255, 255]);
        assert_eq!(
            sync,
            BufferSync {
                recreated: 1,
                rewritten: 0
            },
            "a new identity version does rebuild the GPU buffer"
        );
        assert_eq!(
            renderer.bind_groups_created(),
            2,
            "a new identity version invalidates the cached bind group"
        );
    }

    #[test]
    fn a_second_resource_set_replaces_the_gpu_buffer() {
        let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let graph = scene();
        let first = resources_with(tint(1.0, 0.0, 0.0));
        let (_, pixels) = frame(&mut renderer, &graph, &first);
        assert_eq!(pixels, [255, 0, 0, 255]);

        // A reloaded scene arrives as a brand new resource set that happens to use
        // the same ids; the renderer must not mistake it for what it already has.
        let second = resources_with(tint(0.0, 0.0, 1.0));
        let (sync, pixels) = frame(&mut renderer, &graph, &second);
        assert_eq!(
            sync,
            BufferSync {
                recreated: 1,
                rewritten: 0
            },
            "a buffer from another resource set must be rebuilt, not reused"
        );
        assert_eq!(pixels, [0, 0, 255, 255]);
    }

    /// A scene shaped like a skinned character: many draws, one pipeline, one
    /// bind group index, and a separate uniform buffer per draw.
    fn many_draws(count: u32) -> (Graph, Resources, Vec<BufferId>) {
        let mut resources = Resources::default();
        resources.insert_texture(
            OUTPUT,
            FRAME_SIZE,
            FRAME_SIZE,
            TextureFormat::Rgba8Unorm,
            TextureUsage::STILL_OUTPUT,
        );
        resources.insert_pipeline(PIPELINE, tint_pipeline());
        let mut passes = Vec::new();
        let mut tints = Vec::new();
        for index in 0..count {
            let buffer = BufferId::new(100 + index);
            resources.insert_buffer(buffer, tint(1.0, 0.0, 0.0).to_vec(), BufferUsage::UNIFORM);
            tints.push(buffer);
            passes.push(Pass::Draw(DrawPass {
                pipeline: PIPELINE,
                vertex_buffers: Vec::new(),
                index: None,
                bind_groups: vec![BindGroupBinding {
                    entries: vec![UniformBinding {
                        binding: 0,
                        buffer,
                        offset: 0,
                        size: Some(16),
                    }],
                }],
                color_targets: vec![ColorAttachment {
                    target: Target::Texture(OUTPUT),
                    load: if index == 0 {
                        LoadOp::Clear
                    } else {
                        LoadOp::Load
                    },
                    clear_value: [0.0, 0.0, 0.0, 1.0],
                }],
                depth: None,
                vertex_count: 3,
                instance_count: 1,
            }));
        }
        (Graph { passes }, resources, tints)
    }

    #[test]
    fn draws_sharing_a_pipeline_keep_their_own_bind_groups() {
        let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let (graph, resources, tints) = many_draws(8);

        render(&mut renderer, &graph, &resources);
        assert_eq!(
            renderer.bind_groups_created(),
            8,
            "every draw owns a bind group, none evicts another"
        );
        assert_eq!(renderer.bind_groups.len(), tints.len());

        for _ in 0..2 {
            render(&mut renderer, &graph, &resources);
            assert_eq!(
                renderer.bind_groups_created(),
                8,
                "once cached, a later frame builds no bind group at all"
            );
            assert_eq!(renderer.bind_groups.len(), tints.len());
        }
    }

    #[test]
    fn only_the_bind_groups_that_lost_a_buffer_are_rebuilt() {
        let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let (graph, mut resources, tints) = many_draws(8);
        render(&mut renderer, &graph, &resources);
        assert_eq!(renderer.bind_groups_created(), 8);

        // Replace one buffer's identity, as a re-upload of a single mesh would.
        resources.insert_buffer(tints[3], tint(0.0, 1.0, 0.0).to_vec(), BufferUsage::UNIFORM);
        let sync = render(&mut renderer, &graph, &resources);
        assert_eq!(
            sync,
            BufferSync {
                recreated: 1,
                rewritten: 0
            }
        );
        assert_eq!(
            renderer.bind_groups_created(),
            9,
            "only the bind group naming the replaced buffer is rebuilt"
        );
        assert_eq!(
            renderer.bind_groups.len(),
            tints.len(),
            "the stale entry is pruned as the new one is cached"
        );

        // Ten more frames, half of them replacing a buffer: the cache stays bounded
        // by the keys still in use instead of growing with every frame.
        for frame in 0..10 {
            if frame % 2 == 0 {
                let index = (frame / 2 % tints.len()) as usize;
                resources.insert_buffer(
                    tints[index],
                    tint(0.0, 0.0, 1.0).to_vec(),
                    BufferUsage::UNIFORM,
                );
            }
            render(&mut renderer, &graph, &resources);
            assert_eq!(
                renderer.bind_groups.len(),
                tints.len(),
                "frame {frame} kept a stale bind group"
            );
        }
        assert_eq!(
            renderer.bind_groups_created(),
            9 + 5,
            "one rebuild per replaced buffer, and nothing else"
        );
    }

    /// A full-screen triangle whose vertex stage reads its colour out of a
    /// read-only storage buffer. The vertex stage is the one that needs the
    /// backend's `VERTEX_STORAGE` capability, which is what this checks.
    const STORAGE_SHADER: &str = r#"
@group(0) @binding(0) var<storage, read> palette: array<vec4<f32>>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) colour: vec4<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    var output: VertexOutput;
    output.position = vec4<f32>(corners[index], 0.0, 1.0);
    output.colour = palette[0];
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.colour;
}
"#;

    #[test]
    fn a_vertex_stage_can_read_a_read_only_storage_buffer() {
        let Ok(mut renderer) = pollster::block_on(WgpuRenderer::new()) else {
            eprintln!("skipping GPU test: no wgpu adapter");
            return;
        };
        let palette = BufferId::new(7);
        let pipeline = PipelineId::new(7);
        let mut resources = Resources::default();
        resources.insert_buffer(
            palette,
            tint(0.0, 1.0, 0.0).to_vec(),
            BufferUsage::STORAGE,
        );
        resources.insert_texture(
            OUTPUT,
            FRAME_SIZE,
            FRAME_SIZE,
            TextureFormat::Rgba8Unorm,
            TextureUsage::STILL_OUTPUT,
        );
        resources.insert_pipeline(
            pipeline,
            PipelineSpec {
                vertex_shader: STORAGE_SHADER.to_owned(),
                fragment_shader: STORAGE_SHADER.to_owned(),
                vertex_entry_point: "vertex_main".to_owned(),
                fragment_entry_point: "fragment_main".to_owned(),
                vertex_buffer_layouts: Vec::new(),
                bind_group_layouts: vec![BindGroupLayoutSpec {
                    entries: vec![BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX,
                        binding_type: BufferBindingType::Storage { read_only: true },
                        min_binding_size: Some(16),
                    }],
                }],
                topology: PrimitiveTopology::TriangleList,
                depth: None,
                color_target_blends: vec![BlendMode::Opaque],
            },
        );
        let graph = Graph {
            passes: vec![Pass::Draw(DrawPass {
                pipeline,
                vertex_buffers: Vec::new(),
                index: None,
                bind_groups: vec![BindGroupBinding {
                    entries: vec![UniformBinding {
                        binding: 0,
                        buffer: palette,
                        offset: 0,
                        size: Some(16),
                    }],
                }],
                color_targets: vec![ColorAttachment {
                    target: Target::Texture(OUTPUT),
                    load: LoadOp::Clear,
                    clear_value: [0.0, 0.0, 0.0, 1.0],
                }],
                depth: None,
                vertex_count: 3,
                instance_count: 1,
            })],
        };
        graph.validate(&resources).expect("storage binding validates");

        renderer.prepare(&resources).expect("prepare resources");
        let view = renderer.textures.get(&OUTPUT).expect("output").view.clone();
        let target = SurfaceTarget {
            view: &view,
            format: wgpu::TextureFormat::Rgba8Unorm,
            width: FRAME_SIZE,
            height: FRAME_SIZE,
        };
        renderer
            .render_surface(&graph, &resources, &target)
            .expect("storage-backed surface render");
        let texels = renderer.read_texture(OUTPUT, 0, 0, 1, 1).expect("readback");
        assert_eq!(
            [texels[0], texels[1], texels[2], texels[3]],
            [0, 255, 0, 255],
            "the vertex stage read its colour from the storage buffer"
        );
    }
}
