use std::collections::HashMap;

use agent_renderer_core::{
    BlendMode, CompareFunction, PipelineId, PipelineSpec, PrimitiveTopology, RenderError,
    VertexAttribute, VertexFormat,
};
#[derive(Clone)]
pub struct CachedPipeline {
    pub pipeline: wgpu::RenderPipeline,
    pub bind_group_layout: wgpu::BindGroupLayout,
    pub vertex_stride: u64,
    pub generation: u64,
}

pub struct PipelineCache {
    modules: HashMap<String, wgpu::ShaderModule>,
    pipelines: HashMap<(PipelineId, wgpu::TextureFormat), (PipelineSpec, CachedPipeline)>,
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
        format: wgpu::TextureFormat,
    ) -> Result<CachedPipeline, RenderError> {
        let key = (id, format);
        if let Some((cached_spec, pipeline)) = self.pipelines.get(&key) {
            if cached_spec == spec {
                return Ok(pipeline.clone());
            }
        }
        let mut pipeline = self.create(device, id, spec, format)?;
        pipeline.generation = self.next_generation;
        self.next_generation = self.next_generation.saturating_add(1);
        self.pipelines.insert(key, (spec.clone(), pipeline.clone()));
        Ok(pipeline)
    }

    fn create(
        &mut self,
        device: &wgpu::Device,
        id: PipelineId,
        spec: &PipelineSpec,
        format: wgpu::TextureFormat,
    ) -> Result<CachedPipeline, RenderError> {
        if spec.sample_count != 1 {
            return Err(RenderError::Backend(format!(
                "pipeline {} requests {} samples; this backend currently resolves one sample",
                id.0, spec.sample_count
            )));
        }
        let vertex = self.module(device, &spec.vertex_shader, "vertex")?;
        let fragment = self.module(device, &spec.fragment_shader, "fragment")?;
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(&format!("agent-renderer pipeline {} layout", id.0)),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&format!("agent-renderer pipeline {} pipeline layout", id.0)),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let stride = vertex_stride(&spec.vertex_attributes)?;
        let attributes = spec
            .vertex_attributes
            .iter()
            .map(|attribute| wgpu::VertexAttribute {
                shader_location: attribute.location,
                offset: u64::from(attribute.offset),
                format: vertex_format(attribute.format),
            })
            .collect::<Vec<_>>();
        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: stride,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &attributes,
        };
        let color_targets = [Some(wgpu::ColorTargetState {
            format,
            blend: blend(spec.blend),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let depth_stencil = spec.depth.map(|depth| wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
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
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(vertex_layout)],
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
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &color_targets,
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(CachedPipeline {
            pipeline,
            bind_group_layout,
            vertex_stride: stride,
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

fn vertex_stride(attributes: &[VertexAttribute]) -> Result<u64, RenderError> {
    let mut stride = 0u64;
    for attribute in attributes {
        let end = u64::from(attribute.offset)
            .checked_add(vertex_size(attribute.format))
            .ok_or_else(|| RenderError::InvalidGraph("vertex attribute offset overflows".into()))?;
        stride = stride.max(end);
    }
    if stride == 0 {
        return Err(RenderError::InvalidGraph(
            "a draw pipeline needs at least one vertex attribute".into(),
        ));
    }
    Ok(stride)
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
