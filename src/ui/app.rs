use super::transfer_view::TransferView;
use crate::config::{
    AppConfig, CacheMode, Connection, DriveType, MountPrefs, Protocol, ProtocolConfig, S3Config,
    Secret, SftpAuth, SftpConfig, WebDavConfig,
};
use crate::ui::input::TextInput;
use crate::{autostart, logbus, mounts, rclone, secrets, update};
use gpui::{
    div, point, prelude::*, px, rgb, size, svg, AnyElement, App, Bounds, ClickEvent, Context, Div,
    Entity, FocusHandle, Focusable, FontFallbacks, FontWeight, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, ScrollHandle, SharedString, Stateful,
    Subscription, TitlebarOptions, Window, WindowBounds, WindowControlArea, WindowOptions,
};
use std::collections::HashMap;
use std::time::Duration;
use update::ReleaseInfo;

// ───────────────────────── 配色（Clean Neutral · 钴蓝强调） ─────────────────────────

/// 应用画布（页面背景）
const C_SURFACE: u32 = 0xf5f6f8;
const C_FG: u32 = 0x161c28;
/// 卡片 / 面板
const C_RAISED: u32 = 0xffffff;
const C_MUTED: u32 = 0x6b7385;
const C_ACCENT: u32 = 0x0e7c61;
const C_ACCENT_WASH: u32 = 0xe8f6f1;
const C_ACCENT_BORDER: u32 = 0xb9dccf;
const C_DANGER: u32 = 0xc9362b;
const C_DANGER_DEEP: u32 = 0x9e2a22;
const C_DANGER_WASH: u32 = 0xfdecea;
const C_DANGER_BORDER: u32 = 0xf0c6c2;
const C_BORDER: u32 = 0xe4e8ef;
const C_CONTROL: u32 = 0xd6dde8;
const C_PRIMARY: u32 = 0x2563eb;
const C_PRIMARY_DEEP: u32 = 0x1d4ed8;
const C_PRIMARY_WASH: u32 = 0xeef4ff;
const C_PLASTIC: u32 = 0xf7f8fa;
const C_PLASTIC_DEEP: u32 = 0xeef1f6;
const C_SIDEBAR: u32 = 0xffffff;
const C_ALUMINUM_DEEP: u32 = 0xb4bccb;
const C_WARN: u32 = 0x9a6700;
const C_TITLEBAR: u32 = 0xffffff;
const WHITE: u32 = 0xffffff;

fn app_font() -> gpui::Font {
    let (primary, fallbacks) = if cfg!(windows) {
        (
            "Segoe UI",
            vec![
                "Microsoft YaHei UI".to_string(),
                "Microsoft YaHei".to_string(),
                "Segoe UI Emoji".to_string(),
            ],
        )
    } else {
        (
            "Helvetica Neue",
            vec![
                "PingFang SC".to_string(),
                "Hiragino Sans GB".to_string(),
                "Apple Color Emoji".to_string(),
            ],
        )
    };
    gpui::Font {
        fallbacks: Some(FontFallbacks::from_fonts(fallbacks)),
        ..gpui::font(primary)
    }
}

/// 统一的矢量图标（lucide，24x24 线性图标，颜色由 text_color 着色）。
fn icon_svg(name: &'static str, size: f32, color: u32) -> gpui::Svg {
    svg()
        .path(SharedString::from(format!("lucide/{name}.svg")))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn mono_font() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else {
        "Menlo"
    }
}

#[derive(Clone, Copy)]
enum KeyTone {
    Plastic,
    Run,
    Stop,
    Outline,
    Ghost,
    DangerGhost,
}

fn key_colors(tone: KeyTone) -> (u32, u32, u32, u32) {
    // (bg, border, fg, hover bg)
    match tone {
        KeyTone::Plastic => (C_RAISED, C_CONTROL, C_FG, C_PLASTIC),
        KeyTone::Run => (C_PRIMARY, C_PRIMARY_DEEP, WHITE, 0x3b76f6),
        KeyTone::Stop => (C_DANGER, C_DANGER_DEEP, WHITE, 0xd6453a),
        KeyTone::Outline => (C_RAISED, C_PRIMARY, C_PRIMARY, C_PRIMARY_WASH),
        KeyTone::Ghost => (C_RAISED, C_RAISED, C_MUTED, C_PLASTIC),
        KeyTone::DangerGhost => (C_RAISED, C_DANGER_BORDER, C_DANGER, C_DANGER_WASH),
    }
}

fn key_base(id: impl Into<SharedString>, tone: KeyTone, small: bool) -> Stateful<Div> {
    let (bg, border, fg, hover) = key_colors(tone);
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(if small { 30. } else { 36. }))
        .px(px(if small { 10. } else { 14. }))
        .rounded(px(if small { 6. } else { 8. }))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_color(rgb(fg))
        .text_size(px(if small { 12. } else { 13. }))
        .font_family(if cfg!(windows) {
            "Segoe UI"
        } else {
            "Helvetica Neue"
        })
        .font_weight(FontWeight(600.))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)))
}

fn key(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    tone: KeyTone,
    small: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into().into();
    let el = key_base(id, tone, small);
    if label.is_empty() {
        el
    } else {
        el.child(label)
    }
}

fn key_icon(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: impl Into<String>,
    tone: KeyTone,
    small: bool,
) -> Stateful<Div> {
    let fg = key_colors(tone).2;
    let label: SharedString = label.into().into();
    key_base(id, tone, small)
        .child(icon_svg(icon, if small { 14. } else { 15. }, fg))
        .child(label)
}

/// 禁用的次要按钮（灰显、默认光标），用于运行中的挂载不可编辑等场景。
fn key_disabled(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    small: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into().into();
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(if small { 30. } else { 36. }))
        .px(px(if small { 10. } else { 14. }))
        .rounded(px(if small { 6. } else { 8. }))
        .bg(rgb(C_RAISED))
        .border_1()
        .border_color(rgb(C_BORDER))
        .text_color(rgb(C_CONTROL))
        .text_size(px(if small { 12. } else { 13. }))
        .font_family(if cfg!(windows) {
            "Segoe UI"
        } else {
            "Helvetica Neue"
        })
        .font_weight(FontWeight(600.))
        .cursor_default()
        .child(label)
}

fn key_icon_right(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: impl Into<String>,
    tone: KeyTone,
    small: bool,
) -> Stateful<Div> {
    let fg = key_colors(tone).2;
    let label: SharedString = label.into().into();
    key_base(id, tone, small)
        .child(label)
        .child(icon_svg(icon, if small { 14. } else { 15. }, fg))
}

fn seg(id: impl Into<SharedString>, label: impl Into<String>, selected: bool) -> Stateful<Div> {
    let label: SharedString = label.into().into();
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .flex_1()
        .h(px(34.))
        .rounded(px(7.))
        .bg(rgb(if selected { C_PRIMARY_WASH } else { C_RAISED }))
        .border_1()
        .border_color(rgb(if selected { C_PRIMARY } else { C_CONTROL }))
        .text_color(rgb(if selected { C_PRIMARY } else { C_MUTED }))
        .text_size(px(12.))
        .font_weight(FontWeight(600.))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(if selected { C_PRIMARY_WASH } else { C_PLASTIC })))
        .child(label)
}

fn seg_icon(
    id: impl Into<SharedString>,
    icon: &'static str,
    label: impl Into<String>,
    selected: bool,
) -> Stateful<Div> {
    let fg = if selected { C_PRIMARY } else { C_MUTED };
    seg(id, "", selected)
        .child(icon_svg(icon, 15., fg))
        .child(label.into())
}

fn legend(text: impl Into<String>, color: u32) -> Div {
    let text: SharedString = text.into().into();
    div()
        .text_size(px(11.))
        .font_weight(FontWeight(600.))
        .text_color(rgb(color))
        .font_family(mono_font())
        .child(text)
}

fn mono(text: impl Into<String>, color: u32) -> Div {
    let text: SharedString = text.into().into();
    div()
        .font_family(mono_font())
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(text)
}

fn badge(text: impl Into<String>, tone: u32, with_dot: bool) -> Div {
    let text: SharedString = text.into().into();
    let mut content = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.))
        .h(px(22.))
        .px(px(7.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(C_BORDER))
        .bg(rgb(C_PLASTIC))
        .text_size(px(11.))
        .font_weight(FontWeight(600.))
        .text_color(rgb(tone))
        .font_family(mono_font());
    if with_dot {
        content = content.child(div().size(px(6.)).rounded(px(3.)).bg(rgb(tone)));
    }
    content.child(text)
}

fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w(px(0.))
        .min_h(px(0.))
        .bg(rgb(C_RAISED))
        .border_1()
        .border_color(rgb(C_BORDER))
        .rounded(px(12.))
        .p(px(16.))
}

fn icon_tile(icon: &'static str, active: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(36.))
        .rounded(px(10.))
        .border_1()
        .border_color(rgb(if active { 0xc7d8fb } else { C_BORDER }))
        .bg(rgb(if active { C_PRIMARY_WASH } else { C_PLASTIC }))
        .child(icon_svg(
            icon,
            18.,
            if active { C_PRIMARY } else { C_MUTED },
        ))
}

fn labeled(label: &str, input: &Entity<TextInput>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .flex_1()
        .min_w(px(0.))
        .child(legend(label, C_MUTED))
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(38.))
                .px(px(10.))
                .bg(rgb(C_RAISED))
                .border_1()
                .border_color(rgb(C_CONTROL))
                .rounded(px(8.))
                .child(input.clone()),
        )
}

fn toggle_switch(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let track = div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .w(px(44.))
        .h(px(24.))
        .px(px(2.))
        .rounded(px(12.))
        .border_1()
        .border_color(rgb(if on { C_PRIMARY_DEEP } else { C_BORDER }))
        .bg(rgb(if on { C_PRIMARY } else { C_PLASTIC_DEEP }))
        .cursor_pointer();
    let track = if on {
        track.justify_end()
    } else {
        track.justify_start()
    };
    track.child(
        div()
            .size(px(18.))
            .rounded(px(9.))
            .bg(rgb(C_RAISED))
            .border_1()
            .border_color(rgb(C_BORDER)),
    )
}

#[cfg(target_os = "windows")]
fn titlebar_button(
    id: &'static str,
    icon: &'static str,
    hover_bg: u32,
    area: WindowControlArea,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h_full()
        .text_color(rgb(C_FG))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover_bg)))
        .window_control_area(area)
        .child(icon_svg(icon, 14., C_FG))
}

#[cfg(target_os = "macos")]
fn traffic_light(
    id: &'static str,
    color: u32,
    icon: &'static str,
    symbol_color: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(13.))
        .rounded_full()
        .bg(rgb(color))
        .cursor_pointer()
        .child(icon_svg(icon, 8., symbol_color))
}

fn protocol_icon(p: Protocol) -> &'static str {
    match p {
        Protocol::S3 => "database",
        Protocol::Sftp => "server",
        Protocol::WebDav => "globe",
    }
}

fn spawn_bg<T, F, G>(cx: &mut Context<AppView>, work: F, done: G)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    G: FnOnce(&mut AppView, T, &mut Context<AppView>) + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    cx.spawn(async move |this, cx| loop {
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
        match rx.try_recv() {
            Ok(value) => {
                let _ = this.update(cx, |this, cx| done(this, value, cx));
                break;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
        }
    })
    .detach();
}

// ───────────────────────── 表单状态 ─────────────────────────

struct StorageForm {
    id: Option<String>,
    protocol: Protocol,
    name: Entity<TextInput>,
    s3_endpoint: Entity<TextInput>,
    s3_region: Entity<TextInput>,
    s3_bucket: Entity<TextInput>,
    s3_prefix: Entity<TextInput>,
    s3_access_key: Entity<TextInput>,
    s3_secret_key: Entity<TextInput>,
    sftp_host: Entity<TextInput>,
    sftp_port: Entity<TextInput>,
    sftp_user: Entity<TextInput>,
    sftp_password: Entity<TextInput>,
    sftp_key_file: Entity<TextInput>,
    sftp_passphrase: Entity<TextInput>,
    sftp_remote_path: Entity<TextInput>,
    dav_url: Entity<TextInput>,
    dav_user: Entity<TextInput>,
    dav_password: Entity<TextInput>,
    dav_remote_path: Entity<TextInput>,
    s3_path_style: bool,
    sftp_auth: SftpAuth,
}

impl StorageForm {
    fn new(cx: &mut Context<AppView>) -> Self {
        let input = |cx: &mut Context<AppView>, ph: &str, masked: bool| {
            cx.new(|cx| TextInput::new(cx, ph, masked))
        };
        Self {
            id: None,
            protocol: Protocol::S3,
            name: input(cx, "例如：素材归档", false),
            s3_endpoint: input(cx, "https://s3.example.com", false),
            s3_region: input(cx, "auto", false),
            s3_bucket: input(cx, "例如：studio-archive", false),
            s3_prefix: input(cx, "可选，例如 archive/", false),
            s3_access_key: input(cx, "输入 Access Key", false),
            s3_secret_key: input(cx, "输入 Secret Key", true),
            sftp_host: input(cx, "例如：build-01.example.com", false),
            sftp_port: input(cx, "22", false),
            sftp_user: input(cx, "例如：deploy", false),
            sftp_password: input(cx, "输入 SFTP 密码", true),
            sftp_key_file: input(cx, "~/.ssh/id_ed25519 的路径", false),
            sftp_passphrase: input(cx, "私钥口令（可选）", true),
            sftp_remote_path: input(cx, "可选，例如 /var/releases", false),
            dav_url: input(cx, "https://dav.example.com", false),
            dav_user: input(cx, "输入 WebDAV 用户名", false),
            dav_password: input(cx, "输入 WebDAV 密码", true),
            dav_remote_path: input(cx, "可选，例如 /docs", false),
            s3_path_style: true,
            sftp_auth: SftpAuth::Password,
        }
    }

    fn set(app: &mut App, input: &Entity<TextInput>, value: &str) {
        input.update(app, |i, cx| i.set_value(value, cx));
    }

    fn clear(&mut self, cx: &mut App) {
        for e in [
            &self.name,
            &self.s3_endpoint,
            &self.s3_region,
            &self.s3_bucket,
            &self.s3_prefix,
            &self.s3_access_key,
            &self.s3_secret_key,
            &self.sftp_host,
            &self.sftp_port,
            &self.sftp_user,
            &self.sftp_password,
            &self.sftp_key_file,
            &self.sftp_passphrase,
            &self.sftp_remote_path,
            &self.dav_url,
            &self.dav_user,
            &self.dav_password,
            &self.dav_remote_path,
        ] {
            Self::set(cx, e, "");
        }
        self.id = None;
        self.protocol = Protocol::S3;
        self.s3_path_style = true;
        self.sftp_auth = SftpAuth::Password;
    }

