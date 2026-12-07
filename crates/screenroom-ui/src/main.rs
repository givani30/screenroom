#[cfg(target_os = "linux")]
fn main() {
    gpui_platform::application().run(screenroom_ui::open_home);
}

#[cfg(not(target_os = "linux"))]
fn main() {}
