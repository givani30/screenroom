use super::*;
use gpui::{linear_color_stop, linear_gradient, rgb, rgba};

/// Dynamic ambient glow and left editorial scrim parameters for the fused
/// Home backdrop shader on Android Vulkan.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScreenroomBackdropStyle {
    pub glow_rgb: [f32; 3],
    pub glow_strength: f32,
    pub left_scrim_strength: f32,
    pub left_scrim_width: f32,
    pub details_mode: bool,
}

thread_local! {
    static HOME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static STYLE: std::cell::Cell<ScreenroomBackdropStyle> = const {
        std::cell::Cell::new(ScreenroomBackdropStyle {
            glow_rgb: [0.075, 0.105, 0.165],
            glow_strength: 0.0,
            left_scrim_strength: 0.0,
            left_scrim_width: 0.62,
            details_mode: false,
        })
    };
}

pub fn set_screenroom_home(visible: bool) {
    HOME.set(visible);
}

pub fn set_screenroom_backdrop_style(style: ScreenroomBackdropStyle) {
    STYLE.set(style);
}

pub(super) struct Composition {
    pub tint_index: usize,
    pub sprite_indices: SmallVec<[usize; 2]>,
    textures: [AtlasTextureId; 2],
    params: [[f32; 4]; 8],
}

impl Composition {
    pub fn from_scene(
        core: &WgpuRendererCore,
        scene: &Scene,
        size: Size<DevicePixels>,
        skipped: usize,
    ) -> Option<Self> {
        if !HOME.get() || core.adapter_info.backend != wgpu::Backend::Vulkan || skipped == 0 {
            return None;
        }
        let style = STYLE.get();
        // Home paints the backdrop immediately above the root. Only replace
        // its exact gradient and one or two covering, unrounded image sprites.
        let (tint_index, tint, alpha) =
            scene
                .quads
                .iter()
                .enumerate()
                .skip(skipped)
                .find_map(|(index, quad)| {
                    let bounds = quad.bounds;
                    if bounds.origin != Default::default()
                        || bounds.size.width.0 != size.width.0 as f32
                        || bounds.intersect(&quad.content_mask.bounds) != bounds
                        || quad.border_widths != Default::default()
                        || quad.corner_radii != Default::default()
                    {
                        return None;
                    }
                    let alpha = if style.details_mode {
                        (quad.background
                            == linear_gradient(
                                180.0,
                                linear_color_stop(rgba(0x0a0d1300), 0.30),
                                linear_color_stop(rgb(0x0a0d13), 1.0),
                            ))
                        .then_some(0x00u32)?
                    } else {
                        [0x33u32, 0xa6].into_iter().find(|alpha| {
                            quad.background
                                == linear_gradient(
                                    180.0,
                                    linear_color_stop(rgba(0x0a0d1300 | alpha), 0.0),
                                    linear_color_stop(rgb(0x0a0d13), 1.0),
                                )
                        })?
                    };
                    Some((index, quad, alpha))
                })?;
        let bounds = tint.bounds;
        let mut sprite_indices = SmallVec::<[usize; 2]>::new();
        for (index, sprite) in scene.polychrome_sprites.iter().enumerate() {
            if sprite.order >= tint.order {
                break;
            }
            let visible = sprite.bounds.intersect(&sprite.content_mask.bounds);
            if !visible.intersects(&bounds) {
                continue;
            }
            if visible != bounds
                || sprite.corner_radii != Default::default()
                || sprite.grayscale != false.into()
                || sprite_indices.len() == 2
            {
                return None;
            }
            sprite_indices.push(index);
        }
        let count = sprite_indices.len();
        let first = &scene.polychrome_sprites[*sprite_indices.first()?];
        let last = &scene.polychrome_sprites[*sprite_indices.last()?];
        if first.opacity != 1.0 {
            return None;
        }
        let textures = [first.tile.texture_id, last.tile.texture_id];
        let base_size = core
            .resources
            .atlas_texture_bind_groups
            .get(&textures[0])?
            .size;
        let next_size = core
            .resources
            .atlas_texture_bind_groups
            .get(&textures[1])?
            .size;
        let uv = |s: &gpui::PolychromeSprite| {
            let tile = s.tile.bounds;
            let x = tile.size.width.0 as f32 / s.bounds.size.width.0;
            let y = tile.size.height.0 as f32 / s.bounds.size.height.0;
            [
                tile.origin.x.0 as f32 - s.bounds.origin.x.0 * x,
                tile.origin.y.0 as f32 - s.bounds.origin.y.0 * y,
                x,
                y,
            ]
        };
        let height = bounds.size.height.0;
        Some(Self {
            tint_index,
            sprite_indices,
            textures,
            params: [
                [
                    2.0,
                    -2.0 * height / size.height.0 as f32,
                    bounds.size.width.0,
                    height,
                ],
                uv(first),
                uv(last),
                [
                    10.0 / 255.0,
                    13.0 / 255.0,
                    19.0 / 255.0,
                    alpha as f32 / 255.0,
                ],
                [if count == 2 { last.opacity } else { 0.0 }, 0.0, 0.0, 0.0],
                [
                    1.0 / base_size[0] as f32,
                    1.0 / base_size[1] as f32,
                    1.0 / next_size[0] as f32,
                    1.0 / next_size[1] as f32,
                ],
                [
                    style.glow_rgb[0],
                    style.glow_rgb[1],
                    style.glow_rgb[2],
                    style.glow_strength,
                ],
                [
                    style.left_scrim_strength,
                    style.left_scrim_width,
                    if style.details_mode { 1.0 } else { 0.0 },
                    0.0,
                ],
            ],
        })
    }
}