    fn load(&mut self, conn: &Connection, secret: &Secret, cx: &mut App) {
        self.clear(cx);
        self.id = Some(conn.id.clone());
        self.protocol = conn.protocol;
        Self::set(cx, &self.name, &conn.name);
        match &conn.config {
            ProtocolConfig::S3(c) => {
                Self::set(cx, &self.s3_endpoint, &c.endpoint);
                Self::set(cx, &self.s3_region, &c.region);
                Self::set(cx, &self.s3_bucket, &c.bucket);
                Self::set(cx, &self.s3_prefix, &c.prefix);
                Self::set(cx, &self.s3_access_key, &secret.access_key);
                Self::set(cx, &self.s3_secret_key, &secret.secret_key);
                self.s3_path_style = c.path_style;
            }
            ProtocolConfig::Sftp(c) => {
                Self::set(cx, &self.sftp_host, &c.host);
                Self::set(cx, &self.sftp_port, &c.port.to_string());
                Self::set(cx, &self.sftp_user, &c.user);
                Self::set(cx, &self.sftp_key_file, &c.key_file);
                Self::set(cx, &self.sftp_remote_path, &c.remote_path);
                Self::set(cx, &self.sftp_password, &secret.password);
                Self::set(cx, &self.sftp_passphrase, &secret.key_passphrase);
                self.sftp_auth = c.auth;
            }
            ProtocolConfig::WebDav(c) => {
                Self::set(cx, &self.dav_url, &c.url);
                Self::set(cx, &self.dav_remote_path, &c.remote_path);
                Self::set(cx, &self.dav_user, &secret.access_key);
                Self::set(cx, &self.dav_password, &secret.password);
            }
        }
    }

    fn build_connection(
        &self,
        id: String,
        existing_prefs: Option<MountPrefs>,
        cx: &App,
    ) -> Connection {
        let val = |e: &Entity<TextInput>| e.read(cx).value().trim().to_string();
        let name = val(&self.name);
        let config = match self.protocol {
            Protocol::S3 => ProtocolConfig::S3(S3Config {
                endpoint: val(&self.s3_endpoint),
                region: {
                    let r = val(&self.s3_region);
                    if r.is_empty() {
                        "auto".to_string()
                    } else {
                        r
                    }
                },
                bucket: val(&self.s3_bucket),
                prefix: val(&self.s3_prefix),
                path_style: self.s3_path_style,
            }),
            Protocol::Sftp => ProtocolConfig::Sftp(SftpConfig {
                host: val(&self.sftp_host),
                port: val(&self.sftp_port).parse().unwrap_or(22),
                user: val(&self.sftp_user),
                auth: self.sftp_auth,
                key_file: val(&self.sftp_key_file),
                remote_path: val(&self.sftp_remote_path),
            }),
            Protocol::WebDav => ProtocolConfig::WebDav(WebDavConfig {
                url: val(&self.dav_url),
                remote_path: val(&self.dav_remote_path),
            }),
        };
        Connection {
            id,
            name,
            protocol: self.protocol,
            config,
            mount: existing_prefs.unwrap_or_default(),
        }
    }

    fn build_secret(&self, cx: &App) -> Secret {
        let val = |e: &Entity<TextInput>| e.read(cx).value().trim().to_string();
        match self.protocol {
            Protocol::S3 => Secret {
                access_key: val(&self.s3_access_key),
                secret_key: val(&self.s3_secret_key),
                ..Default::default()
            },
            Protocol::Sftp => Secret {
                password: val(&self.sftp_password),
                key_passphrase: val(&self.sftp_passphrase),
                ..Default::default()
            },
            Protocol::WebDav => Secret {
                access_key: val(&self.dav_user),
                password: val(&self.dav_password),
                ..Default::default()
            },
        }
    }
}

struct WizardState {
    step: usize,
    storage_id: Option<String>,
    sub: String,
    selected_dir: Option<String>,
    edit_id: Option<String>,
    dirs: Vec<String>,
    dirs_loading: bool,
    dirs_error: Option<String>,
    dir_request: u64,
    read_only: bool,
    cache: CacheMode,
    drive_type: DriveType,
    win_drive: Option<String>,
    mac_path: Entity<TextInput>,
    label_input: Entity<TextInput>,
    busy: bool,
}

#[derive(Clone)]
enum StorageTest {
    Testing,
    Ok(u128),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Mounts,
    Storages,
    Settings,
    StorageForm,
    MountWizard,
}

#[derive(Clone)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading,
    Ready(String),
    Error(String),
}

struct EngineInfo {
    version: Option<String>,
    winfsp: bool,
    fuse_t: bool,
}

// ───────────────────────── 主视图 ─────────────────────────

struct ScrollDrag {
    id: &'static str,
    grab: f32,
}

/// WebDAV 不允许直接挂载根目录：根目录在部分 WebDAV 服务上禁止上传文件，
/// 且外部变更无法及时感知。要求至少选择一个子目录。
fn webdav_root_blocked(conn: &Connection, sub: &str) -> bool {
    matches!(conn.config, ProtocolConfig::WebDav(_)) && sub.trim_matches('/').is_empty()
}

fn browse_display(conn: &Connection, sub: &str) -> String {
    if matches!(conn.config, ProtocolConfig::Sftp(_)) {
        let p = rclone::normalize_sftp_path(sub);
        match p.as_str() {
            "~" => "~（用户主目录）".to_string(),
            "/" => "/（服务器根目录）".to_string(),
            _ => p,
        }
    } else {
        let trimmed = sub.trim_matches('/');
        if trimmed.is_empty() {
            "/（根目录）".to_string()
        } else {
            format!("/{trimmed}")
        }
    }
}

/// (viewport_height, max_scroll, thumb_height, thumb_top)
fn scroll_metrics(handle: &ScrollHandle) -> (f32, f32, f32, f32) {
    let vh = handle.bounds().size.height / px(1.);
    let max = (handle.max_offset().height / px(1.)).max(0.);
    if vh <= 1. || max <= 0.5 {
        return (vh, max, 0., 0.);
    }
    let thumb_h = (vh * vh / (vh + max)).clamp(28., vh);
    let travel = (vh - thumb_h).max(0.);
    let offset = (-(handle.offset().y / px(1.))).clamp(0., max);
    let top = if max > 0. { offset / max * travel } else { 0. };
    (vh, max, thumb_h, top)
}

