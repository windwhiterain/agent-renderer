use std::collections::HashMap;
use std::num::NonZeroU64;

use agent_renderer_core::{
    BindGroupLayoutSpec, BlendMode, BufferBindingType, CompareFunction, PipelineId, PipelineSpec,
    PrimitiveTopology, RenderError, ShaderStages, VertexBufferLayoutSpec, VertexFormat,
};

#[derive(Clone)]
pub struct CachedPipeline {
    pub pipeline: wgpu::RenderPipeline,
    pub bind_group_layouts: Vec<wgpu::BindGroupLayout>,
    pub generation: u64,
}

pub struct PipelineCache {
    modules: HashMap<String, wgpu::ShaderModule>,
    pipelines: HashMap<
        (
            PipelineId,
            Vec<wgpu::TextureFormat>,
            Option<wgpu::TextureFormat>,
        ),
        (PipelineSpec, CachedPipeline),
    >,
    next_generation: u64,
}

impl PipelineCache {
    pub fn new() -> Self {
        Self {
            modules: HashMap::new(),
            pipelines: HashMap::new(),
            next_generation: 1,
        }
    }

    pub fn get_or_create(
        &mut self,
        device: &wgpu::Device,
        id: PipelineId,
        spec: &PipelineSpec,
        color_formats: &[wgpu::TextureFormat],
        depth_format: Option<wgpu::TextureFormat>,
    ) -> Result<CachedPipeline, RenderError> {
        let key = (id, color_formats.to_vec(), depth_format);
        if let Some((cached_spec, pipeline)) = self.pipelines.get(&key) {
            if cached_spec == spec {
                return Ok(pipeline.clone());
            }
        }
        let mut pipeline = self.create(device, id, spec, color_formats, depth_format)?;
        pipeline.generation = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        self.pipelines.insert(key, (spec.clone(), pipeline.clone()));
        Ok(pipeline)
    }

    /// Whether `generation` is still what `id` compiles to for some target formats.
    ///
    /// One pipeline id can be live at several generations at once, because the
    /// same spec is compiled once per colour/depth format combination.
    pub fn is_live(&self, id: PipelineId, generation: u64) -> bool {
        self.pipelines
            .iter()
            .any(|((cached_id, _, _), (_, pipeline))| {
                *cached_id == id && pipeline.generation == generation
            })
    }

