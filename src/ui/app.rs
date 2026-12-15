use crate::config::{
    AppConfig, CacheMode, Connection, DriveType, MountPrefs, Protocol, ProtocolConfig, S3Config,
    Secret, Settings, SftpAuth, SftpConfig, WebDavConfig,
};
use crate::ui::input::TextInput;
use crate::{autostart, logbus, mounts, rclone, secrets, update};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, Render, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};
use std::time::Duration;
use update::ReleaseInfo;

// Hardware Tactile（冷调现代化）配色
const C_SURFACE: u32 = 0xeef0f3;
const C_FG: u32 = 0x171a21;
const C_RAISED: u32 = 0xfbfcfd;
const C_MUTED: u32 = 0x5b6473;
const C_ACCENT: u32 = 0x12805c;
const C_DANGER: u32 = 0xb42318;
const C_DANGER_DEEP: u32 = 0x7a1a12;
const C_DANGER_WASH: u32 = 0xfde8e6;
const C_BORDER: u32 = 0xc5ccd7;
const C_PRIMARY: u32 = 0x2f6bf6;
const C_PRIMARY_DEEP: u32 = 0x1b4fd1;
const C_PRIMARY_WASH: u32 = 0xe7eefd;
const C_PLASTIC: u32 = 0xf4f6f9;
const C_PLASTIC_DEEP: u32 = 0xe2e6ed;
const C_ALUMINUM: u32 = 0xd9dee6;
const C_ALUMINUM_DEEP: u32 = 0xaab3c0;
const WHITE: u32 = 0xffffff;

fn ui_font() -> &'static str {
    if cfg!(windows) {
        "Microsoft YaHei"
    } else {
        "PingFang SC"
    }
}

fn mono_font() -> &'static str {
    if cfg!(windows) {
        "Cascadia Mono"
    } else {
        "Menlo"
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Mounts,
    MountNew,
    Storages,
    StorageNew,
    Settings,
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

#[derive(Clone, Copy)]
enum KeyTone {
    Plastic,
    Run,
    Stop,
    Seated,
    Outline,
}

fn key_style(tone: KeyTone, _small: bool) -> (u32, u32, u32, u32) {
    // (bg, border, fg, hover bg)
    match tone {
        KeyTone::Plastic => (C_PLASTIC, C_BORDER, C_FG, C_RAISED),
        KeyTone::Run => (C_PRIMARY, C_PRIMARY_DEEP, WHITE, 0x3f79f8),
        KeyTone::Stop => (C_DANGER, C_DANGER_DEEP, WHITE, 0xc53025),
        KeyTone::Seated => (C_PLASTIC_DEEP, C_BORDER, C_FG, C_PLASTIC_DEEP),
        KeyTone::Outline => (C_RAISED, C_PRIMARY, C_PRIMARY, C_PRIMARY_WASH),
    }
}

fn key(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    tone: KeyTone,
    small: bool,
) -> Stateful<Div> {
    let label: SharedString = label.into().into();
    let (bg, border, fg, hover) = key_style(tone, small);
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(if small { 28. } else { 36. }))
        .px(px(if small { 8. } else { 11. }))
        .rounded(px(if small { 5. } else { 6. }))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_color(rgb(fg))
        .text_size(px(if small { 11. } else { 12. }))
        .font_weight(FontWeight(600.))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)))
        .child(label)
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
        .px(px(6.))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(C_BORDER))
        .bg(rgb(C_RAISED))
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
                .h(px(36.))
                .px(px(10.))
                .bg(rgb(C_PLASTIC_DEEP))
                .border_1()
                .border_color(rgb(C_BORDER))
                .rounded(px(6.))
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
    let track = if on { track.justify_end() } else { track.justify_start() };
    track.child(
        div()
            .size(px(18.))
            .rounded(px(9.))
            .bg(rgb(C_RAISED))
            .border_1()
            .border_color(rgb(C_BORDER)),
    )
}

fn icon_tile(glyph: &str, primary: bool) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .size(px(32.))
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(if primary { C_PRIMARY } else { C_BORDER }))
        .bg(rgb(if primary { C_PRIMARY_WASH } else { C_PLASTIC_DEEP }))
        .text_color(rgb(if primary { C_PRIMARY } else { C_MUTED }))
        .text_size(px(15.))
        .child(glyph.to_string())
}

fn protocol_glyph(p: Protocol) -> &'static str {
    match p {
        Protocol::S3 => "▤",
        Protocol::Sftp => "▣",
        Protocol::WebDav => "◍",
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
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            match rx.try_recv() {
                Ok(value) => {
                    let _ = this.update(cx, |this, cx| done(this, value, cx));
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
    })
    .detach();
}

// ───────────────────────── 表单状态 ─────────────────────────

