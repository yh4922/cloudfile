mod app;
mod input;

pub use app::AppView;

use gpui::{
    App, Bounds, Point, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};

pub fn run() {
    gpui::Application::new().run(|cx: &mut App| {
        cx.bind_keys(input::key_bindings());
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                crate::mounts::unmount_all();
                cx.quit();
            }
        })
        .detach();

        // 适配 1366×768 等高 DPI 小屏：默认 1180×760，并固定从左上留白处打开
        let bounds = Bounds {
            origin: Point { x: px(70.), y: px(24.) },
            size: size(px(1180.), px(800.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("CloudFile · 云存储挂载".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(1060.), px(700.))),
                ..Default::default()
            },
            |_window, cx| cx.new(app::AppView::new),
        )
        .expect("无法打开 CloudFile 窗口");
        cx.activate(true);
    });
}
