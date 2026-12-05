# GPUI wgpu renderer

This is the Apache-2.0 `gpui-pre-wgpu` crate, version 0.3.12, published from Zed revision `d2a4fb6ded7c470be25d1541281da3882495b65b`. This checkout carries an Android surface initialization change so Screenroom can select a graphics API before opening a native window.

Android automatic mode tries Vulkan first. If renderer initialization returns an error, the first surface and context are released before GLES is tried. For backend acceptance builds, Screenroom can force either API without fallback. A successfully initialized context is reused when the native surface is recreated.

The pinned GPUI Mobile backend preference does not reach the renderer in the upstream revision. The related upstream proposal uses a different GPUI revision and local dependency paths. [GPUI Mobile issue](https://github.com/itsbalamurali/gpui-mobile/issues/66) · [Upstream proposal](https://github.com/itsbalamurali/gpui-mobile/pull/67)
