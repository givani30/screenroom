use super::*;
use collections::FxHashSet;
use gpui::TransformationMatrix;
#[cfg(target_os = "android")]
use std::cell::Cell;

#[cfg(target_os = "android")]
thread_local! {
    static HERO_VISIBLE: Cell<bool> = const { Cell::new(false) };
}

/// Screenroom's Android Home and renderer share the window thread.
#[cfg(target_os = "android")]
pub fn set_screenroom_hero_visible(visible: bool) {
    HERO_VISIBLE.set(visible);
}

pub(super) fn enabled() -> bool {
    #[cfg(target_os = "android")]
    return HERO_VISIBLE.get() && CACHE_ALLOWED.with(|allowed| *allowed);
    #[cfg(not(target_os = "android"))]
    false
}

#[cfg(target_os = "android")]
thread_local! {
    static CACHE_ALLOWED: bool = {
        unsafe extern "C" {
            fn __system_property_get(name: *const std::ffi::c_char, value: *mut std::ffi::c_char) -> i32;
        }
        // Android's property API writes at most PROP_VALUE_MAX (92) bytes.
        let mut value = [0; 92];
        let length = unsafe { __system_property_get(c"debug.screenroom.gpu_cache".as_ptr(), value.as_mut_ptr()) };
        length != 1 || value[0] != b'0' as std::ffi::c_char
    };
}

const TEXTURE_BYTE_LIMIT: u64 = 8 * 1024 * 1024;
const MIN_BATCHES: usize = 2;
const MAX_UNUSED_FRAMES: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct BatchKey {
    h1: u64,
    h2: u64,
    bytes: u32,
}

struct BatchHasher {
    h1: u64,
    h2: u64,
    bytes: u32,
}

impl BatchHasher {
    fn new() -> Self {
        Self {
            h1: 0xcbf29ce484222325,
            h2: 0x9e3779b97f4a7c15,
            bytes: 0,
        }
    }

    fn write(&mut self, data: &[u8]) {
        self.bytes = self.bytes.wrapping_add(data.len() as u32);
        for &byte in data {
            self.h1 ^= u64::from(byte);
            self.h1 = self.h1.wrapping_mul(0x100000001b3);
            self.h2 = self.h2.wrapping_add(u64::from(byte));
            self.h2 = self.h2.wrapping_mul(0x517cc1b727220a95).rotate_left(7);
        }
    }

    fn finish(self) -> BatchKey {
        BatchKey {
            h1: self.h1 ^ (self.h1 >> 32),
            h2: self.h2 ^ (self.h2 >> 32),
            bytes: self.bytes,
        }
    }
}

#[derive(Default)]
pub(super) struct Retention {
    previous: FxHashSet<BatchKey>,
    pipeline: Option<wgpu::RenderPipeline>,
    layer: Option<Layer>,
}

impl Retention {
    pub(super) fn clear_layer(&mut self) {
        self.previous.clear();
        self.layer = None;
    }
}

struct Layer {
    size: Size<DevicePixels>,
    keys: Vec<BatchKey>,
    rect: PixelRect,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    unused_frames: usize,
}

#[derive(Clone, Copy)]
struct PixelRect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl PixelRect {
    fn new(bounds: Bounds<ScaledPixels>, size: Size<DevicePixels>) -> Self {
        Self {
            left: (bounds.origin.x.0.floor() as u32).min(size.width.0 as u32),
            top: (bounds.origin.y.0.floor() as u32).min(size.height.0 as u32),
            right: (bounds.right().0.ceil() as u32).min(size.width.0 as u32),
            bottom: (bounds.bottom().0.ceil() as u32).min(size.height.0 as u32),
        }
    }

    fn area(self) -> u64 {
        u64::from(self.right.saturating_sub(self.left))
            * u64::from(self.bottom.saturating_sub(self.top))
    }

    fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn scissor(self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_scissor_rect(
            self.left,
            self.top,
            self.right - self.left,
            self.bottom - self.top,
        );
    }
}

