use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::RenderError;
use crate::graph::{BufferId, PipelineId, PipelineSpec, TextureId};

/// How a buffer may be used by the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BufferUsage {
    pub vertex: bool,
    pub index: bool,
    pub uniform: bool,
    /// A read-only or read-write storage buffer the shaders index by element.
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
///
/// `version` is the buffer's identity: when it changes the backend must build a
/// new GPU buffer, because its size or usage may differ. `revision` is only the
/// contents: when it changes the backend rewrites the existing GPU buffer in
/// place, and every bind group that names the buffer keeps working.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BufferResource {
    pub bytes: Vec<u8>,
    pub usage: BufferUsage,
    pub version: u64,
    pub revision: u64,
}

/// The texture formats supported by the current editor backend.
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
}

impl TextureUsage {
    pub const RENDER_ATTACHMENT: Self = Self {
        render_attachment: true,
        copy_src: false,
    };
    pub const STILL_OUTPUT: Self = Self {
        render_attachment: true,
        copy_src: true,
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
    /// The largest identity version this instance has handed out so far.
    ///
    /// It is a record, not a counter: the numbers come from
    /// [`NEXT_BUFFER_VERSION`] so that every instance in the process draws from
    /// the same sequence. The field stays here to keep `Resources`' encoded shape
    /// unchanged.
    next_buffer_version: u64,
    /// The largest content revision this instance has used.
    next_buffer_revision: u64,
    /// The largest texture version this instance has handed out.
    next_texture_version: u64,
}

/// The last identity version issued anywhere in this process.
///
/// A backend cache keys its GPU buffers by `(buffer id, version)`, and a host may
/// keep one renderer while it swaps the `Resources` it feeds it (a fresh set per
/// frame, or a scene reload). Per-instance counters would restart at 1 for every
/// such set, so a buffer that reappears under the same id with the same small
/// version would look unchanged and the renderer would keep its stale GPU
/// contents. Issuing the numbers from one process-wide sequence removes that
/// ambiguity: two different registrations never share a version.
static NEXT_BUFFER_VERSION: AtomicU64 = AtomicU64::new(0);

/// The last content revision issued anywhere in this process, for the same reason.
static NEXT_BUFFER_REVISION: AtomicU64 = AtomicU64::new(0);

/// The last texture version issued anywhere in this process, for the same reason.
static NEXT_TEXTURE_VERSION: AtomicU64 = AtomicU64::new(0);

/// Issues the next number from `counter`, starting at 1.
fn next_number(counter: &AtomicU64) -> u64 {
    counter.fetch_add(1, Ordering::Relaxed).saturating_add(1)
}

impl Resources {
    /// Registers `bytes` under `id`, replacing whatever was registered before.
    ///
    /// Both numbers advance: a replaced buffer has a new identity, so the
    /// backend rebuilds its GPU buffer and any bind group naming it is stale.
    /// Use [`Resources::write_buffer`] to change contents without that.
    ///
    /// The version is unique in the process, not just in this set of resources.
    /// Returns the new identity version.
    pub fn insert_buffer(&mut self, id: BufferId, bytes: Vec<u8>, usage: BufferUsage) -> u64 {
        let version = next_number(&NEXT_BUFFER_VERSION);
        let revision = next_number(&NEXT_BUFFER_REVISION);
        self.next_buffer_version = version;
        self.next_buffer_revision = revision;
        self.buffers.insert(
            id,
            BufferResource {
                bytes,
                usage,
                version,
                revision,
            },
        );
        version
    }

    /// Replaces the contents of an already registered buffer, keeping its identity.
    ///
    /// Only the revision advances, so the backend re-uploads the bytes into the
    /// GPU buffer it already holds instead of building a new one. The length must
    /// match the registered buffer: a different length is a different buffer, so
    /// it has to go through [`Resources::insert_buffer`].
    ///
    /// Returns the new content revision, which is unique in the process.
    pub fn write_buffer(&mut self, id: BufferId, bytes: &[u8]) -> Result<u64, RenderError> {
        let existing = self
            .buffers
            .get_mut(&id)
            .ok_or(RenderError::MissingResource {
                kind: "buffer",
                id: id.0,
            })?;
        if existing.bytes.len() != bytes.len() {
            return Err(RenderError::BufferLengthChanged {
                id: id.0,
                expected: existing.bytes.len(),
                found: bytes.len(),
            });
        }
        existing.bytes.copy_from_slice(bytes);
        let revision = next_number(&NEXT_BUFFER_REVISION);
        existing.revision = revision;
        self.next_buffer_revision = revision;
        Ok(revision)
    }

