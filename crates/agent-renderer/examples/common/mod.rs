use agent_renderer::{
    BindGroupBinding, BindGroupLayoutEntry, BindGroupLayoutSpec, BlendMode, BufferBindingType,
    BufferId, BufferUsage,
    ColorAttachment, CompareFunction, DepthAttachment, DepthState, DrawPass, Graph, LoadOp,
    PipelineId, PipelineSpec, PrimitiveTopology, Resources, ShaderStages, Target, TextureFormat,
    TextureId, TextureUsage, UniformBinding, VertexAttribute, VertexBufferBinding,
    VertexBufferLayoutSpec, VertexFormat, VertexStepMode,
};
use glam::{Mat4, Vec3};

pub const VERTICES: BufferId = BufferId::new(1);
pub const UNIFORM: BufferId = BufferId::new(2);
pub const DEPTH: TextureId = TextureId::new(3);
pub const AUX_COLOR: TextureId = TextureId::new(4);
pub const PIPELINE: PipelineId = PipelineId::new(1);

const VERTEX_SHADER: &str = r#"
struct Camera {
    view_projection: mat4x4<f32>,
};

@group(1) @binding(3) var<uniform> camera: Camera;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @location(1) auxiliary: vec4<f32>,
};

@vertex
fn vertex_main(
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = camera.view_projection * vec4<f32>(position, 1.0);
    output.color = color;
    return output;
}

@fragment
fn fragment_main(input: VertexOutput) -> FragmentOutput {
    var output: FragmentOutput;
    output.color = vec4<f32>(input.color, 1.0);
    output.auxiliary = vec4<f32>(input.position.xy, 0.0, 1.0);
    return output;
}
"#;

pub fn graph() -> Graph {
    Graph {
        passes: vec![agent_renderer::Pass::Draw(DrawPass {
            pipeline: PIPELINE,
            vertex_buffers: vec![VertexBufferBinding {
                slot: 0,
                buffer: VERTICES,
            }],
            index: None,
            bind_groups: vec![
                BindGroupBinding { entries: vec![] },
                BindGroupBinding {
                    entries: vec![UniformBinding {
                        binding: 3,
                        buffer: UNIFORM,
                        offset: 0,
                        size: None,
                    }],
                },
            ],
            color_targets: vec![
                ColorAttachment {
                    target: Target::Surface,
                    load: LoadOp::Clear,
                    clear_value: [0.035, 0.045, 0.065, 1.0],
                },
                ColorAttachment {
                    target: Target::Texture(AUX_COLOR),
                    load: LoadOp::Clear,
                    clear_value: [0.0, 0.0, 0.0, 1.0],
                },
            ],
            depth: Some(DepthAttachment {
                target: DEPTH,
                load: LoadOp::Clear,
                clear_value: 1.0,
            }),
            vertex_count: 36,
            instance_count: 1,
        })],
    }
}

pub fn resources(width: u32, height: u32) -> Resources {
    let mut resources = Resources::default();
    resources.insert_buffer(VERTICES, cube_bytes(), BufferUsage::VERTEX);
    resources.insert_buffer(UNIFORM, vec![0; 64], BufferUsage::UNIFORM);
    resources.insert_texture(
        DEPTH,
        width,
        height,
        TextureFormat::Depth32Float,
        TextureUsage::RENDER_ATTACHMENT,
    );
    resources.insert_texture(
        AUX_COLOR,
        width,
        height,
        TextureFormat::Rgba8UnormSrgb,
        TextureUsage::RENDER_ATTACHMENT,
    );
    resources.insert_pipeline(
        PIPELINE,
        PipelineSpec {
            vertex_shader: VERTEX_SHADER.to_owned(),
            fragment_shader: VERTEX_SHADER.to_owned(),
            vertex_entry_point: "vertex_main".to_owned(),
            fragment_entry_point: "fragment_main".to_owned(),
            vertex_buffer_layouts: vec![VertexBufferLayoutSpec {
                array_stride: 24,
                step_mode: VertexStepMode::Vertex,
                attributes: vec![
                    VertexAttribute {
                        location: 0,
                        format: VertexFormat::Float32x3,
                        offset: 0,
                    },
                    VertexAttribute {
                        location: 1,
                        format: VertexFormat::Float32x3,
                        offset: 12,
                    },
                ],
            }],
            bind_group_layouts: vec![
                BindGroupLayoutSpec { entries: vec![] },
                BindGroupLayoutSpec {
                    entries: vec![BindGroupLayoutEntry {
                        binding: 3,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        binding_type: BufferBindingType::Uniform,
                        min_binding_size: None,
                    }],
                },
            ],
            topology: PrimitiveTopology::TriangleList,
            depth: Some(DepthState {
                write_enabled: true,
                compare: CompareFunction::LessEqual,
            }),
            color_target_blends: vec![BlendMode::Opaque, BlendMode::Opaque],
        },
    );
    resources
}