struct BatchInfo {
    key: BatchKey,
    rect: PixelRect,
    pixels: u64,
}

pub(super) struct Reuse {
    pub range: Range<usize>,
    pub fill: bool,
}

impl Retention {
    pub(super) fn prepare(
        &mut self,
        core: &WgpuRendererCore,
        scene: &Scene,
        batches: &[PrimitiveBatch],
        size: Size<DevicePixels>,
        quads_to_skip: usize,
    ) -> Option<Reuse> {
        let _trace = FrameTrace::begin(c"GPU cache lookup");
        let bytes = size.width.0 as u64 * size.height.0 as u64 * 4;
        if bytes > TEXTURE_BYTE_LIMIT
            || !matches!(
                core.target_format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
        {
            self.clear_layer();
            return None;
        }
        if self.layer.as_ref().is_some_and(|layer| layer.size != size) {
            self.clear_layer();
        }

        let info: Vec<_> = batches
            .iter()
            .map(|batch| batch_info(core, scene, batch, size, quads_to_skip))
            .collect();

        let reuse = self.layer.as_mut().and_then(|layer| {
            let start = info.windows(layer.keys.len()).position(|window| {
                window
                    .iter()
                    .zip(&layer.keys)
                    .all(|(item, key)| item.as_ref().is_some_and(|item| item.key == *key))
            })?;
            layer.unused_frames = 0;
            Some(Reuse {
                range: start..start + layer.keys.len(),
                fill: false,
            })
        });
        let result = reuse.or_else(|| {
            if let Some(layer) = &mut self.layer {
                layer.unused_frames += 1;
                if layer.unused_frames >= MAX_UNUSED_FRAMES {
                    self.layer = None;
                }
            }

            // Fill only for a contiguous run of repeated batches. Replacing it
            // in place preserves ordering even if other pixels overlap the run.
            let mut best = None;
            for (start, first) in info.iter().enumerate() {
                let Some(first) = first
                    .as_ref()
                    .filter(|item| self.previous.contains(&item.key))
                else {
                    continue;
                };
                let mut rect = first.rect;
                let mut pixels = first.pixels;
                for (offset, item) in info[start + 1..].iter().enumerate() {
                    let Some(item) = item
                        .as_ref()
                        .filter(|item| self.previous.contains(&item.key))
                    else {
                        break;
                    };
                    rect = rect.union(item.rect);
                    pixels += item.pixels;
                    let end = start + offset + 2;
                    let savings = pixels.saturating_sub(rect.area());
                    if end - start >= MIN_BATCHES
                        && savings > 0
                        && best
                            .as_ref()
                            .is_none_or(|(best_savings, _, _)| savings > *best_savings)
                    {
                        best = Some((savings, start..end, rect));
                    }
                }
            }
            let (_, range, rect) = best?;
            let keys = info[range.clone()]
                .iter()
                .map(|item| item.as_ref().unwrap().key)
                .collect();
            let pipeline = self.pipeline.get_or_insert_with(|| create_pipeline(core));
            let layer = self
                .layer
                .get_or_insert_with(|| Layer::new(core, size, pipeline));
            #[cfg(target_os = "android")]
            if FrameTrace::enabled() {
                FrameTrace::counter(c"GPU cached composite pixels", rect.area() as i64);
            }
            layer.keys = keys;
            layer.rect = rect;
            layer.unused_frames = 0;
            Some(Reuse { range, fill: true })
        });
        self.previous.clear();
        self.previous
            .extend(info.into_iter().flatten().map(|item| item.key));
        result
    }

    pub(super) fn fill_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        #[cfg(target_os = "android")] timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> wgpu::RenderPass<'a> {
        let layer = self.layer.as_ref().unwrap();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("retained foreground fill"),
            #[cfg(target_os = "android")]
            timestamp_writes,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &layer.view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            ..Default::default()
        });
        layer.rect.scissor(&mut pass);
        pass
    }

    pub(super) fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
        let layer = self.layer.as_ref().unwrap();
        let pipeline = self.pipeline.as_ref().unwrap();
        layer.rect.scissor(pass);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &layer.bind_group, &[]);
        pass.draw(0..3, 0..1);
        pass.set_scissor_rect(0, 0, layer.size.width.0 as u32, layer.size.height.0 as u32);
    }
}