    pub fn insert_texture(
        &mut self,
        id: TextureId,
        width: u32,
        height: u32,
        format: TextureFormat,
        usage: TextureUsage,
    ) -> u64 {
        let version = next_number(&NEXT_TEXTURE_VERSION);
        self.next_texture_version = version;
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

#[cfg(test)]
mod tests {
    use super::*;

    const ID: BufferId = BufferId::new(1);

    fn uniform_resources() -> Resources {
        let mut resources = Resources::default();
        resources.insert_buffer(ID, vec![0x11; 16], BufferUsage::UNIFORM);
        resources
    }

    #[test]
    fn insert_buffer_advances_version_and_revision() {
        let mut resources = Resources::default();
        resources.insert_buffer(ID, vec![0x11; 16], BufferUsage::UNIFORM);
        let rewritten_to = resources.write_buffer(ID, &[0x22; 16]).unwrap();
        let before = resources.buffer(ID).unwrap().clone();

        let version = resources.insert_buffer(ID, vec![0x33; 32], BufferUsage::UNIFORM);
        let after = resources.buffer(ID).unwrap().clone();

        assert_eq!(after.version, version);
        assert!(
            after.version > before.version,
            "replacing a buffer gives it a new identity version"
        );
        assert!(
            after.revision > rewritten_to,
            "replacing a buffer also advances the content revision"
        );
        assert_eq!(after.bytes.len(), 32);
    }

    #[test]
    fn write_buffer_advances_only_the_revision() {
        let mut resources = uniform_resources();
        let before = resources.buffer(ID).unwrap().clone();

        let mut revision = before.revision;
        for value in [0x22u8, 0x33, 0x44] {
            let next = resources.write_buffer(ID, &[value; 16]).unwrap();
            assert!(next > revision, "every write gets a fresh revision");
            revision = next;

            let resource = resources.buffer(ID).unwrap();
            assert_eq!(
                resource.version, before.version,
                "a content write must not change the buffer's identity"
            );
            assert_eq!(resource.revision, revision);
            assert_eq!(
                resource.bytes,
                vec![value; 16],
                "the CPU mirror is the truth"
            );
            assert_eq!(resource.usage, BufferUsage::UNIFORM);
        }
    }

    #[test]
    fn write_buffer_rejects_a_length_change() {
        let mut resources = uniform_resources();
        let before = resources.buffer(ID).unwrap().clone();

        let error = resources.write_buffer(ID, &[0x22; 8]).unwrap_err();
        assert!(
            matches!(
                error,
                RenderError::BufferLengthChanged {
                    id: 1,
                    expected: 16,
                    found: 8
                }
            ),
            "a different length must be reported, not truncated",
        );

        let after = resources.buffer(ID).unwrap();
        assert_eq!(
            after.revision, before.revision,
            "a refused write changes nothing"
        );
        assert_eq!(after.bytes, before.bytes);
    }

    #[test]
    fn write_buffer_reports_an_unknown_buffer() {
        let mut resources = Resources::default();
        let error = resources
            .write_buffer(BufferId::new(7), &[0; 16])
            .unwrap_err();
        assert!(
            matches!(
                error,
                RenderError::MissingResource {
                    kind: "buffer",
                    id: 7
                }
            ),
            "writing to an unknown id must name the missing buffer",
        );
    }

    #[test]
    fn write_buffer_keeps_buffers_independent() {
        let mut resources = uniform_resources();
        let other = BufferId::new(2);
        resources.insert_buffer(other, vec![0x55; 16], BufferUsage::UNIFORM);
        let other_before = resources.buffer(other).unwrap().clone();

        resources.write_buffer(ID, &[0x66; 16]).unwrap();

        assert_eq!(
            resources.buffer(other).unwrap().version,
            other_before.version
        );
        assert_eq!(
            resources.buffer(other).unwrap().revision,
            other_before.revision
        );
        assert_eq!(resources.buffer(other).unwrap().bytes, vec![0x55; 16]);
    }

    #[test]
    fn two_resource_sets_never_share_a_buffer_version() {
        let mut first = Resources::default();
        let mut second = Resources::default();

        let first_version = first.insert_buffer(ID, vec![0x11; 16], BufferUsage::UNIFORM);
        let second_version = second.insert_buffer(ID, vec![0x22; 16], BufferUsage::UNIFORM);

        assert_ne!(
            first_version, second_version,
            "a renderer that swaps resource sets must see these as different buffers"
        );
        assert_ne!(
            first.buffer(ID).unwrap().revision,
            second.buffer(ID).unwrap().revision,
            "content revisions are unique in the process too"
        );
    }

    #[test]
    fn two_resource_sets_never_share_a_texture_version() {
        let mut first = Resources::default();
        let mut second = Resources::default();
        let texture = TextureId::new(1);

        let first_version = first.insert_texture(
            texture,
            8,
            8,
            TextureFormat::Rgba8Unorm,
            TextureUsage::STILL_OUTPUT,
        );
        let second_version = second.insert_texture(
            texture,
            8,
            8,
            TextureFormat::Rgba8Unorm,
            TextureUsage::STILL_OUTPUT,
        );

        assert_ne!(
            first_version, second_version,
            "a reloaded texture must not reuse the version the backend cached"
        );
    }

    #[test]
    fn versions_increase_within_one_set() {
        let mut resources = Resources::default();
        let texture = TextureId::new(1);
        let mut versions = Vec::new();
        let mut revisions = Vec::new();
        let mut textures = Vec::new();

        for value in [0x11u8, 0x22, 0x33] {
            versions.push(resources.insert_buffer(ID, vec![value; 16], BufferUsage::UNIFORM));
            revisions.push(resources.buffer(ID).unwrap().revision);
            textures.push(resources.insert_texture(
                texture,
                8,
                8,
                TextureFormat::Rgba8Unorm,
                TextureUsage::STILL_OUTPUT,
            ));
        }
        revisions.push(resources.write_buffer(ID, &[0x44; 16]).unwrap());

        for pair in versions.windows(2) {
            assert!(pair[1] > pair[0], "versions strictly increase: {pair:?}");
        }
        for pair in revisions.windows(2) {
            assert!(pair[1] > pair[0], "revisions strictly increase: {pair:?}");
        }
        for pair in textures.windows(2) {
            assert!(
                pair[1] > pair[0],
                "texture versions strictly increase: {pair:?}"
            );
        }
        assert_eq!(
            resources.buffer(ID).unwrap().version,
            *versions.last().unwrap(),
            "a content write leaves the identity alone"
        );
    }
}
