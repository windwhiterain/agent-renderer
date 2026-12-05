use agent_renderer::{
    BlendMode, BufferId, BufferUsage, CompareFunction, DepthState, DrawPass, Graph, LoadOp,
    PipelineId, PipelineSpec, PrimitiveTopology, Resources, Target, TextureFormat, TextureId,
    TextureUsage, VertexAttribute, VertexFormat,
};
use glam::{Mat4, Vec3};

pub const VERTICES: BufferId = BufferId::new(1);
pub const UNIFORM: BufferId = BufferId::new(2);
pub const DEPTH: TextureId = TextureId::new(3);
pub const PIPELINE: PipelineId = PipelineId::new(1);

const VERTEX_SHADER: &str = r#"
struct Camera {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = camera.view_projection * vec4<f32>(position, 1.0);
    output.color = color;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(input.color, 1.0);
}
"#;

pub fn graph() -> Graph {
    Graph {
        passes: vec![agent_renderer::Pass::Draw(DrawPass {
            pipeline: PIPELINE,
            vertices: VERTICES,
            indices: None,
            instances: None,
            uniform: UNIFORM,
            target: Target::Surface,
            depth: Some(DEPTH),
            instance_count: 1,
            clear_color: [0.035, 0.045, 0.065, 1.0],
            color_load: LoadOp::Clear,
            depth_load: LoadOp::Clear,
        })],
    }
}

pub fn resources(width: u32, height: u32, uniform: &[u8]) -> Resources {
    let mut resources = Resources::default();
    resources.insert_buffer(VERTICES, cube_bytes(), BufferUsage::VERTEX);
    resources.insert_buffer(UNIFORM, uniform.to_vec(), BufferUsage::UNIFORM);
    resources.insert_texture(
        DEPTH,
        width,
        height,
        TextureFormat::Depth32Float,
        TextureUsage::RENDER_ATTACHMENT,
    );
    resources.insert_pipeline(
        PIPELINE,
        PipelineSpec {
            vertex_shader: VERTEX_SHADER.to_owned(),
            fragment_shader: VERTEX_SHADER.to_owned(),
            vertex_attributes: vec![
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
            topology: PrimitiveTopology::TriangleList,
            depth: Some(DepthState {
                write_enabled: true,
                compare: CompareFunction::LessEqual,
            }),
            blend: BlendMode::Opaque,
            sample_count: 1,
        },
    );
    resources
}

pub fn update_camera(
    resources: &mut Resources,
    yaw: f32,
    pitch: f32,
    distance: f32,
    width: u32,
    height: u32,
) {
    let aspect = width as f32 / height as f32;
    let eye = Vec3::new(
        distance * yaw.sin() * pitch.cos(),
        distance * pitch.sin(),
        distance * yaw.cos() * pitch.cos(),
    );
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::Y);
    let projection = Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, aspect, 0.1, 100.0);
    let matrix = projection * view;
    let mut bytes = Vec::with_capacity(64);
    for value in matrix.to_cols_array() {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    resources.insert_buffer(UNIFORM, bytes, BufferUsage::UNIFORM);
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