pub fn camera_bytes(yaw: f32, pitch: f32, distance: f32, width: u32, height: u32) -> [u8; 64] {
    let aspect = width as f32 / height as f32;
    let eye = Vec3::new(
        distance * yaw.sin() * pitch.cos(),
        distance * pitch.sin(),
        distance * yaw.cos() * pitch.cos(),
    );
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, aspect, 0.1, 100.0);
    let matrix = projection * view;
    let mut bytes = [0; 64];
    for (chunk, value) in bytes.chunks_exact_mut(4).zip(matrix.to_cols_array()) {
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn cube_bytes() -> Vec<u8> {
    let vertices = [
        (-1.0f32, -1.0f32, -1.0f32, 0.8, 0.2, 0.2),
        (1.0, -1.0, -1.0, 0.8, 0.2, 0.2),
        (1.0, 1.0, -1.0, 0.8, 0.2, 0.2),
        (-1.0, 1.0, -1.0, 0.8, 0.2, 0.2),
        (-1.0, -1.0, 1.0, 0.2, 0.8, 0.2),
        (1.0, -1.0, 1.0, 0.2, 0.8, 0.2),
        (1.0, 1.0, 1.0, 0.2, 0.8, 0.2),
        (-1.0, 1.0, 1.0, 0.2, 0.8, 0.2),
        (-1.0, -1.0, -1.0, 0.2, 0.2, 0.8),
        (-1.0, -1.0, 1.0, 0.2, 0.2, 0.8),
        (-1.0, 1.0, 1.0, 0.2, 0.2, 0.8),
        (-1.0, 1.0, -1.0, 0.2, 0.2, 0.8),
        (1.0, -1.0, -1.0, 0.8, 0.8, 0.2),
        (1.0, -1.0, 1.0, 0.8, 0.8, 0.2),
        (1.0, 1.0, 1.0, 0.8, 0.8, 0.2),
        (1.0, 1.0, -1.0, 0.8, 0.8, 0.2),
        (-1.0, 1.0, -1.0, 0.2, 0.8, 0.8),
        (-1.0, 1.0, 1.0, 0.2, 0.8, 0.8),
        (1.0, 1.0, 1.0, 0.2, 0.8, 0.8),
        (1.0, 1.0, -1.0, 0.2, 0.8, 0.8),
        (-1.0, -1.0, -1.0, 0.8, 0.2, 0.8),
        (1.0, -1.0, -1.0, 0.8, 0.2, 0.8),
        (1.0, -1.0, 1.0, 0.8, 0.2, 0.8),
        (-1.0, -1.0, 1.0, 0.8, 0.2, 0.8),
    ];
    let order = [
        0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 12, 14, 15, 16, 17,
        18, 16, 18, 19, 20, 21, 22, 20, 22, 23,
    ];
    let mut bytes = Vec::with_capacity(order.len() * 24);
    for index in order {
        let Some(vertex) = vertices.get(index).copied() else {
            continue;
        };
        for value in [vertex.0, vertex.1, vertex.2, vertex.3, vertex.4, vertex.5] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}
