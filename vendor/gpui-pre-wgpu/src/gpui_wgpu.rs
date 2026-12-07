mod cosmic_text_system;
mod frame_trace;
mod wgpu_atlas;
mod wgpu_context;
mod wgpu_renderer;

pub use cosmic_text_system::*;
pub use wgpu;
pub use wgpu_atlas::*;
pub use wgpu_context::*;
#[cfg(all(
    not(target_family = "wasm"),
    any(test, feature = "bench-support", feature = "test-support")
))]
pub use wgpu_renderer::WgpuHeadlessRenderer;
pub use wgpu_renderer::{GpuContext, WgpuRenderer, WgpuSurfaceConfig};

#[cfg(target_os = "android")]
pub use wgpu_renderer::{
    AndroidGraphicsBackend, ScreenroomBackdropStyle, set_android_graphics_backend,
    set_screenroom_backdrop_style, set_screenroom_hero_visible, set_screenroom_home,
};
