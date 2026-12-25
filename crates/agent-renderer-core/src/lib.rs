//! Scene-independent realtime and still rendering for editor GUIs.

mod error;
mod graph;
mod resources;

pub use error::RenderError;
pub use graph::{
    BindGroupBinding, BindGroupLayoutEntry, BindGroupLayoutSpec, BlendMode, BufferBindingType,
    BufferId, ColorAttachment, CompareFunction, DepthAttachment, DepthState, DrawPass, Graph,
    IndexBinding, IndexFormat, LoadOp, Pass, PipelineId, PipelineSpec, PrimitiveTopology,
    ShaderStages, Target, TextureId, UniformBinding, VertexAttribute, VertexBufferBinding,
    VertexBufferLayoutSpec, VertexFormat, VertexStepMode,
};
pub use resources::{
    BufferResource, BufferUsage, Resources, TextureFormat, TextureResource, TextureUsage,
};