pub struct AppView {
    focus_handle: FocusHandle,
    screen: Screen,
    config: AppConfig,
    mounts: Vec<mounts::MountSpec>,
    logs: Vec<logbus::LogEntry>,
    last_log_seq: u64,
    form: StorageForm,
    form_status: Option<(String, bool)>,
    form_testing: bool,
    storage_tests: HashMap<String, StorageTest>,
    wizard: WizardState,
    mac_root_input: Entity<TextInput>,
    autostart: bool,
    engine: EngineInfo,
    update: UpdateState,
    update_busy: bool,
    status: Option<(String, bool)>,
    confirm_delete: Option<String>,
    confirm_remove: Option<String>,
    native_window: Option<crate::tray::NativeWindow>,
    tray: Option<crate::tray::TrayHandle>,
    mounts_scroll: ScrollHandle,
    storages_scroll: ScrollHandle,
    settings_scroll: ScrollHandle,
    form_scroll: ScrollHandle,
    wizard_scroll: ScrollHandle,
    dir_scroll: ScrollHandle,
    scroll_drag: Option<ScrollDrag>,
    scroll_snapshot: HashMap<&'static str, (f32, f32)>,
    dir_jump: Entity<TextInput>,
    _dir_jump_sub: Subscription,
    dir_jump_query: String,
    dir_jump_match: Option<usize>,
    dir_jump_focus_pending: bool,
    show_hidden_dirs: bool,
    transfer_snapshot: crate::transfers::TransferSnapshot,
    transfer_window: Option<gpui::WindowHandle<TransferView>>,
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AppView {
    pub fn new(cx: &mut Context<Self>, native_window: Option<crate::tray::NativeWindow>) -> Self {
        let _ = crate::config::ensure_data_dir();
        let config = AppConfig::load();
        let saved_mounts = mounts::load_mounts();
        let logs = logbus::since(0);
        let last_log_seq = logs.last().map(|e| e.seq).unwrap_or(0);
        let form = StorageForm::new(cx);
        let mac_root = config.settings.mac_root.clone();
        let mac_root_input = cx.new(|cx| {
            let mut i = TextInput::new(cx, "~/CloudFile", false);
            i.set_value(&mac_root, cx);
            i
        });
        let mac_path = cx.new(|cx| TextInput::new(cx, "留空则使用默认路径", false));
        let label_input = cx.new(|cx| TextInput::new(cx, "留空使用默认名称", false));
        let dir_jump = cx.new(|cx| TextInput::new(cx, "输入字母定位文件夹…", false));
        let dir_jump_sub = cx.observe(&dir_jump, |this, _input, cx| {
            this.on_dir_jump_changed(cx);
        });
        let engine = EngineInfo {
            version: rclone::rclone_version(),
            winfsp: mounts::winfsp_installed(),
            fuse_t: mounts::fuse_t_installed(),
        };
        let autostart_on = autostart::is_enabled();
        let first_storage = config.connections.first().map(|c| c.id.clone());
        let default_read_only = config.settings.default_read_only;
        let default_cache = config.settings.default_cache;
        let default_drive_type = config.settings.default_drive_type;
        let auto_check = config.settings.auto_check_update;
        let restore_specs: Vec<mounts::MountSpec> = saved_mounts
            .iter()
            .filter(|m| m.auto_mount)
            .cloned()
            .collect();

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            screen: Screen::Mounts,
            config,
            mounts: saved_mounts,
            logs,
            last_log_seq,
            form,
            form_status: None,
            form_testing: false,
            storage_tests: HashMap::new(),
            wizard: WizardState {
                step: 0,
                storage_id: first_storage,
                sub: String::new(),
                selected_dir: None,
                edit_id: None,
                dirs: Vec::new(),
                dirs_loading: false,
                dirs_error: None,
                dir_request: 0,
                read_only: default_read_only,
                cache: default_cache,
                drive_type: default_drive_type,
                win_drive: None,
                mac_path,
                label_input,
                busy: false,
            },
            mac_root_input,
            autostart: autostart_on,
            engine,
            update: UpdateState::Idle,
            update_busy: false,
            status: None,
            confirm_delete: None,
            confirm_remove: None,
            native_window,
            tray: None,
            mounts_scroll: ScrollHandle::new(),
            storages_scroll: ScrollHandle::new(),
            settings_scroll: ScrollHandle::new(),
            form_scroll: ScrollHandle::new(),
            wizard_scroll: ScrollHandle::new(),
            dir_scroll: ScrollHandle::new(),
            scroll_drag: None,
            scroll_snapshot: HashMap::new(),
            dir_jump,
            _dir_jump_sub: dir_jump_sub,
            dir_jump_query: String::new(),
            dir_jump_match: None,
            dir_jump_focus_pending: false,
            show_hidden_dirs: false,
            transfer_snapshot: crate::transfers::snapshot(),
            transfer_window: None,
        };

        // 托盘初始化（等事件循环启动后在主线程创建）与事件轮询
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, cx| this.init_tray(cx));
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let alive = this
                    .update(cx, |this, cx| {
                        this.poll_tray(cx);
                        this.sync_scrollbars(cx);
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();

        // 日志轮询
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let alive = this
                .update(cx, |this, cx| {
                    let mut changed = false;
                    let entries = logbus::since(this.last_log_seq);
                    if !entries.is_empty() {
                        this.last_log_seq =
                            entries.last().map(|e| e.seq).unwrap_or(this.last_log_seq);
                        this.logs.extend(entries);
                        if this.logs.len() > 300 {
                            let overflow = this.logs.len() - 300;
                            this.logs.drain(0..overflow);
                        }
                        changed = true;
                    }
                    if this.refresh_transfers(cx) {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        })
        .detach();

        // 启动时恢复上次保存的挂载
        if !restore_specs.is_empty() && rclone::rclone_path().is_some() {
            let conns = view.config.connections.clone();
            let settings = view.config.settings.clone();
            spawn_bg(
                cx,
                move || {
                    let mut out = Vec::new();
                    for spec in restore_specs {
                        if let Some(conn) = conns.iter().find(|c| c.id == spec.storage_id) {
                            let secret = secrets::load(&conn.id).unwrap_or_default();
                            let res = mounts::mount(&spec, conn, &secret, &settings);
                            out.push((spec.id.clone(), res));
                        }
                    }
                    out
                },
                |this, results, cx| {
                    let mut changed = false;
                    for (id, res) in results {
                        if let Ok(target) = res {
                            if let Some(m) = this.mounts.iter_mut().find(|m| m.id == id) {
                                m.target = Some(target);
                                changed = true;
                            }
                        }
                    }
                    if changed {
                        let _ = mounts::save_mounts(&this.mounts);
                    }
                    cx.notify();
                },
            );
        }

        if auto_check {
            view.check_update(cx);
        }
        view
    }

    fn set_status(&mut self, ok: bool, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Some((msg.into(), ok));
        cx.notify();
    }

    fn init_tray(&mut self, cx: &mut Context<Self>) {
        if self.tray.is_some() {
            return;
        }
        let Some(native) = self.native_window else {
            return;
        };
        match crate::tray::TrayHandle::create(native) {
            Ok(tray) => {
                self.tray = Some(tray);
                self.poll_tray(cx);
            }
            Err(e) => {
                logbus::push("system", "WARN", format!("系统托盘初始化失败：{e}"));
            }
        }
    }

    fn poll_tray(&mut self, cx: &mut Context<Self>) {
        let running = self
            .mounts
            .iter()
            .filter(|m| mounts::is_running(&m.id))
            .count();
        let total = self.mounts.len();
        let engine_ready = self.engine.version.is_some();
        let mut show = false;
        let mut quit = false;
        if let Some(tray) = self.tray.as_mut() {
            tray.update_status(running, total, engine_ready);
            for cmd in tray.poll() {
                match cmd {
                    crate::tray::TrayCommand::Show => show = true,
                    crate::tray::TrayCommand::Hide => tray.hide_window(),
                    crate::tray::TrayCommand::Quit => quit = true,
                }
            }
        }
        if show {
            if let Some(tray) = self.tray.as_ref() {
                tray.show_window();
            }
        }
        if quit {
            self.request_quit(cx);
        }
    }

    fn request_quit(&mut self, cx: &mut Context<Self>) {
        logbus::push("system", "INFO", "正在退出 CloudFile 并卸载全部挂载");
        mounts::unmount_all();
        cx.quit();
    }

    fn storage_name(&self, id: &str) -> String {
        self.config
            .connection(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "（已删除的云存储）".to_string())
    }

    fn reset_wizard_defaults(&mut self, cx: &mut Context<Self>) {
        let s = self.config.settings.clone();
        self.wizard.step = 0;
        self.wizard.sub.clear();
        self.wizard.selected_dir = None;
        self.wizard.edit_id = None;
        self.wizard.dirs.clear();
        self.wizard.dirs_error = None;
        self.wizard.dirs_loading = false;
        self.wizard.busy = false;
        self.wizard.read_only = s.default_read_only;
        self.wizard.cache = s.default_cache;
        self.wizard.drive_type = s.default_drive_type;
        self.wizard.win_drive = None;
        self.wizard.mac_path.update(cx, |i, cx| i.set_value("", cx));
        self.wizard
            .label_input
            .update(cx, |i, cx| i.set_value("", cx));
        self.clear_dir_jump(cx);
        self.dir_scroll.set_offset(point(px(0.), px(0.)));
    }

    // ───────────── 云存储 ─────────────

    fn open_new_storage(&mut self, cx: &mut Context<Self>) {
        self.form.clear(cx);
        self.form_status = None;
        self.screen = Screen::StorageForm;
        self.status = None;
        cx.notify();
    }

    fn open_edit_storage(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(conn) = self.config.connection(id).cloned() {
            let secret = secrets::load(id).unwrap_or_default();
            self.form.load(&conn, &secret, cx);
            self.form_status = None;
            self.screen = Screen::StorageForm;
            self.status = None;
            cx.notify();
        }
    }

    fn save_storage(&mut self, cx: &mut Context<Self>) {
        let editing = self.form.id.clone();
        let id = editing
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        let prefs = self.config.connection(&id).map(|c| c.mount.clone());
        let conn = self.form.build_connection(id.clone(), prefs, cx);
        if let Err(e) = mounts::validate_connection(&conn) {
            self.form_status = Some((format!("无法保存：{e}"), false));
            cx.notify();
            return;
        }
        let secret = self.form.build_secret(cx);
        if let Err(e) = secrets::store(&conn.id, &secret) {
            self.form_status = Some((format!("无法保存凭据：{e}"), false));
            cx.notify();
            return;
        }
        if let Some(existing) = self.config.connection_mut(&conn.id) {
            *existing = conn.clone();
        } else {
            self.config.connections.push(conn.clone());
        }
        if let Err(e) = self.config.save() {
            self.form_status = Some((e, false));
            cx.notify();
            return;
        }
        let msg = if editing.is_some() {
            format!("已保存云存储「{}」", conn.name)
        } else {
            format!("已新建云存储「{}」", conn.name)
        };
        logbus::push("system", "INFO", msg.clone());
        self.storage_tests.remove(&conn.id);
        self.screen = Screen::Storages;
        self.status = Some((msg, true));
        cx.notify();
    }

    fn test_form_storage(&mut self, cx: &mut Context<Self>) {
        if self.form_testing {
            return;
        }
        let id = self.form.id.clone().unwrap_or_else(|| "new".to_string());
        let conn = self.form.build_connection(id, None, cx);
        if let Err(e) = mounts::validate_connection(&conn) {
            self.form_status = Some((format!("无法测试：{e}"), false));
            cx.notify();
            return;
        }
        let secret = self.form.build_secret(cx);
        let name = conn.name.clone();
        self.form_testing = true;
        self.form_status = Some(("正在测试连接…".into(), true));
        cx.notify();
        spawn_bg(
            cx,
            move || rclone::test_connection(&conn, &secret),
            move |this, res, cx| {
                this.form_testing = false;
                match res {
                    Ok(ms) => {
                        let msg = format!("连接成功 · {ms} ms");
                        logbus::push(&name, "INFO", msg.clone());
                        this.form_status = Some((msg, true));
                    }
                    Err(e) => {
                        let msg = format!("连接失败：{e}");
                        logbus::push(&name, "ERROR", msg.clone());
                        this.form_status = Some((msg, false));
                    }
                }
                cx.notify();
            },
        );
    }

    fn test_storage(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(conn) = self.config.connection(id).cloned() else {
            return;
        };
        self.storage_tests
            .insert(id.to_string(), StorageTest::Testing);
        cx.notify();
        let key = id.to_string();
        spawn_bg(
            cx,
            {
                let conn = conn.clone();
                move || {
                    let secret = secrets::load(&conn.id).unwrap_or_default();
                    rclone::test_connection(&conn, &secret)
                }
            },
            move |this, res, cx| {
                let name = this.storage_name(&key);
                match res {
                    Ok(ms) => {
                        logbus::push(&name, "INFO", format!("连接成功 · {ms} ms"));
                        this.storage_tests.insert(key.clone(), StorageTest::Ok(ms));
                    }
                    Err(e) => {
                        logbus::push(&name, "ERROR", format!("连接失败：{e}"));
                        this.storage_tests
                            .insert(key.clone(), StorageTest::Failed(e));
                    }
                }
                cx.notify();
            },
        );
    }

    fn delete_storage(&mut self, id: &str, cx: &mut Context<Self>) {
        let name = self.storage_name(id);
        let affected: Vec<String> = self
            .mounts
            .iter()
            .filter(|m| m.storage_id == id)
            .map(|m| m.id.clone())
            .collect();
        for mid in &affected {
            if mounts::is_running(mid) {
                let label = self
                    .mounts
                    .iter()
                    .find(|m| m.id == *mid)
                    .map(|m| m.label.clone())
                    .unwrap_or_default();
                let _ = mounts::unmount(mid, &label);
            }
        }
        self.mounts.retain(|m| m.storage_id != id);
        let _ = mounts::save_mounts(&self.mounts);
        let _ = secrets::delete(id);
        self.config.connections.retain(|c| c.id != id);
        if let Err(e) = self.config.save() {
            self.set_status(false, e, cx);
            return;
        }
        self.storage_tests.remove(id);
        if self.form.id.as_deref() == Some(id) {
            self.form.clear(cx);
        }
        if self.wizard.storage_id.as_deref() == Some(id) {
            self.wizard.storage_id = self.config.connections.first().map(|c| c.id.clone());
        }
        let msg = format!("已删除云存储「{name}」及其挂载配置");
        logbus::push("system", "INFO", msg.clone());
        self.screen = Screen::Storages;
        self.status = Some((msg, true));
        cx.notify();
    }

    // ───────────── 挂载向导 ─────────────

    fn load_dirs(&mut self, cx: &mut Context<Self>) {
        self.wizard.dir_request += 1;
        let req = self.wizard.dir_request;
        self.wizard.selected_dir = None;
        self.clear_dir_jump(cx);
        self.dir_scroll.set_offset(point(px(0.), px(0.)));
        if self.wizard.step == 1 {
            self.dir_jump_focus_pending = true;
        }
        let Some(conn) = self
            .wizard
            .storage_id
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned()
        else {
            self.wizard.dirs.clear();
            self.wizard.dirs_error = None;
            self.wizard.dirs_loading = false;
            cx.notify();
            return;
        };
        let sub = self.wizard.sub.clone();
        self.wizard.dirs_loading = true;
        self.wizard.dirs_error = None;
        cx.notify();
        spawn_bg(
            cx,
            move || {
                let secret = secrets::load(&conn.id).unwrap_or_default();
                rclone::list_dirs(&conn, &secret, &sub)
            },
            move |this, res, cx| {
                if this.wizard.dir_request != req {
                    return;
                }
                this.wizard.dirs_loading = false;
                this.dir_scroll.set_offset(point(px(0.), px(0.)));
                this.dir_jump_match = None;
                match res {
                    Ok(dirs) => {
                        this.wizard.dirs = dirs;
                        this.wizard.dirs_error = None;
                    }
                    Err(e) => {
                        this.wizard.dirs.clear();
                        this.wizard.dirs_error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    fn begin_browse(&mut self, cx: &mut Context<Self>) {
        let conn = self
            .wizard
            .storage_id
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned();
        self.wizard.sub = conn
            .as_ref()
            .map(rclone::initial_browse_path)
            .unwrap_or_default();
        self.wizard.selected_dir = None;
        self.dir_jump_focus_pending = true;
        self.load_dirs(cx);
    }

    fn open_new_mount(&mut self, preset_storage: Option<String>, cx: &mut Context<Self>) {
        self.reset_wizard_defaults(cx);
        self.wizard.storage_id =
            preset_storage.or_else(|| self.config.connections.first().map(|c| c.id.clone()));
        self.wizard.step = 0;
        self.screen = Screen::MountWizard;
        self.status = None;
        cx.notify();
    }

    fn open_mount_from_storage(&mut self, storage_id: String, cx: &mut Context<Self>) {
        self.reset_wizard_defaults(cx);
        self.wizard.storage_id = Some(storage_id);
        self.wizard.step = 1;
        self.screen = Screen::MountWizard;
        self.status = None;
        self.begin_browse(cx);
    }

    fn open_edit_mount(&mut self, id: &str, cx: &mut Context<Self>) {
        if mounts::is_running(id) {
            self.set_status(false, "该挂载正在运行，请先卸载后再修改配置", cx);
            return;
        }
        let Some(spec) = self.mounts.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        self.confirm_remove = None;
        self.reset_wizard_defaults(cx);
        self.wizard.edit_id = Some(spec.id.clone());
        self.wizard.storage_id = Some(spec.storage_id.clone());
        self.wizard.sub = self
            .config
            .connection(&spec.storage_id)
            .map(|c| rclone::normalize_browse_path(c, &spec.path))
            .unwrap_or_else(|| spec.path.clone());
        self.wizard.selected_dir = None;
        self.wizard.read_only = spec.prefs.read_only;
        self.wizard.cache = spec.prefs.cache_mode;
        self.wizard.drive_type = spec.prefs.drive_type;
        self.wizard.win_drive = spec
            .prefs
            .win_drive
            .clone()
            .or_else(|| spec.target.as_deref().and_then(mounts::normalize_drive));
        let mac = spec.prefs.mac_path.clone().unwrap_or_default();
        self.wizard
            .mac_path
            .update(cx, |i, cx| i.set_value(&mac, cx));
        self.wizard
            .label_input
            .update(cx, |i, cx| i.set_value(&spec.label, cx));
        let blocked_root = self
            .config
            .connection(&spec.storage_id)
            .map(|c| webdav_root_blocked(c, &self.wizard.sub))
            .unwrap_or(false);
        self.wizard.step = if blocked_root { 1 } else { 2 };
        self.screen = Screen::MountWizard;
        self.status = None;
        self.load_dirs(cx);
    }

    fn confirm_wizard(&mut self, cx: &mut Context<Self>) {
        if self.wizard.busy {
            return;
        }
        let Some(storage_id) = self.wizard.storage_id.clone() else {
            self.wizard.step = 0;
            self.set_status(false, "请先选择云存储", cx);
            return;
        };
        let Some(conn) = self.config.connection(&storage_id).cloned() else {
            self.set_status(false, "所选云存储不存在", cx);
            return;
        };
        if webdav_root_blocked(&conn, &self.wizard.sub) {
            self.wizard.step = 1;
            self.status = Some((
                "WebDAV 不能直接挂载根目录，请选择一个子目录".to_string(),
                false,
            ));
            self.load_dirs(cx);
            return;
        }
        let auto_label = mounts::make_label(&conn.name, &self.wizard.sub);
        let custom_label = self.wizard.label_input.read(cx).value().trim().to_string();
        let label = if custom_label.is_empty() {
            auto_label
        } else {
            custom_label
        };
        let mac_path = self.wizard.mac_path.read(cx).value().trim().to_string();
        let prefs = MountPrefs {
            read_only: self.wizard.read_only,
            cache_mode: self.wizard.cache,
            drive_type: self.wizard.drive_type,
            win_drive: self.wizard.win_drive.clone(),
            mac_path: if mac_path.is_empty() {
                None
            } else {
                Some(mac_path)
            },
        };
        let editing = self.wizard.edit_id.clone();
        if let Some(id) = editing.as_deref() {
            if mounts::is_running(id) {
                self.screen = Screen::Mounts;
                self.set_status(false, "该挂载正在运行，请先卸载后再修改配置", cx);
                return;
            }
        }
        let id = editing.clone().unwrap_or_else(mounts::new_id);
        let spec = mounts::MountSpec {
            id: id.clone(),
            storage_id: storage_id.clone(),
            path: self.wizard.sub.clone(),
            label: label.clone(),
            prefs,
            target: None,
            auto_mount: false,
        };
        let saved_label;
        if let Some(existing) = self.mounts.iter_mut().find(|m| m.id == id) {
            existing.storage_id = spec.storage_id.clone();
            existing.path = spec.path.clone();
            existing.label = spec.label.clone();
            existing.prefs = spec.prefs.clone();
            // 编辑保存后不自动挂载，需要用户重新点击「挂载」
            existing.auto_mount = false;
            saved_label = existing.label.clone();
        } else {
            self.mounts.push(spec);
            saved_label = label.clone();
        }
        if let Err(e) = mounts::save_mounts(&self.mounts) {
            self.set_status(false, e, cx);
            return;
        }
        self.wizard.edit_id = None;
        self.screen = Screen::Mounts;
        let msg = if editing.is_some() {
            format!("已保存挂载「{saved_label}」的修改，点击「挂载」开始挂载")
        } else {
            format!("已创建挂载「{saved_label}」，点击「挂载」开始挂载")
        };
        self.set_status(true, msg, cx);
    }

    fn mount_spec(&mut self, spec: mounts::MountSpec, cx: &mut Context<Self>) {
        if self.wizard.busy {
            return;
        }
        let Some(conn) = self.config.connection(&spec.storage_id).cloned() else {
            self.set_status(false, "所属云存储已不存在", cx);
            return;
        };
        let settings = self.config.settings.clone();
        let spec_id = spec.id.clone();
        let label = spec.label.clone();
        self.wizard.busy = true;
        self.status = Some((format!("正在挂载「{label}」…"), true));
        cx.notify();
        spawn_bg(
            cx,
            move || {
                if mounts::is_running(&spec.id) {
                    let _ = mounts::unmount(&spec.id, &spec.label);
                }
                let secret = secrets::load(&conn.id).unwrap_or_default();
                mounts::mount(&spec, &conn, &secret, &settings)
            },
            move |this, res, cx| {
                this.wizard.busy = false;
                match res {
                    Ok(target) => {
                        if let Some(m) = this.mounts.iter_mut().find(|m| m.id == spec_id) {
                            m.target = Some(target.clone());
                            // 手动挂载成功后，下次启动自动恢复，直到用户再次手动卸载
                            m.auto_mount = true;
                        }
                        let _ = mounts::save_mounts(&this.mounts);
                        this.screen = Screen::Mounts;
                        this.status = Some((format!("「{label}」已挂载到 {target}"), true));
                    }
                    Err(e) => {
                        this.status = Some((format!("挂载失败：{e}"), false));
                    }
                }
                cx.notify();
            },
        );
    }

    fn toggle_mount(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.wizard.busy {
            return;
        }
        self.confirm_remove = None;
        if mounts::is_running(id) {
            let label = self
                .mounts
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.label.clone())
                .unwrap_or_default();
            match mounts::unmount(id, &label) {
                Ok(()) => {
                    // 用户手动卸载：记录为不自动挂载，软件重启后不再自动恢复
                    if let Some(m) = self.mounts.iter_mut().find(|m| m.id == id) {
                        m.auto_mount = false;
                    }
                    let _ = mounts::save_mounts(&self.mounts);
                    self.status = Some((format!("已卸载「{label}」"), true));
                }
                Err(e) => {
                    self.status = Some((e, false));
                }
            }
            cx.notify();
        } else if let Some(spec) = self.mounts.iter().find(|m| m.id == id).cloned() {
            self.mount_spec(spec, cx);
        }
    }

    fn remove_mount(&mut self, id: &str, cx: &mut Context<Self>) {
        if mounts::is_running(id) {
            let label = self
                .mounts
                .iter()
                .find(|m| m.id == *id)
                .map(|m| m.label.clone())
                .unwrap_or_default();
            let _ = mounts::unmount(id, &label);
        }
        self.mounts.retain(|m| m.id != id);
        let _ = mounts::save_mounts(&self.mounts);
        self.screen = Screen::Mounts;
        self.status = Some(("已移除该挂载配置".into(), true));
        cx.notify();
    }

    // ───────────── 更新与设置 ─────────────

    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update = UpdateState::Checking;
        cx.notify();
        spawn_bg(cx, update::check, |this, res, cx| {
            this.update_busy = false;
            this.update = match res {
                Ok(Some(info)) => UpdateState::Available(info),
                Ok(None) => UpdateState::UpToDate,
                Err(e) => UpdateState::Error(e),
            };
            cx.notify();
        });
    }

    fn download_update(&mut self, info: ReleaseInfo, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update = UpdateState::Downloading;
        cx.notify();
        spawn_bg(
            cx,
            move || update::download_and_stage(&info),
            |this, res, cx| {
                this.update_busy = false;
                this.update = match res {
                    Ok(msg) => {
                        logbus::push("system", "INFO", msg.clone());
                        UpdateState::Ready(msg)
                    }
                    Err(e) => UpdateState::Error(e),
                };
                cx.notify();
            },
        );
    }

    /// 同步传输状态；当最后一笔上传完成或失败时给出一次状态提示。
    fn focus_transfer_window(handle: gpui::WindowHandle<TransferView>, cx: &mut App) {
        let _ = handle.update(cx, |_, window, cx| {
            if let Some(native) = crate::tray::NativeWindow::from_window(window) {
                native.focus_foreground();
            }
            // 窗口内容不依赖焦点重绘，但会触发一次刷新以保证任务栏状态及时更新
            window.refresh();
            cx.notify();
        });
    }

    /// 打开或唤醒独立的文件上传进度窗口。
    fn open_transfer_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.transfer_window {
            if handle.update(cx, |_, _, _| ()).is_ok() {
                // 仅在触发上传时唤醒到最前端并获取一次焦点（非置顶）
                Self::focus_transfer_window(handle, cx);
                cx.spawn(async move |_this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(180))
                        .await;
                    let _ = handle.update(cx, |_, window, _| {
                        if let Some(native) = crate::tray::NativeWindow::from_window(window) {
                            native.focus_foreground();
                        }
                    });
                })
                .detach();
                return;
            }
            self.transfer_window = None;
        }
        let bounds = Bounds::centered(None, size(px(500.), px(400.)), cx);
        if let Ok(handle) = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("CloudFile · 文件上传".into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(440.), px(320.))),
                ..Default::default()
            },
            |window, cx| {
                // 进度窗口不允许手动关闭（标题栏关闭按钮 / Alt+F4 均拦截），
                // 只能由用户取消全部任务或任务自动清理完毕后由程序关闭。
                window.on_window_should_close(cx, |_window, _cx| false);
                cx.new(|cx| TransferView::new(window, cx))
            },
        ) {
            self.transfer_window = Some(handle);
            cx.spawn(async move |_this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = handle.update(cx, |_, window, _| {
                    if let Some(native) = crate::tray::NativeWindow::from_window(window) {
                        native.focus_foreground();
                        native.disable_close_button();
                    }
                });
            })
            .detach();
        }
    }

    fn refresh_transfers(&mut self, cx: &mut Context<Self>) -> bool {
        let snap = crate::transfers::snapshot();
        if snap.version == self.transfer_snapshot.version {
            return false;
        }
        let was_active = self.transfer_snapshot.active > 0;
        self.transfer_snapshot = snap;
        if !was_active && self.transfer_snapshot.active > 0 {
            // 有新的上传任务开始：弹出独立进度窗口并自动获取焦点
            self.open_transfer_window(cx);
        }
        if was_active && self.transfer_snapshot.active == 0 {
            if let Some(item) = self.transfer_snapshot.items.first() {
                match item.status {
                    crate::transfers::TransferStatus::Completed => {
                        self.status = Some((format!("上传完成：{}", item.file), true));
                    }
                    crate::transfers::TransferStatus::Failed => {
                        let reason = item.error.clone().unwrap_or_else(|| "未知错误".to_string());
                        self.status = Some((format!("上传失败：{}（{reason}）", item.file), false));
                    }
                    crate::transfers::TransferStatus::Cancelled => {
                        self.status = Some((format!("已取消上传：{}", item.file), true));
                    }
                    _ => {}
                }
            }
        }
        true
    }

    // ───────────── 渲染：侧栏 ─────────────

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let running = self
            .mounts
            .iter()
            .filter(|m| mounts::is_running(&m.id))
            .count();
        let nav_items = [
            (
                Screen::Mounts,
                "hard-drive",
                "挂载",
                Some(format!("{running}")),
            ),
            (
                Screen::Storages,
                "database",
                "云存储",
                Some(format!("{}", self.config.connections.len())),
            ),
            (Screen::Settings, "settings", "设置", None),
        ];
        let current = match self.screen {
            Screen::Mounts | Screen::MountWizard => Screen::Mounts,
            Screen::Storages | Screen::StorageForm => Screen::Storages,
            Screen::Settings => Screen::Settings,
        };
        let mut nav = div().flex().flex_col().gap(px(6.));
        for (screen, icon, label, count) in nav_items {
            let active = current == screen;
            let hover_bg = if active { C_PRIMARY_WASH } else { C_PLASTIC };
            let mut row = div()
                .id(SharedString::from(format!("nav-{}", label)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(9.))
                .h(px(38.))
                .px(px(10.))
                .rounded(px(9.))
                .bg(rgb(if active { C_PRIMARY_WASH } else { C_SIDEBAR }))
                .border_1()
                .border_color(rgb(if active { C_PRIMARY_WASH } else { C_SIDEBAR }))
                .text_color(rgb(if active { C_PRIMARY } else { C_MUTED }))
                .text_size(px(13.))
                .font_weight(FontWeight(if active { 600. } else { 500. }))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(hover_bg)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.screen = screen;
                    this.status = None;
                    cx.notify();
                }))
                .child(icon_svg(
                    icon,
                    17.,
                    if active { C_PRIMARY } else { C_MUTED },
                ))
                .child(div().flex_1().child(label.to_string()));
            if let Some(c) = count {
                row = row.child(
                    div()
                        .text_size(px(11.))
                        .font_family(mono_font())
                        .text_color(rgb(if active { C_PRIMARY } else { C_MUTED }))
                        .child(c),
                );
            }
            nav = nav.child(row);
        }

        let rclone_text = self
            .engine
            .version
            .clone()
            .unwrap_or_else(|| "未找到".to_string());
        let driver_line = if cfg!(windows) {
            if self.engine.winfsp {
                ("WinFsp 已就绪", C_ACCENT)
            } else {
                ("WinFsp 未安装", C_DANGER)
            }
        } else if cfg!(target_os = "macos") {
            if self.engine.fuse_t {
                ("FUSE-T 已就绪", C_ACCENT)
            } else {
                ("FUSE-T 首次挂载自动安装", C_MUTED)
            }
        } else {
            ("平台驱动", C_MUTED)
        };

        div()
            .flex()
            .flex_col()
            .w(px(204.))
            .flex_none()
            .bg(rgb(C_SIDEBAR))
            .border_r_1()
            .border_color(rgb(C_BORDER))
            .px(px(12.))
            .py(px(14.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.))
                    .px(px(4.))
                    .mb(px(16.))
                    .child(gpui::img("icons/icon.png").size(px(36.)).rounded(px(9.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight(600.))
                                    .child("CloudFile"),
                            )
                            .child(legend("云存储挂载", C_MUTED)),
                    ),
            )
            .child(nav)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mt_auto()
                    .p(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(C_BORDER))
                    .bg(rgb(C_SURFACE))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(div().size(px(7.)).rounded(px(4.)).bg(rgb(
                                if self.engine.version.is_some() {
                                    C_ACCENT
                                } else {
                                    C_DANGER
                                },
                            )))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight(600.))
                                    .child(if self.engine.version.is_some() {
                                        "引擎就绪"
                                    } else {
                                        "引擎缺失"
                                    }),
                            ),
                    )
                    .child(mono(format!("rclone {rclone_text}"), C_MUTED))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(driver_line.1))
                            .child(driver_line.0),
                    )
                    .child(div().h(px(1.)).bg(rgb(C_BORDER)).my(px(2.)))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child("凭据保存在系统钥匙串"),
                    ),
            )
    }

    // ───────────── 渲染：通用部件 ─────────────

    /// 自绘标题栏：Windows 为标题 + 最小化/最大化/关闭，macOS 为左上角红绿灯，均支持拖动。
    #[allow(unused_variables)]
    fn render_titlebar(&self, cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .w_full()
            .h(px(40.))
            .bg(rgb(C_TITLEBAR))
            .border_b_1()
            .border_color(rgb(C_BORDER));

        #[cfg(target_os = "windows")]
        {
            let drag = div()
                .id("titlebar-drag")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .pl(px(14.))
                .window_control_area(WindowControlArea::Drag)
                .child(gpui::img("icons/icon.png").size(px(20.)).rounded(px(5.)))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(C_FG))
                        .child("CloudFile"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(C_MUTED))
                        .child("· 云存储挂载"),
                );
            return bar
                .child(drag)
                .child(titlebar_button(
                    "tb-min",
                    "minus",
                    C_PLASTIC,
                    WindowControlArea::Min,
                ))
                .child(titlebar_button(
                    "tb-max",
                    "square",
                    C_PLASTIC,
                    WindowControlArea::Max,
                ))
                .child(titlebar_button(
                    "tb-close",
                    "x",
                    0xfde3e1,
                    WindowControlArea::Close,
                ));
        }

        #[cfg(target_os = "macos")]
        {
            let lights =
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(14.))
                    .pr(px(8.))
                    .child(traffic_light("tb-close", 0xff5f57, "x", 0x7a0d0d).on_click(
                        cx.listener(|_: &mut AppView, _: &ClickEvent, window, _| {
                            if !crate::tray::hide_window_if_tray_active(window) {
                                window.remove_window();
                            }
                        }),
                    ))
                    .child(
                        traffic_light("tb-min", 0xfebc2e, "minus", 0x7a4a00).on_click(cx.listener(
                            |_: &mut AppView, _: &ClickEvent, window, _| window.minimize_window(),
                        )),
                    )
                    .child(
                        traffic_light("tb-max", 0x28c840, "plus", 0x0b5f1f).on_click(cx.listener(
                            |_: &mut AppView, _: &ClickEvent, window, _| window.zoom_window(),
                        )),
                    );
            let drag = div()
                .id("titlebar-drag")
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .on_mouse_down(MouseButton::Left, |event, window, _cx| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(C_FG))
                        .child("CloudFile"),
                );
            return bar.child(lights).child(drag).child(div().w(px(76.)));
        }

        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let drag = div()
                .id("titlebar-drag")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .flex_1()
                .min_w(px(0.))
                .h_full()
                .pl(px(14.))
                .on_mouse_down(MouseButton::Left, |event, window, _cx| {
                    if event.click_count == 2 {
                        window.zoom_window();
                    } else {
                        window.start_window_move();
                    }
                })
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(C_FG))
                        .child("CloudFile"),
                );
            let close =
                div()
                    .id("tb-close")
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(46.))
                    .h_full()
                    .text_color(rgb(C_MUTED))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0xfde3e1)))
                    .child(icon_svg("x", 14., C_FG))
                    .on_click(cx.listener(|_: &mut AppView, _: &ClickEvent, window, _| {
                        window.remove_window()
                    }));
            return bar.child(drag).child(close);
        }
    }

    /// 所有页面统一的固定高度结构：固定高度页头 + 剩余高度内滚动的内容区，右侧带可拖动滚动条。
    fn page_shell(
        &self,
        header: Div,
        scroll_id: &'static str,
        handle: ScrollHandle,
        body: impl IntoElement + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scrollable = div()
            .id(scroll_id)
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&handle)
            .child(body);
        div()
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .flex_none()
                    .w_full()
                    .h(px(56.))
                    .child(header),
            )
            .child(self.with_scrollbar(scroll_id, handle, scrollable, cx))
            .into_any_element()
    }

    /// 给一个已设置 overflow_y_scroll + track_scroll 的容器加上可见、可拖动的滚动条。
    fn with_scrollbar(
        &self,
        id: &'static str,
        handle: ScrollHandle,
        scrollable: impl IntoElement + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (vh, max, thumb_h, thumb_top) = scroll_metrics(&handle);
        let dragging = self.scroll_drag.as_ref().map(|d| d.id) == Some(id);
        let move_handle = handle.clone();
        let mut wrapper = div()
            .id(SharedString::from(format!("{id}-wrap")))
            .relative()
            .flex()
            .flex_row()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                this.drag_scroll(id, &move_handle, ev.position.y, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseUpEvent, _, cx| this.end_scroll_drag(id, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseUpEvent, _, cx| this.end_scroll_drag(id, cx)),
            )
            .child(scrollable);
        if max > 0.5 && vh > 1. {
            let down_handle = handle.clone();
            let overlay = div()
                .id(SharedString::from(format!("{id}-bar")))
                .absolute()
                .right(px(0.))
                .top(px(0.))
                .bottom(px(0.))
                .w(px(16.))
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                        this.begin_scroll_drag(id, &down_handle, ev.position.y, cx);
                    }),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .top(px(3.))
                        .bottom(px(3.))
                        .w(px(8.))
                        .rounded(px(4.))
                        .bg(rgb(C_PLASTIC_DEEP)),
                )
                .child(
                    div()
                        .absolute()
                        .right(px(4.))
                        .top(px(thumb_top + 3.))
                        .w(px(8.))
                        .h(px(thumb_h))
                        .rounded(px(4.))
                        .bg(rgb(if dragging { C_PRIMARY } else { C_ALUMINUM_DEEP })),
                );
            wrapper = wrapper.child(overlay);
        }
        wrapper
    }

    fn begin_scroll_drag(
        &mut self,
        id: &'static str,
        handle: &ScrollHandle,
        pointer_y: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        let bounds = handle.bounds();
        let vh = bounds.size.height / px(1.);
        let max = (handle.max_offset().height / px(1.)).max(0.);
        if vh <= 1. || max <= 0.5 {
            return;
        }
        let thumb_h = (vh * vh / (vh + max)).clamp(28., vh);
        let rel = (pointer_y - bounds.top()) / px(1.);
        let current_top =
            (-(handle.offset().y / px(1.))).clamp(0., max) / max * (vh - thumb_h).max(0.);
        let grab = if rel >= current_top && rel <= current_top + thumb_h {
            rel - current_top
        } else {
            thumb_h / 2.
        };
        self.scroll_drag = Some(ScrollDrag { id, grab });
        self.apply_scroll_drag(handle, rel, cx);
    }

    fn drag_scroll(
        &mut self,
        id: &'static str,
        handle: &ScrollHandle,
        pointer_y: gpui::Pixels,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.scroll_drag.as_ref() else {
            return;
        };
        if drag.id != id {
            return;
        }
        let rel = (pointer_y - handle.bounds().top()) / px(1.);
        self.apply_scroll_drag(handle, rel, cx);
    }

    fn apply_scroll_drag(&mut self, handle: &ScrollHandle, rel: f32, cx: &mut Context<Self>) {
        let Some(drag) = self.scroll_drag.as_ref() else {
            return;
        };
        let grab = drag.grab;
        let vh = handle.bounds().size.height / px(1.);
        let max = (handle.max_offset().height / px(1.)).max(0.);
        if vh <= 1. || max <= 0.5 {
            return;
        }
        let thumb_h = (vh * vh / (vh + max)).clamp(28., vh);
        let travel = (vh - thumb_h).max(0.);
        let thumb_top = (rel - grab).clamp(0., travel);
        let ratio = if travel > 0. { thumb_top / travel } else { 0. };
        handle.set_offset(point(px(0.), px(-ratio * max)));
        cx.notify();
    }

    fn end_scroll_drag(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if self.scroll_drag.as_ref().map(|d| d.id) == Some(id) {
            self.scroll_drag = None;
            cx.notify();
        }
    }

    /// 鼠标滚轮滚动不会触发重绘，这里轮询各滚动区偏移，保证自绘滚动条同步更新。
    fn sync_scrollbars(&mut self, cx: &mut Context<Self>) {
        let handles = [
            ("mounts-scroll", self.mounts_scroll.clone()),
            ("storages-scroll", self.storages_scroll.clone()),
            ("settings-scroll", self.settings_scroll.clone()),
            ("form-scroll", self.form_scroll.clone()),
            ("wizard-scroll", self.wizard_scroll.clone()),
            ("wiz-dir-list", self.dir_scroll.clone()),
        ];
        let mut changed = false;
        for (id, handle) in handles {
            let off = (-(handle.offset().y / px(1.))).round();
            let max = (handle.max_offset().height / px(1.)).round();
            let snap = (off, max);
            if self.scroll_snapshot.get(id).copied() != Some(snap) {
                self.scroll_snapshot.insert(id, snap);
                changed = true;
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn visible_dirs(&self) -> Vec<String> {
        let mut dirs: Vec<String> = self
            .wizard
            .dirs
            .iter()
            .filter(|d| self.show_hidden_dirs || !d.starts_with('.'))
            .cloned()
            .collect();
        dirs.sort_by(|a, b| {
            a.to_lowercase()
                .cmp(&b.to_lowercase())
                .then_with(|| a.cmp(b))
        });
        dirs.dedup();
        dirs
    }

    fn clear_dir_jump(&mut self, cx: &mut Context<Self>) {
        self.dir_jump_query.clear();
        self.dir_jump_match = None;
        let current = self.dir_jump.read(cx).value();
        if !current.is_empty() {
            self.dir_jump.update(cx, |i, cx| i.set_value("", cx));
        }
    }

    fn on_dir_jump_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.dir_jump.read(cx).value().trim().to_string();
        if query == self.dir_jump_query {
            return;
        }
        self.dir_jump_query = query;
        self.apply_dir_jump(cx);
    }

    fn apply_dir_jump(&mut self, cx: &mut Context<Self>) {
        let query = self.dir_jump_query.trim().to_lowercase();
        if query.is_empty() {
            self.dir_jump_match = None;
            if self.wizard.selected_dir.is_some() {
                self.wizard.selected_dir = None;
            }
            cx.notify();
            return;
        }
        let dirs = self.visible_dirs();
        let idx = dirs
            .iter()
            .position(|d| d.to_lowercase().starts_with(&query));
        self.dir_jump_match = idx;
        self.wizard.selected_dir = idx.and_then(|i| dirs.get(i).cloned());
        if let Some(i) = idx {
            self.dir_scroll.scroll_to_top_of_item(i);
        }
        cx.notify();
    }

    fn render_header(&self, title: &str, subtitle: &str, action: Option<AnyElement>) -> Div {
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight(600.))
                            .text_color(rgb(C_FG))
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child(subtitle.to_string()),
                    ),
            );
        if let Some(a) = action {
            row = row.child(a);
        }
        row
    }

    fn render_status_banner(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (text, ok) = self.status.clone()?;
        let (fg, border) = if ok {
            (C_ACCENT, C_ACCENT_BORDER)
        } else {
            (C_DANGER, C_DANGER_BORDER)
        };
        Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(WHITE))
                .child(div().size(px(7.)).rounded(px(4.)).bg(rgb(fg)))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .text_color(rgb(C_FG))
                        .child(text),
                )
                .child(
                    div()
                        .id("status-dismiss")
                        .px(px(4.))
                        .text_size(px(12.))
                        .text_color(rgb(C_MUTED))
                        .cursor_pointer()
                        .child(icon_svg("x", 14., C_MUTED))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.status = None;
                            cx.notify();
                        })),
                ),
        )
    }

    // ───────────── 渲染：挂载页 ─────────────

    fn render_mounts(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let specs = self.mounts.clone();
        let running_count = specs.iter().filter(|m| mounts::is_running(&m.id)).count();
        let empty = specs.is_empty();

        let action = key_icon("mounts-new", "plus", "新建挂载", KeyTone::Run, false)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_new_mount(None, cx)))
            .into_any_element();

        let mut body = div().flex().flex_col().gap(px(10.)).mt(px(14.));
        if empty {
            body = body.child(
                panel()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .child(icon_tile("hard-drive", true))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight(600.))
                            .child("还没有挂载"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child("先创建一个云存储连接，再选择它下面的目录挂载到本地。"),
                    )
                    .child(div().flex().flex_row().gap(px(8.)).mt(px(4.)).child(
                        key("empty-go-storages", "去创建云存储", KeyTone::Run, false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.screen = Screen::Storages;
                                this.status = None;
                                cx.notify();
                            }),
                        ),
                    )),
            );
        } else {
            for spec in &specs {
                let running = mounts::is_running(&spec.id);
                let target = mounts::target_of(&spec.id)
                    .or_else(|| spec.target.clone())
                    .unwrap_or_else(|| "未分配".to_string());
                let conn = self.config.connection(&spec.storage_id);
                let storage_name = conn
                    .map(|c| c.name.clone())
                    .unwrap_or_else(|| "云存储已删除".into());
                let protocol = conn.map(|c| c.protocol).unwrap_or(Protocol::S3);
                let path_label = if spec.path.is_empty() {
                    "根目录".to_string()
                } else {
                    format!("/{}", spec.path)
                };
                let kind = if cfg!(windows) {
                    spec.prefs.drive_type.label()
                } else {
                    "目录"
                };
                let target_text = if running {
                    format!("{target} · {kind}")
                } else {
                    "未挂载".to_string()
                };

                let toggle_id = spec.id.clone();
                let edit_id = spec.id.clone();
                let open_id = spec.id.clone();
                let remove_id = spec.id.clone();
                let confirming_remove = self.confirm_remove.as_deref() == Some(spec.id.as_str());

                let mut actions = div().flex().flex_row().items_center().gap(px(6.));
                if running {
                    actions = actions
                        .child(
                            key(
                                SharedString::from(format!("open-{}", spec.id)),
                                "打开",
                                KeyTone::Plastic,
                                true,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    let t = mounts::target_of(&open_id).or_else(|| {
                                        this.mounts
                                            .iter()
                                            .find(|m| m.id == open_id)
                                            .and_then(|m| m.target.clone())
                                    });
                                    match t {
                                        Some(t) if mounts::is_running(&open_id) => {
                                            if let Err(e) = mounts::open_target(&t) {
                                                this.set_status(false, e, cx);
                                            }
                                        }
                                        _ => this.set_status(false, "该挂载当前未运行", cx),
                                    }
                                },
                            )),
                        )
                        .child(
                            key(
                                SharedString::from(format!("toggle-{}", spec.id)),
                                "卸载",
                                KeyTone::DangerGhost,
                                true,
                            )
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| {
                                    this.toggle_mount(&toggle_id, cx);
                                },
                            )),
                        );
                } else {
                    actions = actions.child(
                        key(
                            SharedString::from(format!("toggle-{}", spec.id)),
                            "挂载",
                            KeyTone::Outline,
                            true,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                this.toggle_mount(&toggle_id, cx);
                            },
                        )),
                    );
                }
                let edit_button = if running {
                    key_disabled(
                        SharedString::from(format!("edit-{}", spec.id)),
                        "编辑",
                        true,
                    )
                } else {
                    key(
                        SharedString::from(format!("edit-{}", spec.id)),
                        "编辑",
                        KeyTone::Plastic,
                        true,
                    )
                }
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open_edit_mount(&edit_id, cx);
                }));
                actions = actions.child(edit_button).child(
                    key(
                        SharedString::from(format!("remove-{}", spec.id)),
                        if confirming_remove {
                            "确认移除"
                        } else {
                            "移除"
                        },
                        if confirming_remove {
                            KeyTone::Stop
                        } else {
                            KeyTone::Ghost
                        },
                        true,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            if this.confirm_remove.as_deref() == Some(remove_id.as_str()) {
                                this.confirm_remove = None;
                                this.remove_mount(&remove_id, cx);
                            } else {
                                this.confirm_remove = Some(remove_id.clone());
                                this.confirm_delete = None;
                                cx.notify();
                            }
                        },
                    )),
                );
                if confirming_remove {
                    actions = actions.child(
                        key(
                            SharedString::from(format!("remove-cancel-{}", spec.id)),
                            "取消",
                            KeyTone::Plastic,
                            true,
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, _, cx| {
                                this.confirm_remove = None;
                                cx.notify();
                            },
                        )),
                    );
                }

                let card = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .p(px(14.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(rgb(C_BORDER))
                    .bg(rgb(C_RAISED))
                    .child(icon_tile(protocol_icon(protocol), running))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_size(px(15.))
                                            .font_weight(FontWeight(600.))
                                            .child(spec.label.clone()),
                                    )
                                    .child(badge(protocol.badge(), C_FG, false))
                                    .child(badge(
                                        if running { "已挂载" } else { "未挂载" },
                                        if running { C_ACCENT } else { C_MUTED },
                                        true,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child(format!("{storage_name} · {path_label}"))
                                    .child(icon_svg("arrow-right", 13., C_MUTED))
                                    .child(mono(
                                        target_text,
                                        if running { C_PRIMARY } else { C_MUTED },
                                    )),
                            ),
                    )
                    .child(actions);
                body = body.child(card);
            }
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .pt(px(2.))
                    .child("新建挂载和手动卸载后不会自动挂载；手动挂载成功后下次启动会自动恢复；运行中的挂载需先卸载才能编辑。"),
            );
        }

        // 最近事件（只展示最近 5 条，避免干扰主流程）
        if !self.logs.is_empty() {
            let lines: Vec<AnyElement> = self
                .logs
                .iter()
                .rev()
                .take(5)
                .map(|e| {
                    let color = match e.level.as_str() {
                        "ERROR" => C_DANGER,
                        "WARN" => C_WARN,
                        _ => C_FG,
                    };
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.))
                        .child(mono(e.time.clone(), C_MUTED))
                        .child(
                            div()
                                .w(px(148.))
                                .flex_none()
                                .truncate()
                                .text_size(px(11.))
                                .font_family(mono_font())
                                .text_color(rgb(C_PRIMARY))
                                .child(e.source.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .text_color(rgb(color))
                                .child(e.text.clone()),
                        )
                        .into_any_element()
                })
                .collect();
            body = body.child(
                panel()
                    .mt(px(4.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .mb(px(8.))
                            .child(legend("最近事件", C_MUTED))
                            .child(badge(format!("{} 条", self.logs.len()), C_MUTED, false)),
                    )
                    .child(div().flex().flex_col().gap(px(6.)).children(lines)),
            );
        }

        let header = self.render_header(
            "挂载",
            &format!("共 {} 个挂载 · {} 个运行中", specs.len(), running_count),
            Some(action),
        );
        self.page_shell(
            header,
            "mounts-scroll",
            self.mounts_scroll.clone(),
            body,
            cx,
        )
    }

    // ───────────── 渲染：云存储页 ─────────────

    fn render_storages(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let connections = self.config.connections.clone();
        let action = key_icon("storages-new", "plus", "新建云存储", KeyTone::Run, false)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.open_new_storage(cx)))
            .into_any_element();

        let mut content = div().flex().flex_col().gap(px(12.)).mt(px(14.));
        if connections.is_empty() {
            content = content.child(
                panel()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .py(px(40.))
                    .child(icon_tile("cloud", true))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight(600.))
                            .child("还没有云存储"),
                    )
                    .child(div().text_size(px(12.)).text_color(rgb(C_MUTED)).child(
                        "添加 S3 兼容存储（固定桶）、SFTP 或 WebDAV 连接，密钥只存系统钥匙串。",
                    ))
                    .child(
                        key_icon(
                            "empty-new-storage",
                            "plus",
                            "新建云存储",
                            KeyTone::Outline,
                            false,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.open_new_storage(cx)),
                        ),
                    ),
            );
        } else {
            let mut cards: Vec<AnyElement> = Vec::new();
            for conn in &connections {
                let id_test = conn.id.clone();
                let id_edit = conn.id.clone();
                let id_mount = conn.id.clone();
                let id_del = conn.id.clone();
                let confirming_delete = self.confirm_delete.as_deref() == Some(conn.id.as_str());

                let mut status_badge = badge("未测试", C_MUTED, false);
                let mut test_line: Option<Div> = None;
                if let Some(t) = self.storage_tests.get(&conn.id) {
                    match t {
                        StorageTest::Testing => {
                            status_badge = badge("测试中", C_PRIMARY, true);
                            test_line = Some(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_PRIMARY))
                                    .child("正在测试连接…"),
                            );
                        }
                        StorageTest::Ok(ms) => {
                            status_badge = badge("可用", C_ACCENT, true);
                            test_line = Some(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_ACCENT))
                                    .child(format!("连接成功 · {ms} ms")),
                            );
                        }
                        StorageTest::Failed(e) => {
                            status_badge = badge("连接失败", C_DANGER, true);
                            test_line = Some(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_DANGER))
                                    .child(e.clone()),
                            );
                        }
                    }
                }

                let mut body = div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight(600.))
                                    .child(conn.name.clone()),
                            )
                            .child(badge(conn.protocol.badge(), C_PRIMARY, false)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child(conn.summary()),
                    );
                if let Some(line) = test_line {
                    body = body.child(line);
                }

                let card = panel()
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_start()
                            .gap(px(10.))
                            .child(icon_tile(protocol_icon(conn.protocol), false))
                            .child(body)
                            .child(status_badge),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .mt(px(12.))
                            .pt(px(10.))
                            .border_t_1()
                            .border_color(rgb(C_BORDER))
                            .child(
                                key(
                                    SharedString::from(format!("st-test-{}", conn.id)),
                                    "测试连接",
                                    KeyTone::Plastic,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.test_storage(&id_test, cx)
                                    },
                                )),
                            )
                            .child(
                                key(
                                    SharedString::from(format!("st-mount-{}", conn.id)),
                                    "创建挂载",
                                    KeyTone::Outline,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.open_mount_from_storage(id_mount.clone(), cx)
                                    },
                                )),
                            )
                            .child(
                                key(
                                    SharedString::from(format!("st-edit-{}", conn.id)),
                                    "编辑",
                                    KeyTone::Plastic,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        this.open_edit_storage(&id_edit, cx)
                                    },
                                )),
                            )
                            .child(div().flex_1())
                            .child(
                                key(
                                    SharedString::from(format!("st-del-{}", conn.id)),
                                    if confirming_delete {
                                        "确认删除"
                                    } else {
                                        "删除"
                                    },
                                    if confirming_delete {
                                        KeyTone::Stop
                                    } else {
                                        KeyTone::Ghost
                                    },
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _: &ClickEvent, _, cx| {
                                        if this.confirm_delete.as_deref() == Some(id_del.as_str()) {
                                            this.confirm_delete = None;
                                            this.delete_storage(&id_del, cx)
                                        } else {
                                            this.confirm_delete = Some(id_del.clone());
                                            this.confirm_remove = None;
                                            cx.notify();
                                        }
                                    },
                                )),
                            ),
                    );
                cards.push(card.into_any_element());
            }
            // 两列卡片布局
            let mut rows: Vec<AnyElement> = Vec::new();
            let mut iter = cards.into_iter();
            while let Some(first) = iter.next() {
                let mut row = div().flex().flex_row().gap(px(12.)).items_start();
                row = row.child(div().flex_1().min_w(px(0.)).child(first));
                if let Some(second) = iter.next() {
                    row = row.child(div().flex_1().min_w(px(0.)).child(second));
                } else {
                    row = row.child(div().flex_1());
                }
                rows.push(row.into_any_element());
            }
            content = content.child(div().flex().flex_col().gap(px(12.)).children(rows));
            content =
                content.child(div().text_size(px(12.)).text_color(rgb(C_MUTED)).child(
                    "云存储只保存连接方式，不绑定挂载点；在“挂载”里随时选择它下面的任意目录。",
                ));
        }

        let header = self.render_header(
            "云存储",
            "管理 S3 / SFTP / WebDAV 连接，密钥保存在系统钥匙串",
            Some(action),
        );
        self.page_shell(
            header,
            "storages-scroll",
            self.storages_scroll.clone(),
            content,
            cx,
        )
    }

    // ───────────── 渲染：云存储表单页 ─────────────

    fn render_storage_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let creating = self.form.id.is_none();
        let protocol = self.form.protocol;
        let name = self.form.name.read(cx).value().trim().to_string();
        let title = if creating {
            "新建云存储".to_string()
        } else if name.is_empty() {
            "编辑云存储".to_string()
        } else {
            format!("编辑云存储 · {name}")
        };

        let back = key_icon(
            "form-back",
            "arrow-left",
            "返回云存储",
            KeyTone::Plastic,
            true,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            this.screen = Screen::Storages;
            this.status = None;
            cx.notify();
        }));

        let mut proto_row = div().flex().flex_row().gap(px(8.));
        for p in Protocol::ALL {
            let selected = p == protocol;
            let label = match p {
                Protocol::S3 => "S3 兼容",
                Protocol::Sftp => "SFTP",
                Protocol::WebDav => "WebDAV",
            };
            proto_row = proto_row.child(
                seg_icon(
                    SharedString::from(format!("form-proto-{}", p.badge())),
                    protocol_icon(p),
                    label,
                    selected,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.form.protocol = p;
                    this.form_status = None;
                    cx.notify();
                })),
            );
        }

        let mut fields = div().flex().flex_col().gap(px(12.)).mt(px(14.));
        match protocol {
            Protocol::S3 => {
                fields = fields
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("连接名称", &self.form.name))
                            .child(labeled("固定桶 Bucket", &self.form.s3_bucket)),
                    )
                    .child(labeled("端点 Endpoint", &self.form.s3_endpoint))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("区域 Region", &self.form.s3_region))
                            .child(labeled("路径前缀（可选）", &self.form.s3_prefix)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("Access Key", &self.form.s3_access_key))
                            .child(labeled("Secret Key", &self.form.s3_secret_key)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(legend("路径风格寻址", C_MUTED))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.))
                                    .w(px(180.))
                                    .child(
                                        seg("s3-path-on", "开启", self.form.s3_path_style)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.form.s3_path_style = true;
                                                    cx.notify();
                                                },
                                            )),
                                    )
                                    .child(
                                        seg("s3-path-off", "关闭", !self.form.s3_path_style)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    this.form.s3_path_style = false;
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child("MinIO / Ceph 通常需要开启"),
                            ),
                    );
            }
            Protocol::Sftp => {
                let is_key = self.form.sftp_auth == SftpAuth::KeyFile;
                fields = fields
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("连接名称", &self.form.name))
                            .child(labeled("主机 Host", &self.form.sftp_host)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("端口", &self.form.sftp_port))
                            .child(labeled("用户名", &self.form.sftp_user)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(legend("认证方式", C_MUTED))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .gap(px(6.))
                                    .w(px(220.))
                                    .child(seg("sftp-auth-pw", "密码", !is_key).on_click(
                                        cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.form.sftp_auth = SftpAuth::Password;
                                            cx.notify();
                                        }),
                                    ))
                                    .child(seg("sftp-auth-key", "私钥文件", is_key).on_click(
                                        cx.listener(|this, _: &ClickEvent, _, cx| {
                                            this.form.sftp_auth = SftpAuth::KeyFile;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    );
                if is_key {
                    fields = fields
                        .child(labeled("私钥文件路径", &self.form.sftp_key_file))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(12.))
                                .child(labeled("私钥口令（可选）", &self.form.sftp_passphrase))
                                .child(labeled("远程路径（可选）", &self.form.sftp_remote_path)),
                        );
                } else {
                    fields = fields.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("密码", &self.form.sftp_password))
                            .child(labeled("远程路径（可选）", &self.form.sftp_remote_path)),
                    );
                }
            }
            Protocol::WebDav => {
                fields = fields
                    .child(labeled("连接名称", &self.form.name))
                    .child(labeled("服务地址 URL", &self.form.dav_url))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("用户名", &self.form.dav_user))
                            .child(labeled("密码", &self.form.dav_password)),
                    )
                    .child(labeled("远程路径（可选）", &self.form.dav_remote_path));
            }
        }

        let hint = match protocol {
            Protocol::S3 => "固定桶表示该连接只访问一个桶；挂载时可在桶内浏览并选择目录。",
            Protocol::Sftp => "密码、私钥口令只保存到系统钥匙串，配置文件中不出现。",
            Protocol::WebDav => "使用 HTTPS 地址与账号密码，密钥同样只保存到系统钥匙串。",
        };
        fields = fields.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(C_BORDER))
                .bg(rgb(C_PLASTIC))
                .child(badge("系统钥匙串", C_ACCENT, true))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(C_MUTED))
                        .child(hint),
                ),
        );

        let mut footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .mt(px(16.))
            .pt(px(12.))
            .border_t_1()
            .border_color(rgb(C_BORDER));
        if let Some(id) = self.form.id.clone() {
            let confirming_delete = self.confirm_delete.as_deref() == Some(id.as_str());
            footer = footer.child(
                key(
                    "form-delete",
                    if confirming_delete {
                        "确认删除云存储"
                    } else {
                        "删除云存储"
                    },
                    KeyTone::Stop,
                    true,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if this.confirm_delete.as_deref() == Some(id.as_str()) {
                        this.confirm_delete = None;
                        this.delete_storage(&id, cx)
                    } else {
                        this.confirm_delete = Some(id.clone());
                        cx.notify();
                    }
                })),
            );
        }
        footer = footer
            .child(div().flex_1())
            .child(
                key("form-cancel", "取消", KeyTone::Plastic, false).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.screen = Screen::Storages;
                        this.status = None;
                        cx.notify();
                    },
                )),
            )
            .child(
                key(
                    "form-test",
                    if self.form_testing {
                        "测试中…"
                    } else {
                        "测试连接"
                    },
                    KeyTone::Plastic,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.test_form_storage(cx))),
            )
            .child(
                key(
                    "form-save",
                    if creating {
                        "保存云存储"
                    } else {
                        "保存修改"
                    },
                    KeyTone::Run,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_storage(cx))),
            );

        let mut card = panel()
            .p(px(20.))
            .child(legend("协议类型", C_MUTED))
            .child(div().mt(px(6.)).child(proto_row));
        card = card.child(fields);
        if let Some((msg, ok)) = self.form_status.clone() {
            let (fg, bg, border) = if ok {
                (C_ACCENT, C_ACCENT_WASH, C_ACCENT_BORDER)
            } else {
                (C_DANGER, C_DANGER_WASH, C_DANGER_BORDER)
            };
            card = card.child(
                div()
                    .mt(px(12.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(bg))
                    .text_size(px(12.))
                    .text_color(rgb(fg))
                    .child(msg),
            );
        }
        card = card.child(footer);

        let header = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .w_full()
            .child(back)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight(600.))
                            .text_color(rgb(C_FG))
                            .child(title),
                    )
                    .child(legend("云存储连接", C_MUTED)),
            );
        self.page_shell(
            header,
            "form-scroll",
            self.form_scroll.clone(),
            div().flex().flex_col().w(px(760.)).pt(px(14.)).child(card),
            cx,
        )
    }

    // ───────────── 渲染：挂载向导 ─────────────

    fn render_wizard(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.wizard.edit_id.is_some();
        let step = self.wizard.step.min(2);
        let title = if editing {
            "编辑挂载"
        } else {
            "新建挂载"
        };

        // 步骤指示
        let steps = [("1", "选择云存储"), ("2", "选择目录"), ("3", "挂载选项")];
        let mut stepper = div().flex().flex_row().items_center().gap(px(8.));
        for (i, (num, label)) in steps.iter().enumerate() {
            let active = i == step;
            let done = i < step;
            stepper =
                stepper.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .h(px(30.))
                        .px(px(11.))
                        .rounded(px(16.))
                        .border_1()
                        .border_color(rgb(if active {
                            C_PRIMARY
                        } else if done {
                            C_ACCENT
                        } else {
                            C_BORDER
                        }))
                        .bg(rgb(if active {
                            C_PRIMARY_WASH
                        } else if done {
                            C_ACCENT_WASH
                        } else {
                            C_RAISED
                        }))
                        .text_size(px(12.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(if active {
                            C_PRIMARY
                        } else if done {
                            C_ACCENT
                        } else {
                            C_MUTED
                        }))
                        .children(done.then(|| {
                            icon_svg("check", 13., if active { C_PRIMARY } else { C_ACCENT })
                        }))
                        .child(if done {
                            label.to_string()
                        } else {
                            format!("{num}  {label}")
                        }),
                );
            if i < 2 {
                stepper = stepper.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(C_ALUMINUM_DEEP))
                        .child("›"),
                );
            }
        }

        let cancel = key("wizard-cancel", "取消", KeyTone::Plastic, true).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.wizard.busy = false;
                this.screen = Screen::Mounts;
                this.status = None;
                cx.notify();
            },
        ));

        let header_area = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .w_full()
            .h(px(56.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .w_full()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight(600.))
                                    .text_color(rgb(C_FG))
                                    .child(title.to_string()),
                            )
                            .child(legend("选择云存储 → 选择目录 → 设置挂载点", C_MUTED)),
                    )
                    .child(div().flex_1())
                    .child(stepper)
                    .child(cancel),
            );

        if step == 1 {
            let dir_content = self.render_wizard_dir(cx);
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_hidden()
                .child(header_area)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .w_full()
                        .pt(px(12.))
                        .child(dir_content),
                )
                .into_any_element();
        }

        let content: AnyElement = match step {
            0 => self.render_wizard_storage(cx),
            _ => self.render_wizard_options(cx),
        };
        let scrollable = div()
            .id("wizard-scroll")
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .track_scroll(&self.wizard_scroll)
            .child(content);
        div()
            .flex()
            .flex_col()
            .w_full()
            .flex_1()
            .min_h(px(0.))
            .overflow_hidden()
            .child(header_area)
            .child(self.with_scrollbar("wizard-scroll", self.wizard_scroll.clone(), scrollable, cx))
            .into_any_element()
    }

    fn render_wizard_storage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let connections = self.config.connections.clone();
        let selected = self.wizard.storage_id.clone();
        let mut list = div().flex().flex_col().gap(px(8.)).mt(px(14.));
        if connections.is_empty() {
            list = list.child(
                panel()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .py(px(36.))
                    .child(icon_tile("cloud", true))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight(600.))
                            .child("还没有云存储"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child("先创建一个 S3 / SFTP / WebDAV 连接，再回来挂载目录。"),
                    )
                    .child(
                        key_icon(
                            "wiz-go-storage",
                            "plus",
                            "去新建云存储",
                            KeyTone::Run,
                            false,
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.open_new_storage(cx)),
                        ),
                    ),
            );
        } else {
            for conn in &connections {
                let is_selected = selected.as_deref() == Some(conn.id.as_str());
                let id = conn.id.clone();
                let row = div()
                    .id(SharedString::from(format!("wiz-st-{}", conn.id)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(if is_selected { C_PRIMARY } else { C_BORDER }))
                    .bg(rgb(if is_selected {
                        C_PRIMARY_WASH
                    } else {
                        C_RAISED
                    }))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(C_PLASTIC)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.wizard.storage_id = Some(id.clone());
                        this.wizard.sub.clear();
                        cx.notify();
                    }))
                    .child(icon_tile(protocol_icon(conn.protocol), is_selected))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight(600.))
                                            .child(conn.name.clone()),
                                    )
                                    .child(badge(conn.protocol.badge(), C_FG, false)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child(conn.summary()),
                            ),
                    )
                    .child(icon_svg(
                        if is_selected {
                            "circle-check"
                        } else {
                            "circle"
                        },
                        18.,
                        if is_selected {
                            C_PRIMARY
                        } else {
                            C_ALUMINUM_DEEP
                        },
                    ));
                list = list.child(row);
            }
        }
        list = list.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .mt(px(8.))
                .child(div().flex_1())
                .child(
                    key("wiz-step0-cancel", "取消", KeyTone::Plastic, false).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            this.screen = Screen::Mounts;
                            this.status = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    key_icon_right(
                        "wiz-step0-next",
                        "chevron-right",
                        "下一步：选择目录",
                        KeyTone::Run,
                        false,
                    )
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if this.wizard.storage_id.is_none() {
                            this.set_status(false, "请先选择一个云存储", cx);
                            return;
                        }
                        this.wizard.step = 1;
                        this.begin_browse(cx);
                    })),
                ),
        );
        div().flex().flex_col().child(list).into_any_element()
    }

    fn render_wizard_dir(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let conn = self
            .wizard
            .storage_id
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned();
        let Some(conn) = conn else {
            self.wizard.step = 0;
            return self.render_wizard_storage(cx);
        };
        let is_sftp = matches!(conn.config, ProtocolConfig::Sftp(_));
        let root_label = match &conn.config {
            ProtocolConfig::S3(c) => format!("{} › {}", conn.name, c.bucket),
            ProtocolConfig::Sftp(c) => format!("{} · {}@{}", conn.name, c.user, c.host),
            ProtocolConfig::WebDav(_) => conn.name.clone(),
        };
        let protocol_tag = match conn.protocol {
            Protocol::S3 => "固定桶",
            Protocol::Sftp => "SFTP",
            Protocol::WebDav => "WebDAV",
        };
        let normalized = rclone::normalize_sftp_path(&self.wizard.sub);
        let is_sftp_path = is_sftp || normalized.starts_with('~') || normalized.starts_with('/');

        // 路径面包屑片段
        let mut crumbs: Vec<(String, bool)> = Vec::new();
        if is_sftp_path {
            if normalized == "~" {
                crumbs.push(("~（主目录）".to_string(), true));
            } else if normalized == "/" {
                crumbs.push(("/（服务器根目录）".to_string(), true));
            } else if let Some(rest) = normalized.strip_prefix("~/") {
                crumbs.push(("~".to_string(), false));
                for part in rest.split('/').filter(|s| !s.is_empty()) {
                    crumbs.push((part.to_string(), false));
                }
            } else {
                crumbs.push(("/".to_string(), false));
                for part in normalized
                    .trim_start_matches('/')
                    .split('/')
                    .filter(|s| !s.is_empty())
                {
                    crumbs.push((part.to_string(), false));
                }
            }
        } else {
            crumbs.push(("/".to_string(), true));
            for part in normalized.split('/').filter(|s| !s.is_empty()) {
                crumbs.push((part.to_string(), false));
            }
        }
        if let Some(last) = crumbs.last_mut() {
            last.1 = true;
        }

        let parent = rclone::browse_parent(&conn, &self.wizard.sub);
        let up = if let Some(parent_path) = parent {
            let label = if is_sftp && normalized == "~" {
                "服务器根目录"
            } else {
                "上一层"
            };
            key_icon("wiz-up", "arrow-up", label, KeyTone::Plastic, true)
                .h(px(32.))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.wizard.sub = parent_path.clone();
                    this.load_dirs(cx);
                }))
        } else {
            key_icon("wiz-up", "arrow-up", "上一层", KeyTone::Ghost, true).h(px(32.))
        };
        let home_button = if is_sftp {
            Some(
                key_icon("wiz-home", "house", "主目录", KeyTone::Plastic, true)
                    .h(px(32.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if rclone::normalize_sftp_path(&this.wizard.sub) != "~" {
                            this.wizard.sub = "~".to_string();
                            this.load_dirs(cx);
                        }
                    })),
            )
        } else {
            None
        };

        let all_dirs = self.wizard.dirs.clone();
        let hidden_count = all_dirs.iter().filter(|d| d.starts_with('.')).count();
        let visible = self.visible_dirs();
        let selected_dir = self.wizard.selected_dir.clone();
        let selected_full = selected_dir
            .as_ref()
            .map(|name| rclone::join_browse_path(&conn, &self.wizard.sub, name));
        let effective_path = selected_full
            .clone()
            .unwrap_or_else(|| self.wizard.sub.clone());
        let root_blocked = webdav_root_blocked(&conn, &effective_path);
        let query = self.dir_jump_query.clone();
        let jump_match_name = self.dir_jump_match.and_then(|i| visible.get(i).cloned());
        let (hint_text, hint_color) = if query.is_empty() {
            ("单击选中，双击进入文件夹".to_string(), C_MUTED)
        } else if let Some(name) = &jump_match_name {
            (format!("已定位：{name}"), C_PRIMARY)
        } else {
            ("没有匹配的文件夹".to_string(), C_DANGER)
        };

        // 顶部存储信息 + 操作按钮
        let mut head_actions = div().flex().flex_row().items_center().gap(px(8.));
        if let Some(home) = home_button {
            head_actions = head_actions.child(home);
        }
        head_actions = head_actions.child(up).child(
            key_icon("wiz-refresh", "refresh-cw", "刷新", KeyTone::Plastic, true)
                .h(px(32.))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.load_dirs(cx))),
        );
        let head = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .flex_none()
            .child(icon_tile(protocol_icon(conn.protocol), true))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight(600.))
                            .child(root_label),
                    )
                    .child(legend("选择要挂载的目录", C_MUTED)),
            )
            .child(head_actions);

        // 当前路径条
        let mut crumb_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .min_w(px(0.));
        for (i, (name, last)) in crumbs.iter().enumerate() {
            if i > 0 {
                crumb_row = crumb_row.child(mono("›", C_ALUMINUM_DEEP));
            }
            crumb_row = crumb_row.child(
                div()
                    .text_size(px(13.))
                    .font_family(mono_font())
                    .font_weight(if *last {
                        FontWeight(600.)
                    } else {
                        FontWeight(400.)
                    })
                    .text_color(rgb(if *last { C_PRIMARY } else { C_MUTED }))
                    .child(name.clone()),
            );
        }
        let path_bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.))
            .flex_none()
            .h(px(44.))
            .mt(px(16.))
            .px(px(14.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(C_BORDER))
            .bg(rgb(C_PLASTIC))
            .child(badge(protocol_tag, C_PRIMARY, false))
            .child(crumb_row)
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child(format!("{} 个文件夹", visible.len())),
            );

        // 搜索框（带放大镜）与隐藏文件夹开关
        let jump_box = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .w(px(320.))
            .h(px(40.))
            .px(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(if query.is_empty() {
                C_CONTROL
            } else {
                C_PRIMARY
            }))
            .bg(rgb(C_RAISED))
            .child(icon_svg("search", 16., C_MUTED))
            .child(self.dir_jump.clone());
        let hidden_toggle = toggle_switch("wiz-show-hidden", self.show_hidden_dirs).on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.show_hidden_dirs = !this.show_hidden_dirs;
                if !this.show_hidden_dirs {
                    if let Some(sel) = this.wizard.selected_dir.clone() {
                        if sel.starts_with('.') {
                            this.wizard.selected_dir = None;
                        }
                    }
                }
                this.dir_jump_focus_pending = true;
                this.apply_dir_jump(cx);
                cx.notify();
            }),
        );
        let root_warning = if root_blocked {
            Some(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .flex_none()
                    .mt(px(12.))
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgb(C_DANGER_BORDER))
                    .bg(rgb(C_DANGER_WASH))
                    .child(icon_svg("circle-alert", 16., C_DANGER))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_DANGER))
                            .child("WebDAV 不能直接挂载根目录（部分服务禁止在根目录上传文件，且云端删除的文件可能无法及时同步）。请在下方双击进入或选择至少一个子目录；没有子目录时请先在网页端新建。"),
                    ),
            )
        } else {
            None
        };
        let toolbar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .flex_none()
            .mt(px(16.))
            .child(jump_box)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(hint_color))
                    .child(hint_text),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child("显示隐藏文件夹"),
                    )
                    .child(if hidden_count > 0 {
                        badge(format!("{hidden_count} 个"), C_MUTED, false)
                    } else {
                        div()
                    })
                    .child(hidden_toggle),
            );

        let list_header = div()
            .flex()
            .flex_row()
            .items_center()
            .flex_none()
            .h(px(36.))
            .px(px(16.))
            .border_b_1()
            .border_color(rgb(C_BORDER))
            .bg(rgb(C_PLASTIC))
            .child(
                div()
                    .flex_1()
                    .text_size(px(11.))
                    .font_weight(FontWeight(600.))
                    .text_color(rgb(C_MUTED))
                    .child("文件夹名称"),
            )
            .child(
                div()
                    .w(px(96.))
                    .flex()
                    .flex_row()
                    .justify_end()
                    .text_size(px(11.))
                    .font_weight(FontWeight(600.))
                    .text_color(rgb(C_MUTED))
                    .child("操作提示"),
            );

        let list_inner: AnyElement = if self.wizard.dirs_loading {
            div()
                .flex()
                .flex_1()
                .min_h(px(0.))
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(rgb(C_MUTED))
                .child("正在读取目录…")
                .into_any_element()
        } else if let Some(err) = self.wizard.dirs_error.clone() {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .m(px(16.))
                .p(px(14.))
                .rounded(px(10.))
                .border_1()
                .border_color(rgb(C_DANGER_BORDER))
                .bg(rgb(C_DANGER_WASH))
                .text_size(px(12.))
                .text_color(rgb(C_DANGER))
                .child("目录读取失败")
                .child(err)
                .into_any_element()
        } else if all_dirs.is_empty() {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .items_center()
                .justify_center()
                .gap(px(4.))
                .text_size(px(13.))
                .text_color(rgb(C_MUTED))
                .child("此目录下没有子文件夹")
                .child("可以直接进入下一步，挂载当前目录")
                .into_any_element()
        } else if visible.is_empty() {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .items_center()
                .justify_center()
                .gap(px(4.))
                .text_size(px(13.))
                .text_color(rgb(C_MUTED))
                .child(format!("此目录下有 {hidden_count} 个隐藏文件夹"))
                .child("打开“显示隐藏文件夹”后可见")
                .into_any_element()
        } else {
            let total = visible.len();
            let mut rows: Vec<AnyElement> = Vec::new();
            for (idx, dir) in visible.iter().enumerate() {
                let d = dir.clone();
                let dbl = dir.clone();
                let conn_click = conn.clone();
                let is_selected = selected_dir.as_deref() == Some(dir.as_str());
                let is_hidden = dir.starts_with('.');
                let is_last = idx + 1 == total;
                let mut row = div()
                    .id(SharedString::from(format!("wiz-dir-{}", dir)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .h(px(46.))
                    .flex_none()
                    .px(px(16.))
                    .bg(rgb(if is_selected {
                        C_PRIMARY_WASH
                    } else if idx % 2 == 1 {
                        C_PLASTIC
                    } else {
                        C_RAISED
                    }))
                    .cursor_pointer()
                    .hover(move |s| {
                        s.bg(rgb(if is_selected {
                            C_PRIMARY_WASH
                        } else {
                            C_PLASTIC_DEEP
                        }))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                            if ev.click_count >= 2 {
                                let joined =
                                    rclone::join_browse_path(&conn_click, &this.wizard.sub, &dbl);
                                this.wizard.sub = joined;
                                this.load_dirs(cx);
                            } else {
                                this.wizard.selected_dir = Some(d.clone());
                                this.dir_jump_match = None;
                                cx.notify();
                            }
                        }),
                    )
                    .child(icon_svg(
                        if is_selected { "folder-open" } else { "folder" },
                        18.,
                        if is_selected { C_PRIMARY } else { C_MUTED },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight(if is_selected { 600. } else { 500. }))
                            .text_color(rgb(if is_selected {
                                C_PRIMARY
                            } else if is_hidden {
                                C_MUTED
                            } else {
                                C_FG
                            }))
                            .child(dir.clone()),
                    );
                if is_selected {
                    row = row.child(badge("已选", C_PRIMARY, true));
                } else if is_hidden {
                    row = row.child(badge("隐藏", C_MUTED, false));
                } else {
                    row = row.child(
                        div()
                            .w(px(96.))
                            .flex()
                            .flex_row()
                            .justify_end()
                            .text_size(px(11.))
                            .font_family(mono_font())
                            .text_color(rgb(C_MUTED))
                            .child("双击进入"),
                    );
                }
                if !is_last {
                    row = row.border_b_1().border_color(rgb(C_BORDER));
                }
                rows.push(row.into_any_element());
            }
            let list = div()
                .id("wiz-dir-list")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&self.dir_scroll)
                .children(rows);
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .child(self.with_scrollbar("wiz-dir-list", self.dir_scroll.clone(), list, cx))
                .into_any_element()
        };

        let list_area = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .mt(px(16.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(C_BORDER))
            .bg(rgb(C_RAISED))
            .overflow_hidden()
            .child(list_header)
            .child(list_inner);

        // 底部：上一步 / 已选路径胶囊 / 下一步
        let selected_chip: AnyElement = if let Some(full) = selected_full.clone() {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .h(px(36.))
                .px(px(12.))
                .rounded(px(10.))
                .bg(rgb(C_PRIMARY_WASH))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(C_MUTED))
                        .child("已选目录"),
                )
                .child(icon_svg("folder-open", 16., C_PRIMARY))
                .child(
                    div()
                        .max_w(px(320.))
                        .truncate()
                        .font_family(mono_font())
                        .text_size(px(13.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(C_PRIMARY))
                        .child(browse_display(&conn, &full)),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .flex_none()
            .mt(px(16.))
            .pt(px(14.))
            .border_t_1()
            .border_color(rgb(C_BORDER))
            .child(
                key_icon(
                    "wiz-step1-back",
                    "arrow-left",
                    "上一步",
                    KeyTone::Plastic,
                    false,
                )
                .h(px(38.))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.wizard.step = 0;
                    cx.notify();
                })),
            )
            .child(selected_chip)
            .child(div().flex_1())
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(if root_blocked { C_DANGER } else { C_MUTED }))
                    .child(if root_blocked {
                        "请先选择或进入一个子目录"
                    } else if selected_dir.is_some() {
                        "点下一步挂载已选文件夹，或双击进入"
                    } else {
                        "单击选中，双击进入文件夹"
                    }),
            )
            .child({
                let next_button = key_icon_right(
                    "wiz-step1-next",
                    "chevron-right",
                    if root_blocked {
                        "请选择子目录"
                    } else {
                        "下一步：挂载选项"
                    },
                    if root_blocked {
                        KeyTone::Ghost
                    } else {
                        KeyTone::Run
                    },
                    false,
                )
                .h(px(38.))
                .min_w(px(168.));
                if root_blocked {
                    next_button
                } else {
                    next_button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        if let Some(sel) = this.wizard.selected_dir.clone() {
                            let Some(conn) = this
                                .wizard
                                .storage_id
                                .as_ref()
                                .and_then(|id| this.config.connection(id))
                                .cloned()
                            else {
                                this.set_status(false, "所选云存储不存在", cx);
                                return;
                            };
                            this.wizard.sub =
                                rclone::join_browse_path(&conn, &this.wizard.sub, &sel);
                            this.wizard.selected_dir = None;
                        }
                        this.wizard.step = 2;
                        cx.notify();
                    }))
                }
            });

        let mut body = panel()
            .flex_1()
            .min_h(px(0.))
            .p(px(20.))
            .child(head)
            .child(path_bar);
        if let Some(warning) = root_warning {
            body = body.child(warning);
        }
        body.child(toolbar)
            .child(list_area)
            .child(footer)
            .into_any_element()
    }

    fn render_wizard_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let editing = self.wizard.edit_id.is_some();
        let Some(conn) = self
            .wizard
            .storage_id
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned()
        else {
            self.wizard.step = 0;
            return self.render_wizard_storage(cx);
        };
        let auto_label = mounts::make_label(&conn.name, &self.wizard.sub);
        let custom_label = self.wizard.label_input.read(cx).value().trim().to_string();
        let label = if custom_label.is_empty() {
            auto_label.clone()
        } else {
            custom_label
        };

        // 概要
        let summary = panel().bg(rgb(C_PLASTIC)).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(icon_tile(protocol_icon(conn.protocol), true))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight(600.))
                                .child(label.clone()),
                        )
                        .child(div().text_size(px(12.)).text_color(rgb(C_MUTED)).child(
                            if matches!(conn.config, ProtocolConfig::Sftp(_)) {
                                format!(
                                    "{} · {}",
                                    conn.name,
                                    browse_display(&conn, &self.wizard.sub)
                                )
                            } else {
                                format!(
                                    "{} · {} › {}",
                                    conn.name,
                                    conn.bucket_or_name(),
                                    if self.wizard.sub.is_empty() {
                                        "根目录".to_string()
                                    } else {
                                        self.wizard.sub.clone()
                                    }
                                )
                            },
                        )),
                )
                .child(div().flex_1())
                .child(badge(conn.protocol.badge(), C_FG, false)),
        );

        // 挂载位置
        let mut options = panel()
            .mt(px(12.))
            .child(legend("挂载名称与位置", C_MUTED))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .mt(px(10.))
                    .child(labeled("挂载名称", &self.wizard.label_input))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child(format!(
                            "用于挂载列表、Windows 卷标和 macOS 默认路径；留空时使用：{auto_label}"
                        )),
                    ),
            )
            .child(div().flex().flex_col().gap(px(12.)).mt(px(12.)));

        #[cfg(windows)]
        {
            let mut type_row = div().flex().flex_row().gap(px(8.));
            for dt in [DriveType::Local, DriveType::Network] {
                let selected = self.wizard.drive_type == dt;
                let (icon, label) = match dt {
                    DriveType::Local => ("hard-drive", "本地盘"),
                    DriveType::Network => ("network", "网络驱动器"),
                };
                type_row = type_row.child(
                    seg_icon(
                        SharedString::from(format!("wiz-drive-{}", dt.label())),
                        icon,
                        label,
                        selected,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.wizard.drive_type = dt;
                            cx.notify();
                        },
                    )),
                );
            }
            options = options.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(legend("驱动器类型", C_MUTED))
                    .child(type_row)
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child("本地盘显示为固定磁盘；网络驱动器以网络位置方式映射。"),
                    ),
            );

            let mut available = mounts::available_drives();
            // 编辑已挂载的配置时，当前正在使用的盘符也要出现在候选里
            if let Some(cur) = self.wizard.win_drive.clone() {
                if !available.contains(&cur) {
                    available.insert(0, cur);
                }
            }
            let chosen = self
                .wizard
                .win_drive
                .clone()
                .filter(|d| available.contains(d))
                .or_else(|| mounts::pick_drive(None));
            let mut grid = div().flex().flex_row().flex_wrap().gap(px(6.));
            if available.is_empty() {
                grid = grid.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(C_DANGER))
                        .child("没有空闲盘符，请先释放一个驱动器号"),
                );
            } else {
                for d in available.iter().take(20) {
                    let is_sel = chosen.as_deref() == Some(d.as_str());
                    let letter = d.clone();
                    grid = grid.child(
                        div()
                            .id(SharedString::from(format!("wiz-letter-{}", d)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .w(px(52.))
                            .h(px(34.))
                            .rounded(px(7.))
                            .border_1()
                            .border_color(rgb(if is_sel { C_PRIMARY } else { C_BORDER }))
                            .bg(rgb(if is_sel { C_PRIMARY_WASH } else { C_PLASTIC }))
                            .text_color(rgb(if is_sel { C_PRIMARY } else { C_FG }))
                            .font_family(mono_font())
                            .text_size(px(13.))
                            .font_weight(FontWeight(600.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(C_PRIMARY_WASH)))
                            .child(d.clone())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.wizard.win_drive = Some(letter.clone());
                                cx.notify();
                            })),
                    );
                }
            }
            options = options.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(legend("盘符（自动列出空闲盘符）", C_MUTED))
                    .child(grid),
            );
        }

        #[cfg(not(windows))]
        {
            let _ = &mut options;
            options = options.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(legend("挂载路径", C_MUTED))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(38.))
                            .px(px(10.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(rgb(C_CONTROL))
                            .bg(rgb(C_RAISED))
                            .child(self.wizard.mac_path.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child(format!(
                                "留空则挂载到默认路径（{} 下的同名目录），目录不存在会自动创建；权限不足时会弹出系统密码框。",
                                self.config.settings.mac_root
                            )),
                    ),
            );
        }

        // 缓存模式
        let mut cache_row = div().flex().flex_row().gap(px(8.));
        for mode in CacheMode::ALL {
            let selected = self.wizard.cache == mode;
            cache_row = cache_row.child(
                seg(
                    SharedString::from(format!("wiz-cache-{}", mode.label())),
                    mode.label(),
                    selected,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.wizard.cache = mode;
                    cx.notify();
                })),
            );
        }
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(legend("缓存模式", C_MUTED))
                .child(cache_row)
                .child(div().text_size(px(11.)).text_color(rgb(C_MUTED)).child(
                    if self.wizard.cache == CacheMode::Off {
                        "直接上传：写入直接传到云端，资源管理器复制进度条会一直显示到上传完成；但不支持覆盖已有文件、随机写等操作，复制 .exe 等文件可能失败，仅建议用于只读/新增小文件场景。"
                    } else {
                        "Full（推荐）：读写都走本地缓存，兼容性最好；Minimal：仅对读写打开的文件使用缓存，节省磁盘空间。文件写入本地缓存后会在后台自动上传，上传进度由 CloudFile 系统上传进度窗口显示。"
                    },
                )),
        );

        // 只读
        let ro = self.wizard.read_only;
        options = options.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .pt(px(2.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight(600.))
                                .child("只读挂载"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(C_MUTED))
                                .child("开启后本地无法写入或删除云端文件"),
                        ),
                )
                .child(toggle_switch("wiz-ro", ro).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.wizard.read_only = !this.wizard.read_only;
                        cx.notify();
                    },
                ))),
        );

        let mut footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .mt(px(14.))
            .pt(px(12.))
            .border_t_1()
            .border_color(rgb(C_BORDER));
        if let Some(id) = self.wizard.edit_id.clone() {
            footer = footer.child(
                key("wiz-remove", "移除挂载配置", KeyTone::Stop, true).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_mount(&id, cx)),
                ),
            );
        }
        footer = footer
            .child(
                key_icon(
                    "wiz-step2-back",
                    "arrow-left",
                    "上一步",
                    KeyTone::Plastic,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.wizard.step = 1;
                    this.load_dirs(cx);
                })),
            )
            .child(div().flex_1())
            .child(
                key("wiz-step2-cancel", "取消", KeyTone::Plastic, false).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.screen = Screen::Mounts;
                        this.status = None;
                        cx.notify();
                    },
                )),
            )
            .child(
                key(
                    "wiz-confirm",
                    if self.wizard.busy {
                        "挂载中…".to_string()
                    } else if editing {
                        "保存并挂载".to_string()
                    } else {
                        "挂载".to_string()
                    },
                    KeyTone::Run,
                    false,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.confirm_wizard(cx))),
            );

        div()
            .flex()
            .flex_col()
            .pt(px(14.))
            .child(summary)
            .child(options)
            .child(footer)
            .into_any_element()
    }

    // ───────────── 渲染：设置页 ─────────────

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (update_badge, badge_color, notes, available) = match &self.update {
            UpdateState::Idle => ("尚未检查".to_string(), C_MUTED, None, None),
            UpdateState::Checking => ("检查中…".to_string(), C_PRIMARY, None, None),
            UpdateState::UpToDate => ("已是最新".to_string(), C_ACCENT, None, None),
            UpdateState::Available(info) => (
                format!("有新版本 v{}", info.version),
                C_ACCENT,
                Some(info.notes.clone()),
                Some(info.clone()),
            ),
            UpdateState::Downloading => ("下载中…".to_string(), C_PRIMARY, None, None),
            UpdateState::Ready(msg) => (msg.clone(), C_ACCENT, None, None),
            UpdateState::Error(e) => (format!("检查失败：{e}"), C_DANGER, None, None),
        };

        // 1. 在线升级
        let mut update_card =
            panel().child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(icon_tile("rotate-cw", true))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight(600.))
                                    .child("在线升级"),
                            )
                            .child(div().text_size(px(12.)).text_color(rgb(C_MUTED)).child(
                                format!(
                                    "当前版本 v{} · 更新来自 GitHub Releases（yh4922/cloudfile）",
                                    update::CURRENT_VERSION
                                ),
                            )),
                    )
                    .child(badge(update_badge, badge_color, true)),
            );
        if let Some(n) = notes {
            let lines: Vec<AnyElement> = n
                .lines()
                .filter(|l| !l.trim().is_empty())
                .take(5)
                .map(|l| {
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(C_FG))
                        .child(l.trim_start_matches(['#', '-', '*', ' ']).to_string())
                        .into_any_element()
                })
                .collect();
            if !lines.is_empty() {
                update_card = update_card.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .mt(px(10.))
                        .p(px(10.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgb(C_BORDER))
                        .bg(rgb(C_PLASTIC))
                        .child(legend("更新说明", C_MUTED))
                        .children(lines),
                );
            }
        }
        let mut update_actions = div().flex().flex_row().gap(px(8.)).mt(px(12.)).child(
            key(
                "update-check",
                if self.update_busy {
                    "请稍候…"
                } else {
                    "检查更新"
                },
                KeyTone::Plastic,
                false,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.check_update(cx))),
        );
        if let Some(info) = available {
            let version = info.version.clone();
            update_actions = update_actions.child(
                key(
                    "update-download",
                    format!("下载并更新 v{version}"),
                    KeyTone::Run,
                    false,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.download_update(info.clone(), cx)
                })),
            );
        }
        update_card = update_card.child(update_actions);

        // 2. 启动
        let autostart_on = self.autostart;
        let startup_card = panel().mt(px(12.)).child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight(600.))
                                .child("开机自启动"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(C_MUTED))
                                .child("登录系统后自动启动 CloudFile 并恢复上次的挂载"),
                        ),
                )
                .child(badge(
                    if autostart_on {
                        "已开启"
                    } else {
                        "已关闭"
                    },
                    if autostart_on { C_ACCENT } else { C_MUTED },
                    true,
                ))
                .child(
                    toggle_switch("autostart-toggle", autostart_on).on_click(cx.listener(
                        |this, _: &ClickEvent, _, cx| {
                            let next = !this.autostart;
                            match autostart::set_enabled(next) {
                                Ok(()) => {
                                    this.autostart = next;
                                    this.status = Some((
                                        if next {
                                            "已开启开机自启动".into()
                                        } else {
                                            "已关闭开机自启动".into()
                                        },
                                        true,
                                    ));
                                }
                                Err(e) => this.status = Some((e, false)),
                            }
                            cx.notify();
                        },
                    )),
                ),
        );

        // 3. 挂载默认值
        let settings = self.config.settings.clone();
        let mut cache_row = div().flex().flex_row().gap(px(8.));
        for mode in CacheMode::ALL {
            let selected = settings.default_cache == mode;
            cache_row = cache_row.child(
                seg(
                    SharedString::from(format!("set-cache-{}", mode.label())),
                    mode.label(),
                    selected,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.config.settings.default_cache = mode;
                    let _ = this.config.save();
                    cx.notify();
                })),
            );
        }

        let ro = settings.default_read_only;
        let mut dtype_row = div().flex().flex_row().gap(px(8.));
        for dt in [DriveType::Local, DriveType::Network] {
            let selected = settings.default_drive_type == dt;
            dtype_row = dtype_row.child(
                seg(
                    SharedString::from(format!("set-drive-{}", dt.label())),
                    dt.label(),
                    selected,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.config.settings.default_drive_type = dt;
                    let _ = this.config.save();
                    cx.notify();
                })),
            );
        }

        let defaults_card = panel()
            .mt(px(12.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight(600.))
                    .child("挂载默认值"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .mt(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(16.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .flex_1()
                                    .child(legend("默认缓存模式", C_MUTED))
                                    .child(cache_row),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .w(px(240.))
                                    .child(legend("默认只读", C_MUTED))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .h(px(34.))
                                            .gap(px(8.))
                                            .child(badge(
                                                if ro { "开启" } else { "关闭" },
                                                if ro { C_PRIMARY } else { C_MUTED },
                                                false,
                                            ))
                                            .child(toggle_switch("set-ro", ro).on_click(
                                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                                    let next =
                                                        !this.config.settings.default_read_only;
                                                    this.config.settings.default_read_only = next;
                                                    let _ = this.config.save();
                                                    cx.notify();
                                                }),
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(legend("Windows 驱动器类型", C_MUTED))
                            .child(dtype_row),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(legend("macOS 挂载根目录", C_MUTED))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .flex_1()
                                            .h(px(38.))
                                            .px(px(10.))
                                            .bg(rgb(C_RAISED))
                                            .border_1()
                                            .border_color(rgb(C_CONTROL))
                                            .rounded(px(8.))
                                            .child(self.mac_root_input.clone()),
                                    )
                                    .child(
                                        key("set-mac-root-save", "保存", KeyTone::Plastic, false)
                                            .on_click(cx.listener(
                                                |this, _: &ClickEvent, _, cx| {
                                                    let v = this
                                                        .mac_root_input
                                                        .read(cx)
                                                        .value()
                                                        .trim()
                                                        .to_string();
                                                    this.config.settings.mac_root = if v.is_empty()
                                                    {
                                                        "~/CloudFile".into()
                                                    } else {
                                                        v
                                                    };
                                                    match this.config.save() {
                                                        Ok(()) => {
                                                            this.status = Some((
                                                                "已保存挂载默认值".into(),
                                                                true,
                                                            ))
                                                        }
                                                        Err(e) => this.status = Some((e, false)),
                                                    }
                                                    cx.notify();
                                                },
                                            )),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(C_MUTED))
                                    .child("留空或相对路径无效时回退为 ~/CloudFile/<挂载名>"),
                            ),
                    ),
            );

        // 4. 运行环境
        let fuse_label = if cfg!(target_os = "macos") {
            if self.engine.fuse_t {
                "已安装".to_string()
            } else {
                "首次挂载自动安装".to_string()
            }
        } else {
            "仅 macOS".to_string()
        };
        let winfsp_label = if cfg!(windows) {
            if self.engine.winfsp {
                "已安装".to_string()
            } else {
                "未安装（挂载前请安装 WinFsp 2.x）".to_string()
            }
        } else {
            "仅 Windows".to_string()
        };
        let env_rows = [
            (
                "rclone 引擎",
                self.engine
                    .version
                    .clone()
                    .unwrap_or_else(|| "未找到".into()),
                self.engine.version.is_some(),
            ),
            ("WinFsp 驱动", winfsp_label, self.engine.winfsp),
            ("macOS FUSE-T", fuse_label, self.engine.fuse_t),
            ("凭据存储", "系统钥匙串".to_string(), true),
        ];
        let mut env_list = div().flex().flex_col().gap(px(8.)).mt(px(10.));
        for (label, value, live) in env_rows {
            env_list = env_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().text_size(px(13.)).child(label))
                    .child(badge(value, if live { C_ACCENT } else { C_WARN }, live)),
            );
        }
        let env_card = panel()
            .mt(px(12.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight(600.))
                    .child("运行环境"),
            )
            .child(env_list);

        let column = div()
            .flex()
            .flex_col()
            .w(px(760.))
            .child(update_card)
            .child(startup_card)
            .child(defaults_card)
            .child(env_card)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mt(px(14.))
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child("CloudFile 把 S3 兼容存储（固定桶）、SFTP 与 WebDAV 挂载为本地驱动器或目录。")
                    .child("github.com/yh4922/cloudfile"),
            );

        let header = self.render_header("设置", "版本更新、开机自启动与挂载默认值", None);
        self.page_shell(
            header,
            "settings-scroll",
            self.settings_scroll.clone(),
            div().flex().flex_col().pt(px(14.)).child(column),
            cx,
        )
    }
}