fn create_pipeline(core: &WgpuRendererCore) -> wgpu::RenderPipeline {
    let device = &core.resources.device;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("retained foreground composite"),
        source: wgpu::ShaderSource::Wgsl(include_str!("retained.wgsl").into()),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("retained foreground composite"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: core.target_format,
                blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}

impl Layer {
    fn new(
        core: &WgpuRendererCore,
        size: Size<DevicePixels>,
        pipeline: &wgpu::RenderPipeline,
    ) -> Self {
        let device = &core.resources.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("retained foreground pixels"),
            size: wgpu::Extent3d {
                width: size.width.0 as u32,
                height: size.height.0 as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: core.target_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("retained foreground texture"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        log::info!(
            "GPU foreground cache allocated {} bytes",
            texture.width() as u64 * texture.height() as u64 * 4
        );
        Self {
            size,
            keys: Vec::new(),
            rect: PixelRect::new(Bounds::default(), size),
            view,
            bind_group,
            unused_frames: 0,
        }
    }
}

fn batch_info(
    core: &WgpuRendererCore,
    scene: &Scene,
    batch: &PrimitiveBatch,
    size: Size<DevicePixels>,
    quads_to_skip: usize,
) -> Option<BatchInfo> {
    let screen_area = size.width.0 as u64 * size.height.0 as u64;
    let mut bounds = None::<PixelRect>;
    let mut has_backdrop = false;
    let mut pixels = 0;
    let mut include = |primitive: Bounds<ScaledPixels>, mask: Bounds<ScaledPixels>| {
        let rect = PixelRect::new(primitive.intersect(&mask), size);
        has_backdrop |= rect.area() > screen_area / 3;
        if rect.area() > 0 {
            pixels += rect.area();
            bounds = Some(bounds.map_or(rect, |bounds| bounds.union(rect)));
        }
    };
    let mut hasher = BatchHasher::new();
    macro_rules! describe {
        ($kind:expr, $instances:expr) => {{
            hasher.write(&[$kind]);
            for instance in $instances {
                include(instance.bounds, instance.content_mask.bounds);
                // GPU instance layouts have initialized bytes. Order is the
                // first word and is irrelevant within an ordered batch.
                hasher.write(
                    &unsafe { WgpuRendererCore::instance_bytes(std::slice::from_ref(instance)) }
                        [4..],
                );
            }
        }};
    }
    let generation = |id: &AtlasTextureId| {
        core.resources
            .atlas_texture_bind_groups
            .get(id)
            .map(|texture| texture.texture_generation)
    };

    match batch {
        PrimitiveBatch::Quads(range) if range.start >= quads_to_skip => {
            describe!(0, &scene.quads[range.clone()]);
        }
        PrimitiveBatch::MonochromeSprites { texture_id, range } => {
            let sprites = &scene.monochrome_sprites[range.clone()];
            if sprites
                .iter()
                .any(|sprite| sprite.transformation != TransformationMatrix::unit())
            {
                return None;
            }
            describe!(1, sprites);
            hasher.write(&generation(texture_id)?.to_ne_bytes());
        }
        PrimitiveBatch::PolychromeSprites { texture_id, range } => {
            describe!(2, &scene.polychrome_sprites[range.clone()]);
            hasher.write(&generation(texture_id)?.to_ne_bytes());
        }
        _ => return None,
    }
    let rect = bounds?;
    // Large backgrounds and hero sprites are already a single draw. Keep
    // them on the direct path, including when their opacity is constant.
    if has_backdrop {
        return None;
    }
    Some(BatchInfo {
        key: hasher.finish(),
        rect,
        pixels,
    })
}
