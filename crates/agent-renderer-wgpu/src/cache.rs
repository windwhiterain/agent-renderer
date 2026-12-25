use std::collections::{HashMap, HashSet};

use agent_renderer_core::{
    BufferId, BufferResource, BufferUsage, RenderError, Resources, TextureFormat, TextureId,
    TextureUsage,
};

pub struct CachedBuffer {
    /// The identity version of the CPU buffer this GPU buffer was built for.
    pub version: u64,
    /// The content revision last uploaded into this GPU buffer.
    pub revision: u64,
    pub buffer: wgpu::Buffer,
}

/// What one `sync_buffers` call did to the GPU buffers.
///
/// `recreated` counts buffers a new identity version forced the backend to
/// rebuild; `rewritten` counts buffers whose content revision it uploaded into
/// the buffer it already had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferSync {
    pub recreated: u64,
    pub rewritten: u64,
}

pub struct CachedTexture {
    pub version: u64,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

pub fn buffer_usages(usage: BufferUsage) -> wgpu::BufferUsages {
    let mut usages = wgpu::BufferUsages::empty();
    if usage.vertex {
        usages |= wgpu::BufferUsages::VERTEX;
    }
    if usage.index {
        usages |= wgpu::BufferUsages::INDEX;
    }
    if usage.uniform {
        usages |= wgpu::BufferUsages::UNIFORM;
    }
    if usage.storage {
        usages |= wgpu::BufferUsages::STORAGE;
    }
    if usage.copy_dst {
        usages |= wgpu::BufferUsages::COPY_DST;
    }
    usages
}

pub fn texture_format(format: TextureFormat) -> wgpu::TextureFormat {
    match format {
        TextureFormat::Rgba8Unorm => wgpu::TextureFormat::Rgba8Unorm,
        TextureFormat::Rgba8UnormSrgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Depth32Float => wgpu::TextureFormat::Depth32Float,
    }
}

pub fn texture_usages(usage: TextureUsage) -> wgpu::TextureUsages {
    let mut usages = wgpu::TextureUsages::empty();
    if usage.render_attachment {
        usages |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    if usage.copy_src {
        usages |= wgpu::TextureUsages::COPY_SRC;
    }
    usages
}

pub fn sync_buffers(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    resources: &Resources,
    cache: &mut HashMap<BufferId, CachedBuffer>,
) -> Result<BufferSync, RenderError> {
    let mut sync = BufferSync::default();
    let mut live = HashSet::new();
    for (id, resource) in resources.buffers() {
        live.insert(id);
        let rebuilt = cache
            .get(&id)
            .map(|entry| entry.version != resource.version)
            .unwrap_or(true);
        if rebuilt {
            let buffer = create_buffer(device, queue, id, resource)?;
            cache.insert(
                id,
                CachedBuffer {
                    version: resource.version,
                    revision: resource.revision,
                    buffer,
                },
            );
            sync.recreated = sync.recreated.saturating_add(1);
            continue;
        }
        let Some(entry) = cache.get_mut(&id) else {
            continue;
        };
        if entry.revision == resource.revision {
            continue;
        }
        if resource.bytes.len() as u64 > entry.buffer.size() {
            return Err(RenderError::BufferLengthChanged {
                id: id.0,
                expected: entry.buffer.size() as usize,
                found: resource.bytes.len(),
            });
        }
        if !resource.bytes.is_empty() {
            queue.write_buffer(&entry.buffer, 0, &resource.bytes);
        }
        entry.revision = resource.revision;
        sync.rewritten = sync.rewritten.saturating_add(1);
    }
    cache.retain(|id, _| live.contains(id));
    Ok(sync)
}

fn create_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    id: BufferId,
    resource: &BufferResource,
) -> Result<wgpu::Buffer, RenderError> {
    let mut size = resource.bytes.len().max(4) as u64;
    if resource.usage.uniform {
        size = size.div_ceil(16) * 16;
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(&format!("agent-renderer buffer {}", id.0)),
        size,
        usage: buffer_usages(resource.usage),
        mapped_at_creation: false,
    });
    if !resource.bytes.is_empty() {
        queue.write_buffer(&buffer, 0, &resource.bytes);
    }
    Ok(buffer)
}