/// 连接在概要里显示的存储位置说明。
trait ConnectionSummaryExt {
    fn bucket_or_name(&self) -> String;
}

impl ConnectionSummaryExt for Connection {
    fn bucket_or_name(&self) -> String {
        match &self.config {
            ProtocolConfig::S3(c) => c.bucket.clone(),
            ProtocolConfig::Sftp(c) => {
                if c.remote_path.is_empty() {
                    "~".into()
                } else {
                    format!("/{}", c.remote_path.trim_matches('/'))
                }
            }
            ProtocolConfig::WebDav(c) => {
                if c.remote_path.is_empty() {
                    "/".into()
                } else {
                    format!("/{}", c.remote_path.trim_matches('/'))
                }
            }
        }
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.dir_jump_focus_pending
            && self.screen == Screen::MountWizard
            && self.wizard.step == 1
        {
            self.dir_jump_focus_pending = false;
            window.focus(&self.dir_jump.focus_handle(cx));
        }
        let content: AnyElement = match self.screen {
            Screen::Mounts => self.render_mounts(cx),
            Screen::Storages => self.render_storages(cx),
            Screen::Settings => self.render_settings(cx),
            Screen::StorageForm => self.render_storage_form(cx),
            Screen::MountWizard => self.render_wizard(cx),
        };
        let toast = self.render_status_banner(cx);

        let mut main = div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .px(px(24.))
                    .pt(px(12.))
                    .pb(px(16.))
                    .child(content),
            );
        if let Some(banner) = toast {
            main = main.child(
                div()
                    .absolute()
                    .right(px(24.))
                    .bottom(px(18.))
                    .max_w(px(520.))
                    .child(banner),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(C_SURFACE))
            .text_color(rgb(C_FG))
            .text_size(px(13.))
            .font(app_font())
            .child(self.render_titlebar(cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(main),
            )
    }
}
