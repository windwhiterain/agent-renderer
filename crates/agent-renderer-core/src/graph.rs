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

/// The output of an attachment. `Surface` means the current realtime or still output.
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
    pub offset: u64,
}

/// How successive vertex buffer records are consumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VertexStepMode {
    Vertex,
    Instance,
}

/// The layout of one vertex buffer slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VertexBufferLayoutSpec {
    pub array_stride: u64,
    pub step_mode: VertexStepMode,
    pub attributes: Vec<VertexAttribute>,
}

/// A vertex buffer bound to an explicit slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VertexBufferBinding {
    pub slot: u32,
    pub buffer: BufferId,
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

/// Colour blending for one colour target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BlendMode {
    Opaque,
    Alpha,
}

/// Shader stages that can see a bind group entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ShaderStages {
    pub vertex: bool,
    pub fragment: bool,
}

impl ShaderStages {
    pub const VERTEX: Self = Self {
        vertex: true,
        fragment: false,
    };
    pub const FRAGMENT: Self = Self {
        vertex: false,
        fragment: true,
    };
    pub const VERTEX_FRAGMENT: Self = Self {
        vertex: true,
        fragment: true,
    };
}

/// What kind of buffer a bind group layout entry describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BufferBindingType {
    /// A uniform buffer (`var<uniform>` in WGSL).
    Uniform,
    /// A storage buffer (`var<storage, read>` or `var<storage, read_write>`).
    /// A writable one visible to the vertex stage needs the backend's
    /// vertex-writable-storage feature; a read-only one needs only the
    /// vertex-storage downlevel flag.
    Storage { read_only: bool },
}

/// One buffer entry in a bind group layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindGroupLayoutEntry {
    pub binding: u32,
    pub visibility: ShaderStages,
    pub binding_type: BufferBindingType,
    pub min_binding_size: Option<u64>,
}

/// The explicit layout of one bind group.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindGroupLayoutSpec {
    pub entries: Vec<BindGroupLayoutEntry>,
}

/// One buffer bound at an explicit binding and byte range. Whether it is a
/// uniform or a storage buffer is declared by the matching
/// [`BindGroupLayoutEntry::binding_type`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UniformBinding {
    pub binding: u32,
    pub buffer: BufferId,
    pub offset: u64,
    pub size: Option<u64>,
}

/// The buffers supplied to one bind group.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindGroupBinding {
    pub entries: Vec<UniformBinding>,
}

/// A pipeline description. Entry points, vertex layouts, bind groups, and targets are explicit.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PipelineSpec {
    pub vertex_shader: String,
    pub fragment_shader: String,
    pub vertex_entry_point: String,
    pub fragment_entry_point: String,
    pub vertex_buffer_layouts: Vec<VertexBufferLayoutSpec>,
    pub bind_group_layouts: Vec<BindGroupLayoutSpec>,
    pub topology: PrimitiveTopology,
    pub depth: Option<DepthState>,
    pub color_target_blends: Vec<BlendMode>,
}

/// An indexed draw's index buffer and index width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IndexBinding {
    pub buffer: BufferId,
    pub format: IndexFormat,
    pub count: u32,
}

/// The width of an index buffer element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IndexFormat {
    Uint16,
    Uint32,
}

/// One colour attachment of a pass.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorAttachment {
    pub target: Target,
    pub load: LoadOp,
    pub clear_value: [f32; 4],
}

/// One depth attachment of a pass.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DepthAttachment {
    pub target: TextureId,
    pub load: LoadOp,
    pub clear_value: f32,
}

/// A draw pass in a render graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DrawPass {
    pub pipeline: PipelineId,
    pub vertex_buffers: Vec<VertexBufferBinding>,
    pub index: Option<IndexBinding>,
    pub bind_groups: Vec<BindGroupBinding>,
    pub color_targets: Vec<ColorAttachment>,
    pub depth: Option<DepthAttachment>,
    pub vertex_count: u32,
    pub instance_count: u32,
}