struct StorageForm {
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
        self.s3_path_style = true;
        self.sftp_auth = SftpAuth::Password;
    }

    fn load(&mut self, conn: &Connection, secret: &Secret, cx: &mut App) {
        self.clear(cx);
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
        protocol: Protocol,
        existing_prefs: Option<MountPrefs>,
        cx: &App,
    ) -> Connection {
        let val = |e: &Entity<TextInput>| e.read(cx).value().trim().to_string();
        let name = val(&self.name);
        let config = match protocol {
            Protocol::S3 => ProtocolConfig::S3(S3Config {
                endpoint: val(&self.s3_endpoint),
                region: {
                    let r = val(&self.s3_region);
                    if r.is_empty() { "auto".to_string() } else { r }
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
            protocol,
            config,
            mount: existing_prefs.unwrap_or_default(),
        }
    }

    fn build_secret(&self, protocol: Protocol, cx: &App) -> Secret {
        let val = |e: &Entity<TextInput>| e.read(cx).value().trim().to_string();
        match protocol {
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

struct EngineInfo {
    version: Option<String>,
    winfsp: bool,
    fuse_t: bool,
}

// ───────────────────────── 主视图 ─────────────────────────

pub struct AppView {
    focus_handle: FocusHandle,
    screen: Screen,
    config: AppConfig,
    mounts: Vec<mounts::MountSpec>,
    selected_mount: Option<String>,
    selected_storage: Option<String>,
    logs: Vec<logbus::LogEntry>,
    last_log_seq: u64,
    form: StorageForm,
    editing_storage_id: Option<String>,
    storage_protocol: Protocol,
    storage_busy: bool,
    // 创建挂载
    mount_storage: Option<String>,
    mount_sub: String,
    mount_edit_id: Option<String>,
    mount_read_only: bool,
    mount_cache: CacheMode,
    mount_drive_type: DriveType,
    mount_win_drive: Option<String>,
    mount_mac_path: Entity<TextInput>,
    mount_dirs: Vec<String>,
    mount_dirs_loading: bool,
    mount_dirs_error: Option<String>,
    dir_request: u64,
    mount_busy: bool,
    // 设置
    mac_root_input: Entity<TextInput>,
    autostart: bool,
    engine: EngineInfo,
    update: UpdateState,
    update_busy: bool,
    status: Option<(String, bool)>,
}

impl Focusable for AppView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl AppView {
    pub fn new(cx: &mut Context<Self>) -> Self {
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
        let mount_mac_path = cx.new(|cx| TextInput::new(cx, "默认 ~/CloudFile/<挂载名>", false));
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
        let initial_mounts_for_restore = saved_mounts.clone();

        let mut view = Self {
            focus_handle: cx.focus_handle(),
            screen: Screen::Mounts,
            config,
            selected_mount: saved_mounts.first().map(|m| m.id.clone()),
            selected_storage: first_storage.clone(),
            mounts: saved_mounts,
            logs,
            last_log_seq,
            form,
            editing_storage_id: None,
            storage_protocol: Protocol::S3,
            storage_busy: false,
            mount_storage: first_storage,
            mount_sub: String::new(),
            mount_edit_id: None,
            mount_read_only: default_read_only,
            mount_cache: default_cache,
            mount_drive_type: default_drive_type,
            mount_win_drive: None,
            mount_mac_path,
            mount_dirs: Vec::new(),
            mount_dirs_loading: false,
            mount_dirs_error: None,
            dir_request: 0,
            mount_busy: false,
            mac_root_input,
            autostart: autostart_on,
            engine,
            update: UpdateState::Idle,
            update_busy: false,
            status: None,
        };

        // 日志轮询
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let alive = this
                .update(cx, |this, cx| {
                    let entries = logbus::since(this.last_log_seq);
                    if !entries.is_empty() {
                        this.last_log_seq = entries.last().map(|e| e.seq).unwrap_or(this.last_log_seq);
                        this.logs.extend(entries);
                        if this.logs.len() > 300 {
                            let overflow = this.logs.len() - 300;
                            this.logs.drain(0..overflow);
                        }
                        cx.notify();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        })
        .detach();

        // 启动时恢复上次的挂载（后台线程）
        if !initial_mounts_for_restore.is_empty() && rclone::rclone_path().is_some() {
            let specs = initial_mounts_for_restore;
            let conns = view.config.connections.clone();
            let settings = view.config.settings.clone();
            spawn_bg(
                cx,
                move || {
                    let mut out = Vec::new();
                    for spec in specs {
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
        let msg = msg.into();
        self.status = Some((msg.clone(), ok));
        cx.notify();
    }

    fn storage_name(&self, id: &str) -> String {
        self.config
            .connection(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "（已删除的云存储）".to_string())
    }

    fn goto(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        self.status = None;
        match screen {
            Screen::Storages => {
                if self.editing_storage_id.is_none() {
                    if let Some(conn) = self.config.connections.first().cloned() {
                        self.load_storage_into_form(&conn.id, cx);
                        self.storage_protocol = conn.protocol;
                    } else {
                        self.selected_storage = None;
                    }
                }
            }
            Screen::StorageNew => {
                self.editing_storage_id = None;
                self.selected_storage = None;
                self.storage_protocol = Protocol::S3;
                self.form.clear(cx);
            }
            Screen::MountNew => {
                if self.mount_storage.is_none() {
                    self.mount_storage = self.config.connections.first().map(|c| c.id.clone());
                }
                if self.mount_edit_id.is_none() {
                    self.mount_sub.clear();
                }
                self.load_dirs(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn load_storage_into_form(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(conn) = self.config.connection(id).cloned() {
            let secret = secrets::load(id).unwrap_or_default();
            self.form.load(&conn, &secret, cx);
            self.editing_storage_id = Some(id.to_string());
            self.selected_storage = Some(id.to_string());
            self.storage_protocol = conn.protocol;
        }
    }

    // ───────────── 云存储 CRUD ─────────────

    fn save_storage(&mut self, creating: bool, cx: &mut Context<Self>) {
        let id = self
            .editing_storage_id
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
        let prefs = self.config.connection(&id).map(|c| c.mount.clone());
        let conn = self
            .form
            .build_connection(id.clone(), self.storage_protocol, prefs, cx);
        if let Err(e) = mounts::validate_connection(&conn) {
            self.set_status(false, format!("无法保存：{e}"), cx);
            return;
        }
        let secret = self.form.build_secret(self.storage_protocol, cx);
        if let Err(e) = secrets::store(&conn.id, &secret) {
            self.set_status(false, format!("无法保存凭据：{e}"), cx);
            return;
        }
        if let Some(existing) = self.config.connection_mut(&conn.id) {
            *existing = conn.clone();
        } else {
            self.config.connections.push(conn.clone());
        }
        if let Err(e) = self.config.save() {
            self.set_status(false, e, cx);
            return;
        }
        self.selected_storage = Some(conn.id.clone());
        self.editing_storage_id = Some(conn.id.clone());
        let msg = format!("已保存云存储「{}」", conn.name);
        logbus::push("system", "INFO", msg.clone());
        self.status = Some((msg, true));
        if creating {
            self.screen = Screen::Storages;
        }
        cx.notify();
    }

    fn test_current_storage(&mut self, cx: &mut Context<Self>) {
        if self.storage_busy {
            return;
        }
        let id = self
            .editing_storage_id
            .clone()
            .unwrap_or_else(|| "new".to_string());
        let conn = self
            .form
            .build_connection(id, self.storage_protocol, None, cx);
        if let Err(e) = mounts::validate_connection(&conn) {
            self.set_status(false, format!("无法测试：{e}"), cx);
            return;
        }
        let secret = self.form.build_secret(self.storage_protocol, cx);
        let name = conn.name.clone();
        self.storage_busy = true;
        self.status = Some(("正在测试连接…".into(), true));
        cx.notify();
        spawn_bg(
            cx,
            move || rclone::test_connection(&conn, &secret),
            move |this, res, cx| {
                this.storage_busy = false;
                match res {
                    Ok(ms) => {
                        let msg = format!("连接成功 · {ms} ms · 可以访问");
                        logbus::push(&name, "INFO", msg.clone());
                        this.status = Some((msg, true));
                    }
                    Err(e) => {
                        let msg = format!("连接失败：{e}");
                        logbus::push(&name, "ERROR", msg.clone());
                        this.status = Some((msg, false));
                    }
                }
                cx.notify();
            },
        );
    }

    fn delete_selected_storage(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected_storage.clone() else {
            self.set_status(false, "请先选择一个云存储", cx);
            return;
        };
        let name = self.storage_name(&id);
        // 卸载并移除基于它的挂载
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
        let _ = secrets::delete(&id);
        self.config.connections.retain(|c| c.id != id);
        if let Err(e) = self.config.save() {
            self.set_status(false, e, cx);
            return;
        }
        self.editing_storage_id = None;
        self.selected_storage = None;
        if let Some(next) = self.config.connections.first().cloned() {
            self.load_storage_into_form(&next.id, cx);
        } else {
            self.form.clear(cx);
        }
        let msg = format!("已删除云存储「{name}」");
        logbus::push("system", "INFO", msg.clone());
        self.status = Some((msg, true));
        cx.notify();
    }

    // ───────────── 挂载管理 ─────────────

    fn load_dirs(&mut self, cx: &mut Context<Self>) {
        self.dir_request += 1;
        let req = self.dir_request;
        let Some(conn) = self
            .mount_storage
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned()
        else {
            self.mount_dirs.clear();
            self.mount_dirs_error = None;
            self.mount_dirs_loading = false;
            cx.notify();
            return;
        };
        let sub = self.mount_sub.clone();
        self.mount_dirs_loading = true;
        self.mount_dirs_error = None;
        cx.notify();
        spawn_bg(
            cx,
            move || {
                let secret = secrets::load(&conn.id).unwrap_or_default();
                rclone::list_dirs(&conn, &secret, &sub)
            },
            move |this, res, cx| {
                if this.dir_request != req {
                    return;
                }
                this.mount_dirs_loading = false;
                match res {
                    Ok(dirs) => {
                        this.mount_dirs = dirs;
                        this.mount_dirs_error = None;
                    }
                    Err(e) => {
                        this.mount_dirs.clear();
                        this.mount_dirs_error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }

    fn start_mount(&mut self, storage_id: Option<String>, cx: &mut Context<Self>) {
        self.mount_edit_id = None;
        self.mount_sub.clear();
        self.mount_read_only = self.config.settings.default_read_only;
        self.mount_cache = self.config.settings.default_cache;
        self.mount_drive_type = self.config.settings.default_drive_type;
        self.mount_win_drive = None;
        self.mount_mac_path.update(cx, |i, cx| i.set_value("", cx));
        self.mount_storage = storage_id.or_else(|| self.config.connections.first().map(|c| c.id.clone()));
        self.screen = Screen::MountNew;
        self.status = None;
        self.load_dirs(cx);
    }

    fn edit_mount(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(spec) = self.mounts.iter().find(|m| m.id == id).cloned() else {
            return;
        };
        self.mount_edit_id = Some(spec.id.clone());
        self.mount_storage = Some(spec.storage_id.clone());
        self.mount_sub = spec.path.clone();
        self.mount_read_only = spec.prefs.read_only;
        self.mount_cache = spec.prefs.cache_mode;
        self.mount_drive_type = spec.prefs.drive_type;
        self.mount_win_drive = spec.prefs.win_drive.clone();
        let mac = spec.prefs.mac_path.clone().unwrap_or_default();
        self.mount_mac_path.update(cx, |i, cx| i.set_value(&mac, cx));
        self.screen = Screen::MountNew;
        self.status = None;
        self.load_dirs(cx);
    }

    fn mount_spec(&mut self, spec: mounts::MountSpec, cx: &mut Context<Self>) {
        if self.mount_busy {
            return;
        }
        let Some(conn) = self.config.connection(&spec.storage_id).cloned() else {
            self.set_status(false, "所属云存储已不存在", cx);
            return;
        };
        let settings = self.config.settings.clone();
        let spec_id = spec.id.clone();
        let label = spec.label.clone();
        self.mount_busy = true;
        self.status = Some((format!("正在挂载「{label}」…"), true));
        cx.notify();
        spawn_bg(
            cx,
            move || {
                let secret = secrets::load(&conn.id).unwrap_or_default();
                mounts::mount(&spec, &conn, &secret, &settings)
            },
            move |this, res, cx| {
                this.mount_busy = false;
                match res {
                    Ok(target) => {
                        if let Some(m) = this.mounts.iter_mut().find(|m| m.id == spec_id) {
                            m.target = Some(target.clone());
                        }
                        let _ = mounts::save_mounts(&this.mounts);
                        this.selected_mount = Some(spec_id.clone());
                        this.status = Some((format!("「{label}」已挂载到 {target}"), true));
                        this.screen = Screen::Mounts;
                    }
                    Err(e) => {
                        this.status = Some((format!("挂载失败：{e}"), false));
                    }
                }
                cx.notify();
            },
        );
    }

    fn confirm_new_mount(&mut self, cx: &mut Context<Self>) {
        if self.mount_busy {
            return;
        }
        let Some(storage_id) = self.mount_storage.clone() else {
            self.set_status(false, "请先选择云存储", cx);
            return;
        };
        let Some(conn) = self.config.connection(&storage_id).cloned() else {
            self.set_status(false, "所选云存储不存在", cx);
            return;
        };
        let label = mounts::make_label(&conn.name, &self.mount_sub);
        let mac_path = self.mount_mac_path.read(cx).value().trim().to_string();
        let prefs = MountPrefs {
            read_only: self.mount_read_only,
            cache_mode: self.mount_cache,
            drive_type: self.mount_drive_type,
            win_drive: self.mount_win_drive.clone(),
            mac_path: if mac_path.is_empty() { None } else { Some(mac_path) },
        };
        let id = self
            .mount_edit_id
            .clone()
            .unwrap_or_else(mounts::new_id);
        let spec = mounts::MountSpec {
            id: id.clone(),
            storage_id: storage_id.clone(),
            path: self.mount_sub.clone(),
            label,
            prefs,
            target: None,
        };
        if let Some(existing) = self.mounts.iter_mut().find(|m| m.id == id) {
            existing.storage_id = spec.storage_id.clone();
            existing.path = spec.path.clone();
            existing.label = spec.label.clone();
            existing.prefs = spec.prefs.clone();
        } else {
            self.mounts.push(spec.clone());
        }
        if let Err(e) = mounts::save_mounts(&self.mounts) {
            self.set_status(false, e, cx);
            return;
        }
        self.mount_spec(spec, cx);
    }

    fn toggle_mount_running(&mut self, id: &str, cx: &mut Context<Self>) {
        if mounts::is_running(id) {
            let label = self
                .mounts
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.label.clone())
                .unwrap_or_default();
            match mounts::unmount(id, &label) {
                Ok(()) => {
                    self.status = Some((format!("正在卸载「{label}」"), true));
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
        if self.selected_mount.as_deref() == Some(id) {
            self.selected_mount = self.mounts.first().map(|m| m.id.clone());
        }
        self.status = Some(("已移除该挂载配置".into(), true));
        cx.notify();
    }

    // ───────────── 更新 ─────────────

    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.update = UpdateState::Checking;
        cx.notify();
        spawn_bg(
            cx,
            update::check,
            |this, res, cx| {
                this.update_busy = false;
                this.update = match res {
                    Ok(Some(info)) => UpdateState::Available(info),
                    Ok(None) => UpdateState::UpToDate,
                    Err(e) => UpdateState::Error(e),
                };
                cx.notify();
            },
        );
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

    // ───────────── 渲染：外壳 ─────────────

    fn subtitle(&self) -> &'static str {
        match self.screen {
            Screen::Mounts => "云存储挂载",
            Screen::MountNew => "创建挂载",
            Screen::Storages => "云存储连接",
            Screen::StorageNew => "新建云存储",
            Screen::Settings => "设置与更新",
        }
    }

    fn power(&self) -> (&'static str, u32) {
        match self.screen {
            Screen::Mounts | Screen::Storages => ("运行中", C_PRIMARY),
            Screen::MountNew | Screen::StorageNew => ("编辑中", C_ALUMINUM_DEEP),
            Screen::Settings => ("v0.1.0", C_PRIMARY),
        }
    }

    fn render_nameplate(&self) -> Div {
        let (power_text, power_color) = self.power();
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(C_ALUMINUM_DEEP))
            .bg(rgb(C_ALUMINUM))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(icon_tile("☁", true))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight(600.))
                                    .text_color(rgb(C_FG))
                                    .child("CLOUDFILE-1"),
                            )
                            .child(legend(self.subtitle(), C_MUTED)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(8.)).rounded(px(4.)).bg(rgb(power_color)))
                    .child(legend(power_text, C_MUTED)),
            )
    }

    fn render_nav(&self, cx: &mut Context<Self>) -> Div {
        let items = [
            (Screen::Storages, "▤ 云存储", "nav-storages"),
            (Screen::Mounts, "▣ 挂载", "nav-mounts"),
            (Screen::Settings, "⚙ 设置", "nav-settings"),
        ];
        let current = match self.screen {
            Screen::Mounts | Screen::MountNew => Some(Screen::Mounts),
            Screen::Storages | Screen::StorageNew => Some(Screen::Storages),
            Screen::Settings => Some(Screen::Settings),
        };
        let mut tabs = div().flex().flex_row().items_center().gap(px(8.));
        for (screen, label, id) in items {
            let selected = current == Some(screen);
            let (bg, border, fg, hover) = if selected {
                key_style(KeyTone::Seated, false)
            } else {
                key_style(KeyTone::Plastic, false)
            };
            let btn = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .h(px(36.))
                .w(px(112.))
                .rounded(px(6.))
                .bg(rgb(bg))
                .border_1()
                .border_color(rgb(if selected { C_PRIMARY } else { border }))
                .text_color(rgb(if selected { C_PRIMARY } else { fg }))
                .text_size(px(12.))
                .font_weight(FontWeight(600.))
                .cursor_pointer()
                .hover(move |s| s.bg(rgb(hover)))
                .child(label)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.goto(screen, cx);
                }));
            tabs = tabs.child(btn);
        }

        let rclone = self.engine.version.clone().unwrap_or_else(|| "未找到".into());
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mt(px(12.))
            .mb(px(12.))
            .child(tabs)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(12.))
                    .child(badge("引擎就绪", C_ACCENT, true))
                    .child(legend(format!("rclone {rclone}"), C_MUTED))
                    .child(legend(format!("v{}", update::CURRENT_VERSION), C_MUTED)),
            )
    }

    fn render_footer(&self) -> Div {
        let hint = if let Some((msg, ok)) = &self.status {
            let color = if *ok { C_ACCENT } else { C_DANGER };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .child(div().size(px(7.)).rounded(px(4.)).bg(rgb(color)))
                .child(div().text_size(px(12.)).text_color(rgb(color)).child(msg.clone()))
                .into_any_element()
        } else {
            let text = match self.screen {
                Screen::MountNew | Screen::Mounts => "先创建云存储，再选择其下的目录挂载",
                Screen::Storages | Screen::StorageNew => "密钥保存在系统钥匙串，不写入配置文件",
                Screen::Settings => "配置与密钥只保存在本机",
            };
            div()
                .text_size(px(12.))
                .text_color(rgb(C_MUTED))
                .child(text)
                .into_any_element()
        };
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mt(px(10.))
            .pt(px(8.))
            .border_t_1()
            .border_color(rgb(C_BORDER))
            .child(hint)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child(format!("硬件 {}-{} · 凭据存于系统钥匙串", std::env::consts::OS, std::env::consts::ARCH)),
            )
    }

    fn render_storage_form(&mut self, creating: bool, cx: &mut Context<Self>) -> Div {
        let protocol = self.storage_protocol;
        let title = if creating {
            "新建云存储".to_string()
        } else {
            let name = self.form.name.read(cx).value();
            if name.trim().is_empty() { "连接配置".to_string() } else { name }
        };

        let mut head = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .mb(px(10.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(icon_tile(protocol_glyph(protocol), true))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(legend("连接配置", C_MUTED))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight(500.))
                                    .child(title),
                            ),
                    ),
            );
        let proto_badge = match protocol {
            Protocol::S3 => "S3 · 固定桶",
            Protocol::Sftp => "SFTP",
            Protocol::WebDav => "WEBDAV",
        };
        head = head.child(badge(proto_badge, C_PRIMARY, true));

        let protocols = Protocol::ALL;
        let mut proto_row = div().flex().flex_row().gap(px(8.));
        for p in protocols {
            let selected = p == protocol;
            let btn = div()
                .id(SharedString::from(format!("proto-{}", p.badge())))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .flex_1()
                .h(px(36.))
                .rounded(px(6.))
                .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                .border_1()
                .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                .text_size(px(12.))
                .font_weight(FontWeight(600.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(C_PLASTIC_DEEP)))
                .child(format!("{} {}", protocol_glyph(p), p.label()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.storage_protocol = p;
                    cx.notify();
                }));
            proto_row = proto_row.child(btn);
        }

        let mut fields = div().flex().flex_col().gap(px(10.)).mt(px(12.));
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
                            .gap(px(12.))
                            .child(legend("路径风格寻址", C_MUTED))
                            .child({
                                let selected = self.form.s3_path_style;
                                let on = div()
                                    .id("s3-path-on")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(30.))
                                    .px(px(14.))
                                    .rounded(px(5.))
                                    .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                                    .border_1()
                                    .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                                    .text_size(px(12.))
                                    .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                                    .cursor_pointer()
                                    .child("开启")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.form.s3_path_style = true;
                                        cx.notify();
                                    }));
                                let off = div()
                                    .id("s3-path-off")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(30.))
                                    .px(px(14.))
                                    .rounded(px(5.))
                                    .bg(rgb(if selected { C_PLASTIC } else { C_PLASTIC_DEEP }))
                                    .border_1()
                                    .border_color(rgb(if !selected { C_PRIMARY } else { C_BORDER }))
                                    .text_size(px(12.))
                                    .text_color(rgb(if !selected { C_PRIMARY } else { C_FG }))
                                    .cursor_pointer()
                                    .child("关闭")
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.form.s3_path_style = false;
                                        cx.notify();
                                    }));
                                div().flex().flex_row().gap(px(6.)).child(on).child(off)
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(badge("系统钥匙串", C_ACCENT, true))
                            .child(badge("HTTPS", C_FG, false))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child("密钥只保存到系统钥匙串，配置文件中不出现。"),
                            ),
                    );
            }
            Protocol::Sftp => {
                let is_key = self.form.sftp_auth == SftpAuth::KeyFile;
                let mut auth_row = div().flex().flex_row().items_center().gap(px(8.));
                for (auth, label, id) in [
                    (SftpAuth::Password, "密码", "sftp-auth-pw"),
                    (SftpAuth::KeyFile, "私钥文件", "sftp-auth-key"),
                ] {
                    let selected = self.form.sftp_auth == auth;
                    auth_row = auth_row.child(
                        div()
                            .id(id)
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(30.))
                            .px(px(14.))
                            .rounded(px(5.))
                            .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                            .border_1()
                            .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                            .text_size(px(12.))
                            .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                            .cursor_pointer()
                            .child(label)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.form.sftp_auth = auth;
                                cx.notify();
                            })),
                    );
                }
                fields = fields
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(labeled("连接名称", &self.form.name))
                            .child(labeled("主机", &self.form.sftp_host)),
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
                            .gap(px(8.))
                            .child(legend("认证方式", C_MUTED))
                            .child(auth_row),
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

        let mut actions = div().flex().flex_row().items_center().justify_end().gap(px(8.));
        if creating {
            actions = actions.child(
                key("storage-cancel", "取消", KeyTone::Plastic, false)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.goto(Screen::Storages, cx))),
            );
        }
        let test_label = if self.storage_busy { "测试中…" } else { "测试连接" };
        actions = actions
            .child(
                key("storage-test", test_label, KeyTone::Plastic, false).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.test_current_storage(cx)),
                ),
            )
            .child(
                key(
                    "storage-save",
                    if creating { "保存云存储" } else { "保存" },
                    KeyTone::Run,
                    false,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.save_storage(creating, cx)
                })),
            );

        panel()
            .flex_1()
            .child(head)
            .child(legend("协议类型 · 后续可扩展", C_MUTED))
            .child(proto_row)
            .child(fields)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mt_auto()
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgb(C_BORDER))
                    .child(legend("密钥不会写入配置文件", C_MUTED))
                    .child(actions),
            )
    }

    // ───────────── 渲染：云存储页 ─────────────

    fn render_storages(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.editing_storage_id.is_none() {
            if let Some(first) = self.config.connections.first().cloned() {
                self.load_storage_into_form(&first.id, cx);
            }
        }
        let connections = self.config.connections.clone();
        let selected = self.selected_storage.clone();

        let mut rows: Vec<AnyElement> = Vec::new();
        for conn in &connections {
            let is_selected = selected.as_deref() == Some(conn.id.as_str());
            let id_click = conn.id.clone();
            let id_icon = conn.protocol;
            let row = div()
                .id(SharedString::from(format!("storage-{}", conn.id)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if is_selected { C_PRIMARY } else { C_BORDER }))
                .bg(rgb(if is_selected { C_PLASTIC } else { C_RAISED }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(C_PLASTIC)))
                .child(icon_tile(protocol_glyph(id_icon), is_selected))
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
                                        .font_weight(FontWeight(500.))
                                        .child(conn.name.clone()),
                                )
                                .child(badge(conn.protocol.badge(), C_FG, false)),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(C_MUTED))
                                .child(conn.summary()),
                        ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.load_storage_into_form(&id_click, cx);
                    this.status = None;
                    cx.notify();
                }));
            rows.push(row.into_any_element());
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .p(px(24.))
                    .text_color(rgb(C_MUTED))
                    .text_size(px(13.))
                    .child("还没有云存储")
                    .child("点击“新建云存储”添加 S3 / SFTP / WebDAV 连接")
                    .into_any_element(),
            );
        }

        let left = panel()
            .w(px(332.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mb(px(8.))
                    .child(legend(format!("已保存 · {}", connections.len()), C_MUTED))
                    .child(
                        key("storages-new-top", "＋ 新建", KeyTone::Plastic, true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.goto(Screen::StorageNew, cx)
                            }),
                        ),
                    ),
            )
            .child(
                key("storages-new", "＋ 新建云存储", KeyTone::Run, false)
                    .w_full()
                    .mb(px(10.))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.goto(Screen::StorageNew, cx)
                    })),
            )
            .child(div().flex().flex_col().gap(px(8.)).children(rows))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.))
                    .mt(px(12.))
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child("ⓘ 云存储只保存连接方式，不绑定挂载点。挂载时再选择它下面的目录。"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .mt_auto()
                    .pt(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(
                                key("storages-test", "测试连接", KeyTone::Plastic, false)
                                    .flex_1()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.test_current_storage(cx)
                                    })),
                            )
                            .child(
                                key("storages-use", "用此云存储创建挂载", KeyTone::Outline, false)
                                    .flex_1()
                                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                        let id = this.selected_storage.clone();
                                        if id.is_some() {
                                            this.start_mount(id, cx);
                                        } else {
                                            this.set_status(false, "请先选择一个云存储", cx);
                                        }
                                    })),
                            ),
                    )
                    .child(
                        key("storages-delete", "删除所选云存储", KeyTone::Stop, false)
                            .w_full()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.delete_selected_storage(cx)
                            })),
                    ),
            );

        let right = self.render_storage_form(false, cx);
        div()
            .flex()
            .flex_row()
            .gap(px(12.))
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn render_storage_new(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let protocol = self.storage_protocol;
        let protocols = Protocol::ALL;
        let mut cards = div().flex().flex_col().gap(px(8.));
        for p in protocols {
            let selected = p == protocol;
            let desc = match p {
                Protocol::S3 => "固定桶 · MinIO / Ceph / AWS S3 等",
                Protocol::Sftp => "SSH 文件协议 · 密码或私钥",
                Protocol::WebDav => "HTTP/HTTPS 地址 · 账号密码",
            };
            let card = div()
                .id(SharedString::from(format!("proto-card-{}", p.badge())))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(9.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                .bg(rgb(if selected { C_PLASTIC } else { C_RAISED }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(C_PLASTIC)))
                .child(icon_tile(protocol_glyph(p), selected))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight(500.))
                                .child(p.label()),
                        )
                        .child(div().text_size(px(11.)).text_color(rgb(C_MUTED)).child(desc)),
                )
                .child(if selected { "✓" } else { "" })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.storage_protocol = p;
                    cx.notify();
                }));
            cards = cards.child(card);
        }

        let left = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(332.))
            .child(
                panel().child(legend("协议类型 · 后续可扩展", C_MUTED)).child(
                    div().mt(px(8.)).child(cards),
                ),
            )
            .child(
                panel()
                    .flex_1()
                    .child(legend("凭据与安全", C_MUTED))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .mt(px(8.))
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child("✓ Access Key、Secret Key、密码与私钥口令只保存到系统钥匙串。")
                            .child("✓ 配置文件只记录名称、地址、桶名等非敏感信息。")
                            .child("✓ 保存后可随时在列表中测试连接或修改参数。"),
                    )
                    .child(
                        div()
                            .mt_auto()
                            .p(px(10.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(rgb(C_BORDER))
                            .bg(rgb(C_PLASTIC))
                            .child(legend("下一步", C_MUTED))
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child("保存后到“挂载”页创建挂载，选择这个云存储下的目录。"),
                            ),
                    ),
            );

        let right = self.render_storage_form(true, cx);
        div()
            .flex()
            .flex_row()
            .gap(px(12.))
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(right)
            .into_any_element()
    }

    // ───────────── 渲染：挂载页 ─────────────

    fn render_mounts(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let specs = self.mounts.clone();
        let running_count = specs.iter().filter(|m| mounts::is_running(&m.id)).count();
        let selected = self
            .selected_mount
            .clone()
            .or_else(|| specs.first().map(|m| m.id.clone()));

        let mut rows: Vec<AnyElement> = Vec::new();
        for spec in &specs {
            let running = mounts::is_running(&spec.id);
            let target = mounts::target_of(&spec.id)
                .or_else(|| spec.target.clone())
                .unwrap_or_else(|| "未挂载".to_string());
            let is_selected = selected.as_deref() == Some(spec.id.as_str());
            let conn = self.config.connection(&spec.storage_id);
            let storage_name = conn.map(|c| c.name.clone()).unwrap_or_else(|| "云存储已删除".into());
            let protocol = conn.map(|c| c.protocol).unwrap_or(Protocol::S3);
            let glyph = protocol_glyph(protocol);
            let proto_badge = protocol.badge();

            let path_label = if spec.path.is_empty() {
                "根目录".to_string()
            } else {
                format!("/{}", spec.path)
            };
            let source = format!("来源 {storage_name} › {path_label}");
            let target_text = if running {
                let kind = if cfg!(windows) {
                    spec.prefs.drive_type.label()
                } else {
                    "目录"
                };
                format!("{target} · {kind}")
            } else {
                "未挂载".to_string()
            };

            let select_id = spec.id.clone();
            let toggle_id = spec.id.clone();
            let edit_id = spec.id.clone();
            let toggle_label = if running { "■ 卸载" } else { "▶ 挂载" };
            let toggle_tone = if running { KeyTone::Stop } else { KeyTone::Plastic };

            let row = div()
                .id(SharedString::from(format!("mount-{}", spec.id)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if is_selected { C_PRIMARY } else { C_BORDER }))
                .bg(rgb(if is_selected { C_PLASTIC } else { C_RAISED }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(C_PLASTIC)))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.selected_mount = Some(select_id.clone());
                    cx.notify();
                }))
                .child(icon_tile(glyph, running))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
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
                                        .font_weight(FontWeight(500.))
                                        .child(spec.label.clone()),
                                )
                                .child(badge(proto_badge, C_FG, false))
                                .child(badge(
                                    if running { "已挂载" } else { "未挂载" },
                                    if running { C_ACCENT } else { C_MUTED },
                                    true,
                                )),
                        )
                        .child(div().text_size(px(12.)).text_color(rgb(C_MUTED)).child(source))
                        .child(
                            mono(target_text, if running { C_PRIMARY } else { C_MUTED }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            key(
                                SharedString::from(format!("toggle-{}", spec.id)),
                                toggle_label,
                                toggle_tone,
                                true,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.toggle_mount_running(&toggle_id, cx);
                            })),
                        )
                        .child(
                            key(
                                SharedString::from(format!("edit-{}", spec.id)),
                                "编辑",
                                KeyTone::Plastic,
                                true,
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.edit_mount(&edit_id, cx);
                            })),
                        ),
                );
            rows.push(row.into_any_element());
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .flex_1()
                    .p(px(24.))
                    .text_color(rgb(C_MUTED))
                    .text_size(px(13.))
                    .child("还没有挂载")
                    .child("先创建云存储，再选择其下的目录挂载")
                    .into_any_element(),
            );
        }

        let left = panel()
            .flex_1()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_end()
                    .justify_between()
                    .mb(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(icon_tile("▣", true))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(legend("挂载点", C_MUTED))
                                            .child(badge(
                                                format!("{running_count} 在线"),
                                                C_ACCENT,
                                                true,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(23.))
                                            .font_weight(FontWeight(500.))
                                            .child(format!(
                                                "已挂载 {running_count} / {}",
                                                specs.len()
                                            )),
                                    ),
                            ),
                    )
                    .child(
                        key("mounts-new", "＋ 创建挂载", KeyTone::Run, false).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.start_mount(None, cx)
                            }),
                        ),
                    ),
            )
            .child(div().flex().flex_col().gap(px(8.)).flex_1().children(rows))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.))
                    .pt(px(10.))
                    .child(badge(format!("本地盘 {}", specs.len()), C_MUTED, false))
                    .child(badge("自动恢复挂载 开", C_MUTED, false)),
            );

        // 右侧：所选挂载详情 + 最近事件
        let selected_spec = selected
            .as_deref()
            .and_then(|id| self.mounts.iter().find(|m| m.id == id))
            .cloned();

        let detail_body: AnyElement = if let Some(spec) = selected_spec {
            let running = mounts::is_running(&spec.id);
            let conn = self.config.connection(&spec.storage_id);
            let storage_name = conn.map(|c| c.name.clone()).unwrap_or_else(|| "已删除".into());
            let protocol = conn.map(|c| c.protocol).unwrap_or(Protocol::S3);
            let target = mounts::target_of(&spec.id)
                .or_else(|| spec.target.clone())
                .unwrap_or_else(|| "未挂载".into());
            let open_id = spec.id.clone();
            let edit_id = spec.id.clone();
            let del_id = spec.id.clone();
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(legend("所选挂载", C_MUTED))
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
                        .gap(px(8.))
                        .child(icon_tile(protocol_glyph(protocol), running))
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight(500.))
                                .child(spec.label.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(div().w(px(56.)).text_color(rgb(C_MUTED)).child("云存储"))
                                .child(storage_name),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(div().w(px(56.)).text_color(rgb(C_MUTED)).child("目录"))
                                .child(mono(
                                    if spec.path.is_empty() { "/".to_string() } else { format!("/{}", spec.path) },
                                    C_FG,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(div().w(px(56.)).text_color(rgb(C_MUTED)).child("挂载到"))
                                .child(mono(target.clone(), C_FG)),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .gap(px(8.))
                                .child(div().w(px(56.)).text_color(rgb(C_MUTED)).child("选项"))
                                .child(format!(
                                    "{} · 只读 {}",
                                    spec.prefs.cache_mode.label(),
                                    if spec.prefs.read_only { "开" } else { "关" }
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(8.))
                        .mt(px(4.))
                        .child(
                            key("detail-edit", "修改挂载", KeyTone::Plastic, false)
                                .flex_1()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.edit_mount(&edit_id, cx)
                                })),
                        )
                        .child(
                            key("detail-open", "打开", KeyTone::Plastic, false)
                                .flex_1()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    let t = mounts::target_of(&open_id)
                                        .or_else(|| this.mounts.iter().find(|m| m.id == open_id).and_then(|m| m.target.clone()));
                                    match t {
                                        Some(t) if mounts::is_running(&open_id) => {
                                            if let Err(e) = mounts::open_target(&t) {
                                                this.set_status(false, e, cx);
                                            }
                                        }
                                        _ => this.set_status(false, "该挂载尚未运行", cx),
                                    }
                                })),
                        ),
                )
                .child(
                    key("detail-remove", "移除挂载配置", KeyTone::Plastic, true)
                        .w_full()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.remove_mount(&del_id, cx)
                        })),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(rgb(C_MUTED))
                .child(legend("所选挂载", C_MUTED))
                .child("选择左侧的挂载查看详情。")
                .into_any_element()
        };

        let detail = panel().child(detail_body);

        let log_rows: Vec<AnyElement> = self
            .logs
            .iter()
            .rev()
            .take(8)
            .map(|e| {
                let color = match e.level.as_str() {
                    "ERROR" => C_DANGER,
                    "WARN" => 0xa86a00,
                    _ => C_FG,
                };
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(px(6.))
                    .child(mono(e.time.clone(), C_MUTED))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .child(legend(e.source.clone(), C_PRIMARY))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(color))
                                    .child(e.text.clone()),
                            ),
                    )
                    .into_any_element()
            })
            .collect();

        let events = panel()
            .flex_1()
            .mt(px(12.))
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
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .children(if log_rows.is_empty() {
                        vec![div()
                            .text_size(px(12.))
                            .text_color(rgb(C_MUTED))
                            .child("暂无事件")
                            .into_any_element()]
                    } else {
                        log_rows
                    }),
            );

        div()
            .flex()
            .flex_row()
            .gap(px(12.))
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(div().flex().flex_col().w(px(328.)).child(detail).child(events))
            .into_any_element()
    }

    // ───────────── 渲染：创建挂载页 ─────────────

    fn render_mount_new(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let connections = self.config.connections.clone();
        let selected_storage = self.mount_storage.clone();

        let mut storage_rows: Vec<AnyElement> = Vec::new();
        for conn in &connections {
            let is_selected = selected_storage.as_deref() == Some(conn.id.as_str());
            let id = conn.id.clone();
            let row = div()
                .id(SharedString::from(format!("m-storage-{}", conn.id)))
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(if is_selected { C_PRIMARY } else { C_BORDER }))
                .bg(rgb(if is_selected { C_PLASTIC } else { C_RAISED }))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(C_PLASTIC)))
                .child(icon_tile(protocol_glyph(conn.protocol), is_selected))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .flex_1()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight(500.))
                                .child(conn.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(C_MUTED))
                                .child(conn.summary()),
                        ),
                )
                .child(badge(conn.protocol.badge(), C_PRIMARY, false))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.mount_storage = Some(id.clone());
                    this.mount_sub.clear();
                    this.load_dirs(cx);
                }));
            storage_rows.push(row.into_any_element());
        }
        if storage_rows.is_empty() {
            storage_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child("还没有云存储，先创建一个连接。")
                    .child(
                        key("mount-new-go-storage", "去新建云存储", KeyTone::Run, false)
                            .w_full()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.goto(Screen::StorageNew, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }

        let left_top = panel()
            .child(legend("① 选择云存储", C_MUTED))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .mt(px(8.))
                    .children(storage_rows),
            );

        // 挂载点与选项
        let mut options = panel().child(legend("② 挂载点与选项", C_MUTED)).child(
            div()
                .flex()
                .flex_col()
                .gap(px(9.))
                .mt(px(8.)),
        );

        #[cfg(windows)]
        {
            let mut loc = div().flex().flex_col().gap(px(5.)).child(legend("挂载位置", C_MUTED));
            let mut loc_row = div().flex().flex_row().gap(px(6.));
            for (dt, label, id) in [
                (DriveType::Local, "本地盘", "drive-local"),
                (DriveType::Network, "网络驱动器", "drive-network"),
            ] {
                let selected = self.mount_drive_type == dt;
                loc_row = loc_row.child(
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .justify_center()
                        .flex_1()
                        .h(px(32.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                        .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                        .text_size(px(12.))
                        .font_weight(FontWeight(600.))
                        .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                        .cursor_pointer()
                        .child(label)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.mount_drive_type = dt;
                            cx.notify();
                        })),
                );
            }
            loc = loc.child(loc_row);
            options = options.child(loc);

            let planned = self
                .mount_win_drive
                .clone()
                .or_else(|| mounts::pick_drive(None))
                .unwrap_or_else(|| "无可用盘符".into());
            options = options.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(legend("盘符（点击切换）", C_MUTED))
                    .child(
                        div()
                            .id("drive-cycle")
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .h(px(34.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(C_BORDER))
                            .bg(rgb(C_PLASTIC_DEEP))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(C_PLASTIC)))
                            .child(mono(planned, C_FG))
                            .child(legend("自动分配", C_MUTED))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                let list = mounts::available_drives();
                                if list.is_empty() {
                                    return;
                                }
                                let cur = this
                                    .mount_win_drive
                                    .clone()
                                    .or_else(|| mounts::pick_drive(None));
                                let idx = cur
                                    .as_ref()
                                    .and_then(|c| list.iter().position(|d| d == c))
                                    .unwrap_or(0);
                                this.mount_win_drive = list.get((idx + 1) % list.len()).cloned();
                                cx.notify();
                            })),
                    ),
            );
        }

        #[cfg(not(windows))]
        {
            options = options.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .child(legend("挂载路径（留空自动创建）", C_MUTED))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .h(px(34.))
                            .px(px(10.))
                            .rounded(px(6.))
                            .border_1()
                            .border_color(rgb(C_BORDER))
                            .bg(rgb(C_PLASTIC_DEEP))
                            .child(self.mount_mac_path.clone()),
                    ),
            );
        }

        let mut cache_row = div().flex().flex_row().gap(px(6.));
        for mode in CacheMode::ALL {
            let selected = self.mount_cache == mode;
            cache_row = cache_row.child(
                div()
                    .id(SharedString::from(format!("cache-{}", mode.label())))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .h(px(32.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                    .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                    .text_size(px(12.))
                    .font_weight(FontWeight(600.))
                    .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                    .cursor_pointer()
                    .child(mode.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.mount_cache = mode;
                        cx.notify();
                    })),
            );
        }
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(legend("缓存模式", C_MUTED))
                .child(cache_row),
        );

        let mut ro_row = div().flex().flex_row().gap(px(6.));
        for (val, label, id) in [(false, "关闭", "ro-off"), (true, "开启", "ro-on")] {
            let selected = self.mount_read_only == val;
            ro_row = ro_row.child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .h(px(32.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(rgb(if selected { C_PRIMARY } else { C_BORDER }))
                    .bg(rgb(if selected { C_PLASTIC_DEEP } else { C_PLASTIC }))
                    .text_size(px(12.))
                    .font_weight(FontWeight(600.))
                    .text_color(rgb(if selected { C_PRIMARY } else { C_FG }))
                    .cursor_pointer()
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.mount_read_only = val;
                        cx.notify();
                    })),
            );
        }
        options = options.child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .child(legend("只读挂载", C_MUTED))
                .child(ro_row),
        );

        let left = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .w(px(340.))
            .child(left_top)
            .child(options.flex_1());

        // 右侧目录浏览
        let conn = selected_storage
            .as_ref()
            .and_then(|id| self.config.connection(id))
            .cloned();
        let current_root = self.mount_sub.clone();
        let storage_label = conn
            .as_ref()
            .map(|c| match &c.config {
                ProtocolConfig::S3(s3) => format!("{} › {}", c.name, s3.bucket),
                _ => c.name.clone(),
            })
            .unwrap_or_else(|| "请选择云存储".into());

        let crumb = if current_root.is_empty() {
            format!("固定桶 / 根目录")
        } else {
            format!("/{}", current_root)
        };

        let mut dir_children: Vec<AnyElement> = Vec::new();
        if self.mount_dirs_loading {
            dir_children.push(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .text_size(px(13.))
                    .text_color(rgb(C_MUTED))
                    .child("正在读取目录…")
                    .into_any_element(),
            );
        } else if let Some(err) = &self.mount_dirs_error {
            dir_children.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(14.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(C_DANGER))
                    .bg(rgb(C_DANGER_WASH))
                    .text_size(px(12.))
                    .text_color(rgb(C_DANGER))
                    .child("目录读取失败")
                    .child(err.clone())
                    .into_any_element(),
            );
        } else if self.mount_dirs.is_empty() {
            dir_children.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .flex_1()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .text_color(rgb(C_MUTED))
                    .child("此目录下没有子目录")
                    .child("可以直接挂载当前目录")
                    .into_any_element(),
            );
        } else {
            for dir in self.mount_dirs.clone() {
                let dir_click = dir.clone();
                let row = div()
                    .id(SharedString::from(format!("dir-{}", dir)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .px(px(12.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(C_BORDER))
                    .bg(rgb(C_RAISED))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(C_PLASTIC)))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(mono("▸", C_PRIMARY))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight(500.))
                                    .child(dir),
                            ),
                    )
                    .child(legend("进入 ›", C_MUTED))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let joined = rclone::join_remote(&[&this.mount_sub, &dir_click]);
                        this.mount_sub = joined;
                        this.load_dirs(cx);
                    }));
                dir_children.push(row.into_any_element());
            }
        }

        let selected_label = mounts::make_label(
            &conn.as_ref().map(|c| c.name.clone()).unwrap_or_default(),
            &self.mount_sub,
        );
        let default_target = if cfg!(windows) {
            let planned = self
                .mount_win_drive
                .clone()
                .or_else(|| mounts::pick_drive(None))
                .unwrap_or_else(|| "X:".into());
            format!("挂载到 {planned}")
        } else {
            let custom = self.mount_mac_path.read(cx).value().trim().to_string();
            let target = if custom.is_empty() {
                mounts::resolve_target(
                    &mounts::MountSpec {
                        id: String::new(),
                        storage_id: String::new(),
                        path: self.mount_sub.clone(),
                        label: selected_label.clone(),
                        prefs: MountPrefs::default(),
                        target: None,
                    },
                    &conn.clone().unwrap_or_else(|| {
                        Connection::new("", Protocol::S3, ProtocolConfig::S3(S3Config::default()))
                    }),
                    &self.config.settings,
                )
                .unwrap_or_else(|_| "默认路径".into())
            } else {
                custom
            };
            format!("挂载到 {}", target)
        };

        let right = panel()
            .flex_1()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mb(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(10.))
                            .child(icon_tile("▸", true))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(legend("③ 选择目录", C_MUTED))
                                    .child(
                                        div()
                                            .text_size(px(20.))
                                            .font_weight(FontWeight(500.))
                                            .child(storage_label),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(6.))
                            .child(
                                key("dir-up", "↑ 上一级", KeyTone::Plastic, true).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        let mut parts: Vec<String> = this
                                            .mount_sub
                                            .split('/')
                                            .filter(|s| !s.is_empty())
                                            .map(|s| s.to_string())
                                            .collect();
                                        parts.pop();
                                        this.mount_sub = parts.join("/");
                                        this.load_dirs(cx);
                                    }),
                                ),
                            )
                            .child(
                                key("dir-refresh", "刷新", KeyTone::Plastic, true).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.load_dirs(cx)),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(rgb(C_BORDER))
                    .bg(rgb(C_PLASTIC_DEEP))
                    .child(badge("固定桶", C_PRIMARY, false))
                    .child(mono(crumb, C_FG)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .flex_1()
                    .min_h(px(0.))
                    .mt(px(10.))
                    .children(dir_children),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mt(px(10.))
                    .pt(px(10.))
                    .border_t_1()
                    .border_color(rgb(C_BORDER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(legend("已选目录", C_MUTED))
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(mono(
                                        if self.mount_sub.is_empty() {
                                            "/".to_string()
                                        } else {
                                            format!("/{}", self.mount_sub)
                                        },
                                        C_FG,
                                    ))
                                    .child(badge(selected_label, C_PRIMARY, false)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(8.))
                            .child(
                                key("mount-cancel", "取消", KeyTone::Plastic, false).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        this.goto(Screen::Mounts, cx)
                                    }),
                                ),
                            )
                            .child(
                                key(
                                    "mount-confirm",
                                    if self.mount_busy {
                                        "挂载中…".to_string()
                                    } else {
                                        default_target
                                    },
                                    KeyTone::Run,
                                    false,
                                )
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.confirm_new_mount(cx)
                                })),
                            ),
                    ),
            );

        div()
            .flex()
            .flex_row()
            .gap(px(12.))
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(right)
            .into_any_element()
    }

    // ───────────── 渲染：设置页 ─────────────

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (update_badge, update_badge_color, notes, available) = match &self.update {
            UpdateState::Idle => (Some("尚未检查".to_string()), C_MUTED, None, None),
            UpdateState::Checking => (Some("检查中…".to_string()), C_PRIMARY, None, None),
            UpdateState::UpToDate => (Some("已是最新".to_string()), C_ACCENT, None, None),
            UpdateState::Available(info) => (
                Some(format!("有新版本 v{}", info.version)),
                C_ACCENT,
                Some(info.notes.clone()),
                Some(info.clone()),
            ),
            UpdateState::Downloading => (Some("下载中…".to_string()), C_PRIMARY, None, None),
            UpdateState::Ready(msg) => (Some(msg.clone()), C_ACCENT, None, None),
            UpdateState::Error(e) => (Some(format!("检查失败：{e}")), C_DANGER, None, None),
        };

        let mut update_head = div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(icon_tile("⟳", true))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(legend("在线升级", C_MUTED))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight(500.))
                                    .child(format!("当前 v{}", update::CURRENT_VERSION)),
                            ),
                    ),
            );
        if let Some(text) = update_badge {
            update_head = update_head.child(badge(text, update_badge_color, true));
        }

        let mut update_panel = panel()
            .child(update_head)
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(13.))
                    .text_color(rgb(C_MUTED))
                    .child("更新来自 GitHub Releases（yh4922/cloudfile）。下载完成后在退出时替换程序，下次启动生效。"),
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
                update_panel = update_panel.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .mt(px(8.))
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
        let mut update_actions = div().flex().flex_row().gap(px(8.)).mt(px(10.)).child(
            key(
                "update-check",
                if self.update_busy { "请稍候…" } else { "检查更新" },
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
        update_panel = update_panel.child(update_actions);

        // 默认值
        let settings = self.config.settings.clone();
        let setting_toggle = |label: &str,
                              on_label: &str,
                              off_label: &str,
                              on: bool,
                              id_prefix: &str,
                              cx: &mut Context<Self>,
                              set: fn(&mut Settings, bool)| {
            let _ = label;
            key(
                format!("{id_prefix}-on"),
                on_label.to_string(),
                if on { KeyTone::Seated } else { KeyTone::Plastic },
                false,
            )
            .flex_1()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                set(&mut this.config.settings, true);
                let _ = this.config.save();
                cx.notify();
            }));
            key(
                format!("{id_prefix}-off"),
                off_label.to_string(),
                if !on { KeyTone::Seated } else { KeyTone::Plastic },
                false,
            )
        };
        let _ = setting_toggle;

        let auto_check = settings.auto_check_update;
        let mut row_auto = div().flex().flex_col().gap(px(5.)).flex_1().child(legend("启动时检查更新", C_MUTED)).child(
            div()
                .flex()
                .flex_row()
                .gap(px(6.))
                .child(
                    key("auto-check-on", "开启", if auto_check { KeyTone::Seated } else { KeyTone::Plastic }, false)
                        .flex_1()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.config.settings.auto_check_update = true;
                            let _ = this.config.save();
                            cx.notify();
                        })),
                )
                .child(
                    key("auto-check-off", "关闭", if !auto_check { KeyTone::Seated } else { KeyTone::Plastic }, false)
                        .flex_1()
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.config.settings.auto_check_update = false;
                            let _ = this.config.save();
                            cx.notify();
                        })),
                ),
        );
        let _ = &mut row_auto;

        let mut cache_row = div().flex().flex_row().gap(px(6.));
        for mode in CacheMode::ALL {
            let selected = settings.default_cache == mode;
            cache_row = cache_row.child(
                key(
                    SharedString::from(format!("set-cache-{}", mode.label())),
                    mode.label(),
                    if selected { KeyTone::Seated } else { KeyTone::Plastic },
                    false,
                )
                .flex_1()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.config.settings.default_cache = mode;
                    let _ = this.config.save();
                    cx.notify();
                })),
            );
        }

        let ro = settings.default_read_only;
        let ro_row = div()
            .flex()
            .flex_row()
            .gap(px(6.))
            .child(
                key("set-ro-off", "关闭", if !ro { KeyTone::Seated } else { KeyTone::Plastic }, false)
                    .flex_1()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.config.settings.default_read_only = false;
                        let _ = this.config.save();
                        cx.notify();
                    })),
            )
            .child(
                key("set-ro-on", "开启", if ro { KeyTone::Seated } else { KeyTone::Plastic }, false)
                    .flex_1()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.config.settings.default_read_only = true;
                        let _ = this.config.save();
                        cx.notify();
                    })),
            );

        let mut dtype_row = div().flex().flex_row().gap(px(6.));
        for dt in [DriveType::Local, DriveType::Network] {
            let selected = settings.default_drive_type == dt;
            dtype_row = dtype_row.child(
                key(
                    SharedString::from(format!("set-drive-{}", dt.label())),
                    dt.label(),
                    if selected { KeyTone::Seated } else { KeyTone::Plastic },
                    false,
                )
                .flex_1()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.config.settings.default_drive_type = dt;
                    let _ = this.config.save();
                    cx.notify();
                })),
            );
        }

        let defaults_panel = panel()
            .flex_1()
            .mt(px(12.))
            .child(legend("挂载默认值", C_MUTED))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .mt(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(row_auto)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .flex_1()
                                    .child(legend("默认缓存模式", C_MUTED))
                                    .child(cache_row),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .flex_1()
                                    .child(legend("默认只读", C_MUTED))
                                    .child(ro_row),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(5.))
                                    .flex_1()
                                    .child(legend("Windows 驱动器类型", C_MUTED))
                                    .child(dtype_row),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.))
                            .child(labeled("macOS 挂载根目录", &self.mac_root_input))
                            .child(
                                key("set-mac-root-save", "保存", KeyTone::Plastic, false).on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| {
                                        let v = this.mac_root_input.read(cx).value().trim().to_string();
                                        this.config.settings.mac_root = if v.is_empty() { "~/CloudFile".into() } else { v };
                                        match this.config.save() {
                                            Ok(()) => this.status = Some(("已保存默认值".into(), true)),
                                            Err(e) => this.status = Some((e, false)),
                                        }
                                        cx.notify();
                                    }),
                                ),
                            ),
                    ),
            );

        // 右侧：启动 / 运行环境 / 关于
        let autostart_on = self.autostart;
        let startup_panel = panel()
            .child(legend("启动", C_MUTED))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .mt(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight(500.))
                                    .child("开机自启动"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(C_MUTED))
                                    .child("登录系统后自动启动 CloudFile 并恢复挂载"),
                            ),
                    )
                    .child(
                        toggle_switch("autostart-toggle", autostart_on).on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                let next = !this.autostart;
                                match autostart::set_enabled(next) {
                                    Ok(()) => {
                                        this.autostart = next;
                                        let msg = if next { "已开启开机自启动" } else { "已关闭开机自启动" };
                                        this.status = Some((msg.into(), true));
                                    }
                                    Err(e) => {
                                        this.status = Some((e, false));
                                    }
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mt(px(8.))
                    .child(legend("当前状态", C_MUTED))
                    .child(badge(
                        if autostart_on { "已开启" } else { "已关闭" },
                        if autostart_on { C_ACCENT } else { C_MUTED },
                        true,
                    )),
            );

        let fuse_label = if cfg!(target_os = "macos") {
            if self.engine.fuse_t { "1.2.9" } else { "未安装" }
        } else {
            "仅 macOS"
        };
        let winfsp_label = if cfg!(windows) {
            if self.engine.winfsp { "已安装" } else { "未安装" }
        } else {
            "仅 Windows"
        };
        let env_rows = [
            ("rclone 引擎", self.engine.version.clone().unwrap_or_else(|| "未找到".into()), self.engine.version.is_some()),
            ("WinFsp 驱动", winfsp_label.to_string(), self.engine.winfsp),
            ("macOS FUSE-T", fuse_label.to_string(), self.engine.fuse_t),
            ("凭据存储", "系统钥匙串".to_string(), true),
        ];
        let mut env_list = div().flex().flex_col().gap(px(8.)).mt(px(8.));
        for (label, value, live) in env_rows {
            env_list = env_list.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_1().text_size(px(13.)).child(label))
                    .child(badge(
                        value,
                        if live { C_ACCENT } else { 0xa86a00 },
                        live,
                    )),
            );
        }
        let env_panel = panel().mt(px(12.)).child(legend("运行环境", C_MUTED)).child(env_list);

        let about_panel = panel()
            .mt(px(12.))
            .child(legend("关于", C_MUTED))
            .child(
                div()
                    .mt(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(C_MUTED))
                    .child("CloudFile 把 S3 兼容存储（固定桶）、SFTP 与 WebDAV 挂载为 Windows 驱动器或 macOS 目录。"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .font_family(mono_font())
                    .text_size(px(11.))
                    .text_color(rgb(C_FG))
                    .child("github.com/yh4922/cloudfile"),
            );

        let left = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .flex_1()
            .min_w(px(0.))
            .child(update_panel)
            .child(defaults_panel);
        let right = div()
            .flex()
            .flex_col()
            .w(px(328.))
            .child(startup_panel)
            .child(env_panel)
            .child(about_panel);

        div()
            .flex()
            .flex_row()
            .gap(px(12.))
            .flex_1()
            .min_h(px(0.))
            .child(left)
            .child(right)
            .into_any_element()
    }
}

impl Render for AppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content: AnyElement = match self.screen {
            Screen::Mounts => self.render_mounts(cx),
            Screen::MountNew => self.render_mount_new(cx),
            Screen::Storages => self.render_storages(cx),
            Screen::StorageNew => self.render_storage_new(cx),
            Screen::Settings => self.render_settings(cx),
        };

        div()
            .size_full()
            .bg(rgb(C_SURFACE))
            .text_color(rgb(C_FG))
            .font_family(ui_font())
            .text_size(px(14.))
            .flex()
            .flex_col()
            .px(px(26.))
            .pt(px(12.))
            .pb(px(12.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .mb(px(8.))
                    .child(legend("HARDWARE TACTILE", C_MUTED))
                    .child(legend(format!("CloudFile · {}", self.subtitle()), C_MUTED)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .bg(rgb(C_PLASTIC))
                    .border_1()
                    .border_color(rgb(C_BORDER))
                    .rounded(px(20.))
                    .px(px(22.))
                    .pt(px(14.))
                    .pb(px(10.))
                    .child(self.render_nameplate())
                    .child(self.render_nav(cx))
                    .child(content)
                    .child(self.render_footer()),
            )
    }
}
