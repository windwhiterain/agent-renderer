use serde::{Deserialize, Serialize};

use crate::{RenderError, Resources};

/// A stable identifier for a GPU buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BufferId(pub u32);

impl BufferId {
    pub const fn new(id: u32) -> Self {
        Self(id)
    }
}

/// A stable identifier for a GPU texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TextureId(pub u32);

impl TextureId {
    pub const fn new(id: u32) -> Self {
        Self(id)
    }
}

/// A stable identifier for a compiled pipeline description.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PipelineId(pub u32);

impl PipelineId {
    pub const fn new(id: u32) -> Self {
        Self(id)
    }
}

/// The output of a pass. `Surface` means the current realtime or still output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    Surface,
    Texture(TextureId),
}

/// How an attachment is treated at the start of a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LoadOp {
    Clear,
    Load,
}

/// The primitive topology a draw pass submits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrimitiveTopology {
    PointList,
    LineList,
    TriangleList,
}

/// The format of one vertex attribute.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VertexFormat {
    Float32,
    Float32x2,
    Float32x3,
    Float32x4,
}

/// One attribute in a vertex buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VertexAttribute {
    pub location: u32,
    pub format: VertexFormat,
    pub offset: u32,
}

/// Depth comparison used by a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompareFunction {
    Never,
    Less,
    Equal,
    LessEqual,
    Greater,
    NotEqual,
    GreaterEqual,
    Always,
}

/// Depth state for a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DepthState {
    pub write_enabled: bool,
    pub compare: CompareFunction,
}

/// Colour blending for a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlendMode {
    Opaque,
    Alpha,
}

/// A pipeline description. Shader source is compiled and cached by the backend.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PipelineSpec {
    pub vertex_shader: String,
    pub fragment_shader: String,
    pub vertex_attributes: Vec<VertexAttribute>,
    pub topology: PrimitiveTopology,
    pub depth: Option<DepthState>,
    pub blend: BlendMode,
    pub sample_count: u32,
}

/// An indexed draw's index buffer and index width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IndexBinding {
    pub buffer: BufferId,
    pub format: IndexFormat,
}

/// The width of an index buffer element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IndexFormat {
    Uint16,
    Uint32,
}

/// A draw pass in a render graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawPass {
    pub pipeline: PipelineId,
    pub vertices: BufferId,
    pub indices: Option<IndexBinding>,
    pub instances: Option<BufferId>,
    pub uniform: BufferId,
    pub target: Target,
    pub depth: Option<TextureId>,
    pub instance_count: u32,
    pub clear_color: [f32; 4],
    pub color_load: LoadOp,
    pub depth_load: LoadOp,
}

/// One command in a render graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pass {
    Clear {
        target: Target,
        depth: Option<TextureId>,
        color: [f32; 4],
        depth_value: f32,
    },
    Draw(DrawPass),
}

/// An ordered, scene-independent render graph.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub passes: Vec<Pass>,
}

impl Graph {
    pub fn validate(&self, resources: &Resources) -> Result<(), RenderError> {
        if self.passes.is_empty() {
            return Err(RenderError::InvalidGraph(
                "a graph needs at least one pass".into(),
            ));
        }
        for pass in &self.passes {
            match pass {
                Pass::Clear { target, depth, .. } => {
                    validate_target(*target, resources)?;
                    validate_depth(*depth, resources)?;
                }
                Pass::Draw(draw) => {
                    let pipeline = resources.pipeline(draw.pipeline)?;
                    if pipeline.sample_count == 0 {
                        return Err(RenderError::InvalidGraph(
                            "pipeline sample count must be greater than zero".into(),
                        ));
                    }
                    if pipeline.depth.is_some() != draw.depth.is_some() {
                        return Err(RenderError::InvalidGraph(
                            "pipeline depth state and pass depth attachment disagree".into(),
                        ));
                    }
                    require_buffer(resources, draw.uniform, "uniform", true, false, false)?;
                    require_buffer(resources, draw.vertices, "vertex", false, true, false)?;
                    if let Some(indices) = draw.indices {
                        require_buffer(resources, indices.buffer, "index", false, false, true)?;
                    }
                    if let Some(instances) = draw.instances {
                        require_buffer(resources, instances, "instance", false, true, false)?;
                    }
                    validate_target(draw.target, resources)?;
                    validate_depth(draw.depth, resources)?;
                }
            }
        }
        Ok(())
    }
}

fn validate_target(target: Target, resources: &Resources) -> Result<(), RenderError> {
    if let Target::Texture(id) = target {
        let texture = resources.texture(id)?;
        if !texture.usage.render_attachment || texture.format.is_depth() {
            return Err(RenderError::IncompatibleResource {
                kind: "colour target",
                id: id.0,
            });
        }
    }
    Ok(())
}

fn validate_depth(depth: Option<TextureId>, resources: &Resources) -> Result<(), RenderError> {
    if let Some(id) = depth {
        let texture = resources.texture(id)?;
        if !texture.usage.render_attachment || !texture.format.is_depth() {
            return Err(RenderError::IncompatibleResource {
                kind: "depth target",
                id: id.0,
            });
        }
    }
    Ok(())
}

fn require_buffer(
    resources: &Resources,
    id: BufferId,
    kind: &'static str,
    uniform: bool,
    vertex: bool,
    index: bool,
) -> Result<(), RenderError> {
    let buffer = resources.buffer(id)?;
    let compatible = (!uniform || buffer.usage.uniform)
        && (!vertex || buffer.usage.vertex)
        && (!index || buffer.usage.index);
    if !compatible {
        return Err(RenderError::IncompatibleResource { kind, id: id.0 });
    }
    Ok(())
}