/// One command in a render graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pass {
    Clear {
        color_targets: Vec<ColorAttachment>,
        depth: Option<DepthAttachment>,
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
                Pass::Clear {
                    color_targets,
                    depth,
                } => {
                    validate_color_targets(color_targets, resources)?;
                    validate_depth(depth.as_ref(), resources)?;
                }
                Pass::Draw(draw) => {
                    let pipeline = resources.pipeline(draw.pipeline)?;
                    if draw.color_targets.is_empty() {
                        return Err(RenderError::InvalidGraph(
                            "a draw pass needs at least one colour target".into(),
                        ));
                    }
                    if pipeline.color_target_blends.len() != draw.color_targets.len() {
                        return Err(RenderError::InvalidGraph(
                            "pipeline colour targets and pass attachments disagree".into(),
                        ));
                    }
                    if pipeline.depth.is_some() != draw.depth.is_some() {
                        return Err(RenderError::InvalidGraph(
                            "pipeline depth state and pass depth attachment disagree".into(),
                        ));
                    }
                    validate_color_targets(&draw.color_targets, resources)?;
                    validate_depth(draw.depth.as_ref(), resources)?;
                    validate_vertex_buffers(draw, pipeline, resources)?;
                    validate_bind_groups(draw, pipeline, resources)?;
                    if let Some(index) = draw.index {
                        let buffer = resources.buffer(index.buffer)?;
                        if !buffer.usage.index {
                            return Err(RenderError::IncompatibleResource {
                                kind: "index",
                                id: index.buffer.0,
                            });
                        }
                        let width = match index.format {
                            IndexFormat::Uint16 => 2,
                            IndexFormat::Uint32 => 4,
                        };
                        let needed = u64::from(index.count) * width;
                        if needed > buffer.bytes.len() as u64 {
                            return Err(RenderError::InvalidGraph(
                                "index count exceeds the index buffer".into(),
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

fn validate_color_targets(
    attachments: &[ColorAttachment],
    resources: &Resources,
) -> Result<(), RenderError> {
    let mut surface_seen = false;
    for attachment in attachments {
        if attachment.target == Target::Surface {
            if surface_seen {
                return Err(RenderError::InvalidGraph(
                    "only one colour attachment may target the surface".into(),
                ));
            }
            surface_seen = true;
        }
        if let Target::Texture(id) = attachment.target {
            let texture = resources.texture(id)?;
            if !texture.usage.render_attachment || texture.format.is_depth() {
                return Err(RenderError::IncompatibleResource {
                    kind: "colour target",
                    id: id.0,
                });
            }
        }
    }
    Ok(())
}

fn validate_depth(
    depth: Option<&DepthAttachment>,
    resources: &Resources,
) -> Result<(), RenderError> {
    if let Some(attachment) = depth {
        let texture = resources.texture(attachment.target)?;
        if !texture.usage.render_attachment || !texture.format.is_depth() {
            return Err(RenderError::IncompatibleResource {
                kind: "depth target",
                id: attachment.target.0,
            });
        }
    }
    Ok(())
}

fn validate_vertex_buffers(
    draw: &DrawPass,
    pipeline: &PipelineSpec,
    resources: &Resources,
) -> Result<(), RenderError> {
    if draw.vertex_buffers.len() != pipeline.vertex_buffer_layouts.len() {
        return Err(RenderError::InvalidGraph(
            "pipeline vertex layouts and pass vertex buffers disagree".into(),
        ));
    }
    let mut slots = std::collections::BTreeSet::new();
    for binding in &draw.vertex_buffers {
        if !slots.insert(binding.slot) {
            return Err(RenderError::InvalidGraph(format!(
                "vertex buffer slot {} is bound twice",
                binding.slot
            )));
        }
        let layout = pipeline
            .vertex_buffer_layouts
            .get(binding.slot as usize)
            .ok_or_else(|| {
                RenderError::InvalidGraph(format!(
                    "no pipeline layout exists for vertex slot {}",
                    binding.slot
                ))
            })?;
        if layout.array_stride == 0 || layout.attributes.is_empty() {
            return Err(RenderError::InvalidGraph(format!(
                "vertex slot {} has an empty layout",
                binding.slot
            )));
        }
        let buffer = resources.buffer(binding.buffer)?;
        require_buffer(resources, binding.buffer, "vertex", false, true, false)?;
        let count = match layout.step_mode {
            VertexStepMode::Vertex => u64::from(draw.vertex_count),
            VertexStepMode::Instance => u64::from(draw.instance_count),
        };
        let needed = count * layout.array_stride;
        if needed > buffer.bytes.len() as u64 {
            return Err(RenderError::InvalidGraph(format!(
                "vertex slot {} has fewer bytes than its draw count requires",
                binding.slot
            )));
        }
    }
    Ok(())
}

fn validate_bind_groups(
    draw: &DrawPass,
    pipeline: &PipelineSpec,
    resources: &Resources,
) -> Result<(), RenderError> {
    if draw.bind_groups.len() != pipeline.bind_group_layouts.len() {
        return Err(RenderError::InvalidGraph(
            "pipeline bind group layouts and pass bind groups disagree".into(),
        ));
    }
    for (group_index, (group, layout)) in draw
        .bind_groups
        .iter()
        .zip(&pipeline.bind_group_layouts)
        .enumerate()
    {
        if group.entries.len() != layout.entries.len() {
            return Err(RenderError::InvalidGraph(format!(
                "bind group {group_index} entries and layout disagree"
            )));
        }
        let mut layout_bindings = std::collections::BTreeSet::new();
        for declared in &layout.entries {
            if !layout_bindings.insert(declared.binding) {
                return Err(RenderError::InvalidGraph(format!(
                    "bind group {group_index} declares binding {} twice",
                    declared.binding
                )));
            }
            if !declared.visibility.vertex && !declared.visibility.fragment {
                return Err(RenderError::InvalidGraph(format!(
                    "bind group {group_index} binding {} has no shader stage",
                    declared.binding
                )));
            }
        }
        let mut group_bindings = std::collections::BTreeSet::new();
        for entry in &group.entries {
            if !group_bindings.insert(entry.binding) {
                return Err(RenderError::InvalidGraph(format!(
                    "bind group {group_index} supplies binding {} twice",
                    entry.binding
                )));
            }
            let declared = layout
                .entries
                .iter()
                .find(|candidate| candidate.binding == entry.binding)
                .ok_or_else(|| {
                    RenderError::InvalidGraph(format!(
                        "bind group {group_index} has no layout for binding {}",
                        entry.binding
                    ))
                })?;
            if declared.min_binding_size == Some(0) || entry.size == Some(0) {
                return Err(RenderError::InvalidGraph(
                    "binding sizes must be greater than zero".into(),
                ));
            }
            match declared.binding_type {
                BufferBindingType::Uniform => {
                    require_buffer(resources, entry.buffer, "uniform", true, false, false)?;
                }
                BufferBindingType::Storage { .. } => {
                    require_buffer(resources, entry.buffer, "storage", false, false, true)?;
                }
            }
            let buffer = resources.buffer(entry.buffer)?;
            let end = entry.offset.saturating_add(entry.size.unwrap_or(u64::MAX));
            if entry.offset >= buffer.bytes.len() as u64
                || (entry.size.is_some() && end > buffer.bytes.len() as u64)
            {
                return Err(RenderError::InvalidGraph(format!(
                    "bind group {group_index} binding {} exceeds its buffer",
                    entry.binding
                )));
            }
            if let Some(minimum) = declared.min_binding_size {
                let available = match entry.size {
                    Some(size) => size,
                    None => (buffer.bytes.len() as u64).saturating_sub(entry.offset),
                };
                if available < minimum {
                    return Err(RenderError::InvalidGraph(format!(
                        "bind group {group_index} binding {} is smaller than its declared minimum \
                         {minimum}",
                        entry.binding
                    )));
                }
            }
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
    storage: bool,
) -> Result<(), RenderError> {
    let buffer = resources.buffer(id)?;
    let compatible =
        (!uniform || buffer.usage.uniform) && (!vertex || buffer.usage.vertex) && (!storage || buffer.usage.storage);
    if !compatible {
        return Err(RenderError::IncompatibleResource { kind, id: id.0 });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BufferUsage, RenderError, Resources};

    fn pipeline_spec() -> PipelineSpec {
        PipelineSpec {
            vertex_shader: String::new(),
            fragment_shader: String::new(),
            vertex_entry_point: String::new(),
            fragment_entry_point: String::new(),
            vertex_buffer_layouts: Vec::new(),
            bind_group_layouts: vec![BindGroupLayoutSpec {
                entries: vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX,
                    binding_type: BufferBindingType::Storage { read_only: true },
                    min_binding_size: Some(8),
                }],
            }],
            topology: PrimitiveTopology::TriangleList,
            depth: None,
            color_target_blends: vec![BlendMode::Opaque],
        }
    }

    fn storage_graph(buffer: BufferId) -> Graph {
        Graph {
            passes: vec![Pass::Draw(DrawPass {
                pipeline: PipelineId::new(1),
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
                    target: Target::Surface,
                    load: LoadOp::Clear,
                    clear_value: [0.0; 4],
                }],
                depth: None,
                vertex_count: 0,
                instance_count: 1,
            })],
        }
    }

    fn resources_with(usage: BufferUsage, spec: PipelineSpec) -> Resources {
        let mut resources = Resources::default();
        resources.insert_buffer(BufferId::new(1), vec![0; 16], usage);
        resources.insert_pipeline(PipelineId::new(1), spec);
        resources
    }

    #[test]
    fn a_storage_binding_requires_storage_usage() {
        let resources = resources_with(BufferUsage::UNIFORM, pipeline_spec());
        let error = storage_graph(BufferId::new(1))
            .validate(&resources)
            .unwrap_err();
        assert!(matches!(
            error,
            RenderError::IncompatibleResource {
                kind: "storage",
                id: 1
            }
        ));
    }

    #[test]
    fn a_storage_binding_validates_with_storage_usage() {
        let resources = resources_with(BufferUsage::STORAGE, pipeline_spec());
        storage_graph(BufferId::new(1))
            .validate(&resources)
            .unwrap();
    }

    #[test]
    fn a_storage_binding_below_its_declared_minimum_is_rejected() {
        let mut spec = pipeline_spec();
        spec.bind_group_layouts[0].entries[0].min_binding_size = Some(32);
        let resources = resources_with(BufferUsage::STORAGE, spec);
        let error = storage_graph(BufferId::new(1))
            .validate(&resources)
            .unwrap_err();
        assert!(
            matches!(&error, RenderError::InvalidGraph(message) if message.contains("minimum")),
            "unexpected error: {error:?}"
        );
    }
}