pub fn sync_textures(
    device: &wgpu::Device,
    resources: &Resources,
    cache: &mut HashMap<TextureId, CachedTexture>,
) -> Result<(), RenderError> {
    let mut live = HashSet::new();
    for (id, resource) in resources.textures() {
        live.insert(id);
        let changed = cache
            .get(&id)
            .map(|entry| entry.version != resource.version)
            .unwrap_or(true);
        if changed {
            if resource.width == 0 || resource.height == 0 {
                return Err(RenderError::InvalidGraph(format!(
                    "texture {} has an empty extent",
                    id.0
                )));
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(&format!("agent-renderer texture {}", id.0)),
                size: wgpu::Extent3d {
                    width: resource.width,
                    height: resource.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: texture_format(resource.format),
                usage: texture_usages(resource.usage),
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            cache.insert(
                id,
                CachedTexture {
                    version: resource.version,
                    texture,
                    view,
                },
            );
        }
    }
    cache.retain(|id, _| live.contains(id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A headless device, or `None` on a machine with no usable adapter.
    fn gpu() -> Option<crate::WgpuRenderer> {
        match pollster::block_on(crate::WgpuRenderer::new()) {
            Ok(renderer) => Some(renderer),
            Err(error) => {
                eprintln!("skipping GPU test: {error}");
                None
            }
        }
    }

    #[test]
    fn a_content_revision_rewrites_the_gpu_buffer_in_place() {
        let Some(renderer) = gpu() else {
            return;
        };
        let id = BufferId::new(5);
        let mut resources = Resources::default();
        let version = resources.insert_buffer(id, vec![0x11; 64], BufferUsage::UNIFORM);
        let mut cache = HashMap::new();

        let built =
            sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();
        assert_eq!(
            built,
            BufferSync {
                recreated: 1,
                rewritten: 0
            }
        );

        for value in [0x22u8, 0x33, 0x44] {
            let revision = resources.write_buffer(id, &[value; 64]).unwrap();
            let sync =
                sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();
            assert_eq!(
                sync,
                BufferSync {
                    recreated: 0,
                    rewritten: 1
                },
                "a content revision must not rebuild the GPU buffer"
            );
            let cached = cache.get(&id).unwrap();
            assert_eq!(
                cached.version, version,
                "the GPU buffer keeps the identity it was built with"
            );
            assert_eq!(
                cached.revision, revision,
                "the cache uploaded the new revision"
            );
            assert_eq!(cached.buffer.size(), 64);
        }

        let sync =
            sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();
        assert_eq!(
            sync,
            BufferSync::default(),
            "an unchanged buffer is left alone"
        );
    }

    #[test]
    fn a_new_identity_version_rebuilds_the_gpu_buffer() {
        let Some(renderer) = gpu() else {
            return;
        };
        let id = BufferId::new(6);
        let mut resources = Resources::default();
        resources.insert_buffer(id, vec![0x11; 16], BufferUsage::UNIFORM);
        let mut cache = HashMap::new();
        sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();

        resources.insert_buffer(id, vec![0x22; 32], BufferUsage::UNIFORM);
        let sync =
            sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();

        assert_eq!(
            sync,
            BufferSync {
                recreated: 1,
                rewritten: 0
            }
        );
        assert_eq!(cache.get(&id).unwrap().buffer.size(), 32);
    }

    #[test]
    fn a_buffer_removed_from_the_resources_leaves_the_cache() {
        let Some(renderer) = gpu() else {
            return;
        };
        let id = BufferId::new(7);
        let mut resources = Resources::default();
        resources.insert_buffer(id, vec![0x11; 16], BufferUsage::UNIFORM);
        let mut cache = HashMap::new();
        sync_buffers(renderer.device(), renderer.queue(), &resources, &mut cache).unwrap();
        assert_eq!(cache.len(), 1);

        let empty = Resources::default();
        sync_buffers(renderer.device(), renderer.queue(), &empty, &mut cache).unwrap();
        assert!(
            cache.is_empty(),
            "the GPU buffer of a dropped id is released"
        );
    }
}