    fn create(
        &mut self,
        device: &wgpu::Device,
        id: PipelineId,
        spec: &PipelineSpec,
        color_formats: &[wgpu::TextureFormat],
        depth_format: Option<wgpu::TextureFormat>,
    ) -> Result<CachedPipeline, RenderError> {
        if color_formats.is_empty() {
            return Err(RenderError::InvalidGraph(
                "a draw pipeline needs at least one colour format".into(),
            ));
        }
        if spec.color_target_blends.len() != color_formats.len() {
            return Err(RenderError::InvalidGraph(
                "pipeline colour blends and attachment formats disagree".into(),
            ));
        }
        if spec.depth.is_some() != depth_format.is_some() {
            return Err(RenderError::InvalidGraph(
                "pipeline depth state and depth attachment disagree".into(),
            ));
        }
        let vertex = self.module(device, &spec.vertex_shader, "vertex")?;
        let fragment = self.module(device, &spec.fragment_shader, "fragment")?;
        let bind_group_layouts = spec
            .bind_group_layouts
            .iter()
            .enumerate()
            .map(|(index, layout)| create_bind_group_layout(device, id, index, layout))
            .collect::<Result<Vec<_>, _>>()?;
        let bind_group_refs = bind_group_layouts.iter().map(Some).collect::<Vec<_>>();
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&format!("agent-renderer pipeline {} pipeline layout", id.0)),
            bind_group_layouts: &bind_group_refs,
            immediate_size: 0,
        });
        let attributes = spec
            .vertex_buffer_layouts
            .iter()
            .map(|layout| {
                layout
                    .attributes
                    .iter()
                    .map(|attribute| wgpu::VertexAttribute {
                        shader_location: attribute.location,
                        offset: attribute.offset,
                        format: vertex_format(attribute.format),
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let vertex_layouts = spec
            .vertex_buffer_layouts
            .iter()
            .zip(&attributes)
            .map(|(layout, attributes)| {
                validate_vertex_layout(layout)?;
                Ok(Some(wgpu::VertexBufferLayout {
                    array_stride: layout.array_stride,
                    step_mode: vertex_step_mode(layout.step_mode),
                    attributes,
                }))
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        let color_targets = color_formats
            .iter()
            .zip(&spec.color_target_blends)
            .map(|(format, blend_mode)| {
                Some(wgpu::ColorTargetState {
                    format: *format,
                    blend: blend(*blend_mode),
                    write_mask: wgpu::ColorWrites::ALL,
                })
            })
            .collect::<Vec<_>>();
        let depth_stencil = spec.depth.map(|depth| wgpu::DepthStencilState {
            format: depth_format.unwrap_or(wgpu::TextureFormat::Depth32Float),
            depth_write_enabled: Some(depth.write_enabled),
            depth_compare: Some(compare(depth.compare)),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(&format!("agent-renderer pipeline {}", id.0)),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &vertex,
                entry_point: Some(&spec.vertex_entry_point),
                compilation_options: Default::default(),
                buffers: &vertex_layouts,
            },
            primitive: wgpu::PrimitiveState {
                topology: topology(spec.topology),
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &fragment,
                entry_point: Some(&spec.fragment_entry_point),
                compilation_options: Default::default(),
                targets: &color_targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(CachedPipeline {
            pipeline,
            bind_group_layouts,
            generation: 0,
        })
    }

    fn module(
        &mut self,
        device: &wgpu::Device,
        source: &str,
        stage: &str,
    ) -> Result<wgpu::ShaderModule, RenderError> {
        if let Some(module) = self.modules.get(source) {
            return Ok(module.clone());
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(&format!("agent-renderer {stage} shader")),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        self.modules.insert(source.to_owned(), module.clone());
        Ok(module)
    }
}

fn create_bind_group_layout(
    device: &wgpu::Device,
    pipeline: PipelineId,
    index: usize,
    spec: &BindGroupLayoutSpec,
) -> Result<wgpu::BindGroupLayout, RenderError> {
    let entries = spec
        .entries
        .iter()
        .map(|entry| wgpu::BindGroupLayoutEntry {
            binding: entry.binding,
            visibility: shader_stages(entry.visibility),
            ty: wgpu::BindingType::Buffer {
                ty: match entry.binding_type {
                    BufferBindingType::Uniform => wgpu::BufferBindingType::Uniform,
                    BufferBindingType::Storage { read_only } => {
                        wgpu::BufferBindingType::Storage { read_only }
                    }
                },
                has_dynamic_offset: false,
                min_binding_size: entry.min_binding_size.and_then(NonZeroU64::new),
            },
            count: None,
        })
        .collect::<Vec<_>>();
    Ok(
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(&format!(
                "agent-renderer pipeline {pipeline:?} bind group {index} layout"
            )),
            entries: &entries,
        }),
    )
}

fn validate_vertex_layout(layout: &VertexBufferLayoutSpec) -> Result<(), RenderError> {
    if layout.array_stride == 0 || layout.attributes.is_empty() {
        return Err(RenderError::InvalidGraph(
            "vertex buffer layout must have a stride and at least one attribute".into(),
        ));
    }
    for attribute in &layout.attributes {
        let end = attribute
            .offset
            .checked_add(vertex_size(attribute.format))
            .ok_or_else(|| RenderError::InvalidGraph("vertex attribute offset overflows".into()))?;
        if end > layout.array_stride {
            return Err(RenderError::InvalidGraph(
                "vertex attribute extends past its buffer stride".into(),
            ));
        }
    }
    Ok(())
}

fn vertex_size(format: VertexFormat) -> u64 {
    match format {
        VertexFormat::Float32 => 4,
        VertexFormat::Float32x2 => 8,
        VertexFormat::Float32x3 => 12,
        VertexFormat::Float32x4 => 16,
    }
}

fn vertex_format(format: VertexFormat) -> wgpu::VertexFormat {
    match format {
        VertexFormat::Float32 => wgpu::VertexFormat::Float32,
        VertexFormat::Float32x2 => wgpu::VertexFormat::Float32x2,
        VertexFormat::Float32x3 => wgpu::VertexFormat::Float32x3,
        VertexFormat::Float32x4 => wgpu::VertexFormat::Float32x4,
    }
}

fn vertex_step_mode(mode: agent_renderer_core::VertexStepMode) -> wgpu::VertexStepMode {
    match mode {
        agent_renderer_core::VertexStepMode::Vertex => wgpu::VertexStepMode::Vertex,
        agent_renderer_core::VertexStepMode::Instance => wgpu::VertexStepMode::Instance,
    }
}

fn topology(topology: PrimitiveTopology) -> wgpu::PrimitiveTopology {
    match topology {
        PrimitiveTopology::PointList => wgpu::PrimitiveTopology::PointList,
        PrimitiveTopology::LineList => wgpu::PrimitiveTopology::LineList,
        PrimitiveTopology::TriangleList => wgpu::PrimitiveTopology::TriangleList,
    }
}

fn compare(compare: CompareFunction) -> wgpu::CompareFunction {
    match compare {
        CompareFunction::Never => wgpu::CompareFunction::Never,
        CompareFunction::Less => wgpu::CompareFunction::Less,
        CompareFunction::Equal => wgpu::CompareFunction::Equal,
        CompareFunction::LessEqual => wgpu::CompareFunction::LessEqual,
        CompareFunction::Greater => wgpu::CompareFunction::Greater,
        CompareFunction::NotEqual => wgpu::CompareFunction::NotEqual,
        CompareFunction::GreaterEqual => wgpu::CompareFunction::GreaterEqual,
        CompareFunction::Always => wgpu::CompareFunction::Always,
    }
}

fn blend(blend: BlendMode) -> Option<wgpu::BlendState> {
    match blend {
        BlendMode::Opaque => None,
        BlendMode::Alpha => Some(wgpu::BlendState::ALPHA_BLENDING),
    }
}

fn shader_stages(stages: ShaderStages) -> wgpu::ShaderStages {
    let mut result = wgpu::ShaderStages::empty();
    if stages.vertex {
        result |= wgpu::ShaderStages::VERTEX;
    }
    if stages.fragment {
        result |= wgpu::ShaderStages::FRAGMENT;
    }
    result
}
