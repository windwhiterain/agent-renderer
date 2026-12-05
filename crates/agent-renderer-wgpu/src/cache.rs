use std::collections::{HashMap, HashSet};

use agent_renderer_core::{
    BufferId, BufferResource, BufferUsage, RenderError, Resources, TextureFormat, TextureId,
    TextureUsage,
};

pub struct CachedBuffer {
    pub version: u64,
    pub buffer: wgpu::Buffer,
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
    if usage.texture_binding {
        usages |= wgpu::TextureUsages::TEXTURE_BINDING;
    }
    usages
}

pub fn sync_buffers(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    resources: &Resources,
    cache: &mut HashMap<BufferId, CachedBuffer>,
) -> Result<(), RenderError> {
    let mut live = HashSet::new();
    for (id, resource) in resources.buffers() {
        live.insert(id);
        let changed = cache
            .get(&id)
            .map(|entry| entry.version != resource.version)
            .unwrap_or(true);
        if changed {
            let buffer = create_buffer(device, queue, id, resource)?;
            cache.insert(
                id,
                CachedBuffer {
                    version: resource.version,
                    buffer,
                },
            );
        }
    }
    cache.retain(|id, _| live.contains(id));
    Ok(())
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