pub(super) struct Pipeline {
    single: wgpu::RenderPipeline,
    crossfade: wgpu::RenderPipeline,
    buffer: wgpu::Buffer,
    params: wgpu::BindGroup,
}

impl Pipeline {
    pub fn new(core: &WgpuRendererCore) -> Self {
        let resources = &core.resources;
        let device = &resources.device;
        let params = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Home backdrop parameters"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture = &resources.bind_group_layouts.texture;
        let shader_source = if device.features().contains(wgpu::Features::SHADER_F16) {
            include_str!("backdrop_f16.wgsl")
        } else {
            include_str!("backdrop.wgsl")
        };
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Home backdrop"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
        let build = |label: &str, entry_point: &str, layouts: &[Option<&wgpu::BindGroupLayout>]| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: core.target_format,
                        // Backdrop covers an already-cleared opaque background.
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let single = build(
            "Home backdrop single",
            "fs_single",
            &[Some(&params), Some(texture)],
        );
        let crossfade = build(
            "Home backdrop crossfade",
            "fs_crossfade",
            &[Some(&params), Some(texture), Some(texture)],
        );
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 128,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &params,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        Self {
            single,
            crossfade,
            buffer,
            params,
        }
    }

    pub fn draw(
        &self,
        frame: &Composition,
        core: &WgpuRendererCore,
        pass: &mut wgpu::RenderPass<'_>,
    ) {
        core.resources
            .queue
            .write_buffer(&self.buffer, 0, bytemuck::bytes_of(&frame.params));
        let count = frame.sprite_indices.len();
        pass.set_pipeline(if count == 2 {
            &self.crossfade
        } else {
            &self.single
        });
        pass.set_bind_group(0, &self.params, &[]);
        pass.set_bind_group(
            1,
            &core.resources.atlas_texture_bind_groups[&frame.textures[0]].bind_group,
            &[],
        );
        if count == 2 {
            pass.set_bind_group(
                2,
                &core.resources.atlas_texture_bind_groups[&frame.textures[1]].bind_group,
                &[],
            );
        }
        pass.draw(0..4, 0..1);
        FrameTrace::counter(c"Home backdrop images fused", count as i64);
    }
}
