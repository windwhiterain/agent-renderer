use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;

use crate::RenderError;
use crate::graph::{BufferId, PipelineId, PipelineSpec, TextureId};

/// How a buffer may be used by the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferUsage {
    pub vertex: bool,
    pub index: bool,
    pub uniform: bool,
    pub storage: bool,
    pub copy_dst: bool,
}

impl BufferUsage {
    pub const VERTEX: Self = Self {
        vertex: true,
        index: false,
        uniform: false,
        storage: false,
        copy_dst: true,
    };
    pub const INDEX: Self = Self {
        vertex: false,
        index: true,
        uniform: false,
        storage: false,
        copy_dst: true,
    };
    pub const UNIFORM: Self = Self {
        vertex: false,
        index: false,
        uniform: true,
        storage: false,
        copy_dst: true,
    };
    pub const STORAGE: Self = Self {
        vertex: false,
        index: false,
        uniform: false,
        storage: true,
        copy_dst: true,
    };
}

/// A versioned CPU-side buffer resource.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BufferResource {
    pub bytes: Vec<u8>,
    pub usage: BufferUsage,
    pub version: u64,
}

/// The texture formats needed by an editor viewport and its offscreen still path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextureFormat {
    Rgba8Unorm,
    Rgba8UnormSrgb,
    Depth32Float,
}

impl TextureFormat {
    pub const fn is_depth(self) -> bool {
        matches!(self, Self::Depth32Float)
    }
}

/// How a texture may be used by the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureUsage {
    pub render_attachment: bool,
    pub copy_src: bool,
    pub texture_binding: bool,
}

impl TextureUsage {
    pub const RENDER_ATTACHMENT: Self = Self {
        render_attachment: true,
        copy_src: false,
        texture_binding: false,
    };
    pub const STILL_OUTPUT: Self = Self {
        render_attachment: true,
        copy_src: true,
        texture_binding: false,
    };
    pub const TEXTURE_BINDING: Self = Self {
        render_attachment: false,
        copy_src: false,
        texture_binding: true,
    };
}

/// A versioned CPU-side texture description.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextureResource {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub usage: TextureUsage,
    pub version: u64,
}

/// All CPU-side resources a graph can reference.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resources {
    buffers: BTreeMap<BufferId, BufferResource>,
    textures: BTreeMap<TextureId, TextureResource>,
    pipelines: BTreeMap<PipelineId, PipelineSpec>,
    next_buffer_version: u64,
    next_texture_version: u64,
}

impl Resources {
    pub fn insert_buffer(&mut self, id: BufferId, bytes: Vec<u8>, usage: BufferUsage) -> u64 {
        self.next_buffer_version = self.next_buffer_version.saturating_add(1);
        let version = self.next_buffer_version;
        self.buffers.insert(
            id,
            BufferResource {
                bytes,
                usage,
                version,
            },
        );
        version
    }

    pub fn insert_texture(
        &mut self,
        id: TextureId,
        width: u32,
        height: u32,
        format: TextureFormat,
        usage: TextureUsage,
    ) -> u64 {
        self.next_texture_version = self.next_texture_version.saturating_add(1);
        let version = self.next_texture_version;
        self.textures.insert(
            id,
            TextureResource {
                width,
                height,
                format,
                usage,
                version,
            },
        );
        version
    }

    pub fn insert_pipeline(&mut self, id: PipelineId, pipeline: PipelineSpec) {
        self.pipelines.insert(id, pipeline);
    }

    pub fn buffer(&self, id: BufferId) -> Result<&BufferResource, RenderError> {
        self.buffers.get(&id).ok_or(RenderError::MissingResource {
            kind: "buffer",
            id: id.0,
        })
    }

    pub fn texture(&self, id: TextureId) -> Result<&TextureResource, RenderError> {
        self.textures.get(&id).ok_or(RenderError::MissingResource {
            kind: "texture",
            id: id.0,
        })
    }

    pub fn pipeline(&self, id: PipelineId) -> Result<&PipelineSpec, RenderError> {
        self.pipelines.get(&id).ok_or(RenderError::MissingResource {
            kind: "pipeline",
            id: id.0,
        })
    }

    pub fn buffers(&self) -> impl Iterator<Item = (BufferId, &BufferResource)> {
        self.buffers.iter().map(|(id, resource)| (*id, resource))
    }

    pub fn textures(&self) -> impl Iterator<Item = (TextureId, &TextureResource)> {
        self.textures.iter().map(|(id, resource)| (*id, resource))
    }

    pub fn pipelines(&self) -> impl Iterator<Item = (PipelineId, &PipelineSpec)> {
        self.pipelines.iter().map(|(id, pipeline)| (*id, pipeline))
    }
}
