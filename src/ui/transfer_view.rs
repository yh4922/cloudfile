//! 独立的文件上传进度窗口：汇集所有挂载的后台上传任务，支持暂停/继续与取消。

use crate::config::AppConfig;
use crate::transfers::{self, TransferItem, TransferSnapshot, TransferStatus};
use crate::{logbus, mounts, rclone, secrets};
use gpui::{
    div, prelude::*, px, rgb, svg, AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement,
    Render, SharedString, Stateful, Window,
};
use std::time::Duration;

const C_SURFACE: u32 = 0xf5f6f8;
const C_FG: u32 = 0x161c28;
const C_RAISED: u32 = 0xffffff;
const C_MUTED: u32 = 0x6b7385;
const C_ACCENT: u32 = 0x0e7c61;
const C_ACCENT_WASH: u32 = 0xe8f6f1;
const C_ACCENT_BORDER: u32 = 0xb9dccf;
const C_DANGER: u32 = 0xc9362b;
const C_DANGER_WASH: u32 = 0xfdecea;
const C_DANGER_BORDER: u32 = 0xf0c6c2;
const C_BORDER: u32 = 0xe4e8ef;
const C_CONTROL: u32 = 0xd6dde8;
const C_PRIMARY: u32 = 0x2563eb;
const C_PRIMARY_WASH: u32 = 0xeef4ff;
const C_PLASTIC: u32 = 0xf7f8fa;
const C_PLASTIC_DEEP: u32 = 0xeef1f6;

fn icon(name: &'static str, size: f32, color: u32) -> gpui::Svg {
    svg()
        .path(SharedString::from(format!("lucide/{name}.svg")))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn button(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    tone: &'static str,
) -> Stateful<Div> {
    let (bg, border, fg) = match tone {
        "primary" => (C_PRIMARY, 0x1d4ed8, 0xffffff),
        "danger" => (C_RAISED, C_DANGER_BORDER, C_DANGER),
        "ghost" => (C_RAISED, C_RAISED, C_MUTED),
        _ => (C_RAISED, C_CONTROL, C_FG),
    };
    let label: SharedString = label.into().into();
    div()
        .id(id.into())
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px(px(10.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(12.))
        .font_weight(FontWeight(600.))
        .cursor_pointer()
        .hover(move |s| {
            s.bg(rgb(if tone == "primary" {
                0x3b76f6
            } else {
                C_PLASTIC
            }))
        })
        .child(label)
}

fn badge(text: impl Into<String>, fg: u32, bg: u32, border: u32) -> Div {
    let text: SharedString = text.into().into();
    div()
        .flex()
        .items_center()
        .h(px(22.))
        .px(px(7.))
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(11.))
        .font_weight(FontWeight(600.))
        .child(text)
}

/// 成功 / 取消的任务在列表中短暂停留后自动清理
const AUTO_CLEAN_GRACE: Duration = Duration::from_millis(1200);

pub struct TransferView {
    snapshot: TransferSnapshot,
}

impl TransferView {
    pub fn new(window: &Window, cx: &mut Context<Self>) -> Self {
        let snapshot = transfers::snapshot();
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            transfers::tick_auto_cleanup(AUTO_CLEAN_GRACE);
            let snap = transfers::snapshot();
            let close = snap.items.is_empty();
            let alive = this
                .update_in(cx, |this, window, cx| {
                    if this.snapshot.version != snap.version {
                        this.snapshot = snap;
                        cx.notify();
                    }
                    if close {
                        window.remove_window();
                    }
                })
                .is_ok();
            if !alive {
                break;
            }
        })
        .detach();
        Self { snapshot }
    }

    fn toggle_pause(&mut self, item: &TransferItem, cx: &mut Context<Self>) {
        if !item.is_active() {
            return;
        }
        let paused = !item.paused;
        let mount_id = item.mount_id.clone();
        let file = item.file.clone();
        let label = item.mount.clone();
        transfers::set_mount_paused(&mount_id, paused);
        self.snapshot = transfers::snapshot();
        cx.notify();
        if paused {
            // 暂停：通过 rclone RC 把该挂载的带宽压到极低，上传基本停止
            std::thread::spawn(move || {
                if let Err(e) = mounts::set_paused(&mount_id, true) {
                    logbus::push(&label, "WARN", format!("暂停：{e}"));
                }
                let _ = file;
            });
        } else {
            // 继续：rclone 在限速等待期间无法在线解除限速，改为快速重新挂载，
            // 本地缓存里的完整文件会由 rclone 继续上传。
            std::thread::spawn(move || {
                logbus::push(&label, "INFO", "正在继续上传…");
                let _ = mounts::stop_process_only(&mount_id);
                std::thread::sleep(Duration::from_millis(900));
                let cfg = AppConfig::load();
                let specs = mounts::load_mounts();
                if let Some(spec) = specs.iter().find(|m| m.id == mount_id) {
                    if let Some(conn) = cfg.connection(&spec.storage_id) {
                        let secret = secrets::load(&conn.id).unwrap_or_default();
                        if let Err(e) = mounts::mount(spec, conn, &secret, &cfg.settings) {
                            logbus::push(&label, "ERROR", format!("继续上传失败：{e}"));
                        }
                    }
                }
            });
        }
    }

    fn cancel(&mut self, item: &TransferItem, cx: &mut Context<Self>) {
        if !item.is_active() {
            return;
        }
        let mount_id = item.mount_id.clone();
        let file = item.file.clone();
        let label = item.mount.clone();
        transfers::mark_cancelled(&mount_id, &file);
        self.snapshot = transfers::snapshot();
        cx.notify();
        std::thread::spawn(move || {
            let cfg = AppConfig::load();
            let specs = mounts::load_mounts();
            if let Some(spec) = specs.iter().find(|m| m.id == mount_id) {
                // 1) 从挂载盘删除文件：让 rclone 取消尚未完成的上传
                let target = mounts::target_of(&mount_id).or_else(|| spec.target.clone());
                if let Some(target) = target {
                    let sep = if cfg!(windows) { "\\" } else { "/" };
                    let local = format!(
                        "{}{}{}",
                        target.trim_end_matches(['\\', '/']),
                        sep,
                        file.replace('/', sep)
                    );
                    // Windows 上 Rust 的 remove_file 对 WinFsp 虚拟文件可能只返回成功但未真正删除，
                    // 这里用 cmd del 强制删除，确保 rclone 收到删除并取消上传。
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        let mut cmd = std::process::Command::new("cmd");
                        cmd.args(["/C", "del", "/F", "/Q", &local])
                            .stdout(std::process::Stdio::null())
                            .stderr(std::process::Stdio::null())
                            .creation_flags(crate::rclone::CREATE_NO_WINDOW);
                        let _ = cmd.status();
                    }
                    #[cfg(not(windows))]
                    {
                        let _ = std::fs::remove_file(&local);
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
                // 2) 再删除远端可能已经生成的部分文件 / 已上传文件（重试几次，忽略不存在）
                if let Some(conn) = cfg.connection(&spec.storage_id) {
                    let secret = secrets::load(&conn.id).unwrap_or_default();
                    let base = spec.path.trim_end_matches('/');
                    let sub = if base.is_empty() {
                        file.clone()
                    } else {
                        format!("{base}/{file}")
                    };
                    let mut last_err = String::new();
                    for _ in 0..8 {
                        match rclone::delete_file(conn, &secret, &sub) {
                            Ok(()) => {
                                last_err.clear();
                                break;
                            }
                            Err(e) => {
                                last_err = e;
                                std::thread::sleep(Duration::from_millis(400));
                            }
                        }
                    }
                    if !last_err.is_empty() {
                        logbus::push(
                            &label,
                            "WARN",
                            format!("取消上传时删除远端文件失败：{last_err}"),
                        );
                    }
                }
            }
            logbus::push(&label, "INFO", format!("已取消上传：{file}"));
        });
    }

    fn fraction(snapshot: &TransferSnapshot) -> f32 {
        let agg = &snapshot.aggregate;
        if let Some(p) = agg.percent {
            (p / 100.0).clamp(0.0, 1.0)
        } else if agg.total_bytes > 0 {
            (agg.done_bytes as f32 / agg.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn render_row(&self, item: &TransferItem, cx: &mut Context<Self>) -> AnyElement {
        let (fg, bg, border, status_text, icon_name) = match item.status {
            TransferStatus::Queued => {
                if item.paused {
                    (C_MUTED, C_PLASTIC, C_BORDER, "已暂停".to_string(), "pause")
                } else if item.error.is_some() {
                    (
                        0x9a5b00,
                        0xfff4e0,
                        0xf0d9b0,
                        "等待重试".to_string(),
                        "rotate-cw",
                    )
                } else {
                    (
                        C_MUTED,
                        C_PLASTIC,
                        C_BORDER,
                        "等待上传".to_string(),
                        "arrow-up",
                    )
                }
            }
            TransferStatus::Uploading => {
                if item.paused {
                    (C_MUTED, C_PLASTIC, C_BORDER, "已暂停".to_string(), "pause")
                } else if let Some(p) = item.percent {
                    (
                        C_PRIMARY,
                        C_PRIMARY_WASH,
                        0xc7d8fb,
                        format!("上传中 {p:.0}%"),
                        "arrow-up",
                    )
                } else {
                    (
                        C_PRIMARY,
                        C_PRIMARY_WASH,
                        0xc7d8fb,
                        "上传中".to_string(),
                        "arrow-up",
                    )
                }
            }
            TransferStatus::Completed => (
                C_ACCENT,
                C_ACCENT_WASH,
                C_ACCENT_BORDER,
                "上传完成".to_string(),
                "check",
            ),
            TransferStatus::Failed => (
                C_DANGER,
                C_DANGER_WASH,
                C_DANGER_BORDER,
                "上传失败".to_string(),
                "circle-alert",
            ),
            TransferStatus::Cancelled => (C_MUTED, C_PLASTIC, C_BORDER, "已取消".to_string(), "x"),
        };
        let active = item.is_active();
        let frac = if let Some(p) = item.percent {
            (p / 100.0).clamp(0.0, 1.0)
        } else if item.total_bytes > 0 {
            (item.done_bytes as f32 / item.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut detail = item.mount.clone();
        if active {
            if item.total_bytes > 0 {
                detail.push_str(&format!(
                    " · {} / {}",
                    transfers::format_bytes(item.done_bytes),
                    transfers::format_bytes(item.total_bytes)
                ));
            }
            if !item.speed.is_empty() && !item.paused {
                detail.push_str(&format!(" · {}", item.speed));
            }
            if !item.eta.is_empty() && item.eta != "-" && !item.paused {
                detail.push_str(&format!(" · 剩余 {}", item.eta));
            }
            if let Some(note) = &item.error {
                detail.push_str(&format!(" · {note}"));
            }
        } else if item.status == TransferStatus::Completed && item.total_bytes > 0 {
            detail.push_str(&format!(
                " · 已上传 {}",
                transfers::format_bytes(item.total_bytes)
            ));
        } else if item.status == TransferStatus::Failed {
            if let Some(err) = &item.error {
                detail.push_str(&format!(" · {err}"));
            }
        }

        let pause_label = if item.paused { "继续" } else { "暂停" };
        let mut actions = div().flex().flex_row().items_center().gap(px(6.));
        if active {
            actions = actions
                .child(
                    button(
                        SharedString::from(format!("pause-{}", item.id)),
                        pause_label,
                        if item.paused { "primary" } else { "normal" },
                    )
                    .on_click(cx.listener({
                        let item = item.clone();
                        move |this, _: &ClickEvent, _, cx| this.toggle_pause(&item, cx)
                    })),
                )
                .child(
                    button(
                        SharedString::from(format!("cancel-{}", item.id)),
                        "取消",
                        "danger",
                    )
                    .on_click(cx.listener({
                        let item = item.clone();
                        move |this, _: &ClickEvent, _, cx| this.cancel(&item, cx)
                    })),
                );
        }

        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(9.))
            .p(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(C_BORDER))
            .bg(rgb(C_RAISED))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_none()
                    .size(px(30.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgb(border))
                    .bg(rgb(bg))
                    .child(icon(icon_name, 15., fg)),
            )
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
                            .gap(px(7.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight(600.))
                                    .text_color(rgb(C_FG))
                                    .child(item.file.clone()),
                            )
                            .child(badge(status_text, fg, bg, border)),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child(detail),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .w_full()
                            .h(px(5.))
                            .rounded(px(3.))
                            .bg(rgb(C_PLASTIC_DEEP))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(if active {
                                        frac.max(0.02)
                                    } else if item.status == TransferStatus::Completed {
                                        1.0
                                    } else {
                                        0.0
                                    }))
                                    .rounded(px(3.))
                                    .bg(rgb(match item.status {
                                        TransferStatus::Completed => C_ACCENT,
                                        TransferStatus::Failed => C_DANGER,
                                        _ => C_PRIMARY,
                                    })),
                            ),
                    ),
            )
            .child(actions)
            .into_any_element()
    }

    fn render_body(&self, cx: &mut Context<Self>) -> AnyElement {
        let snap = &self.snapshot;
        let active = snap.active;
        let agg = &snap.aggregate;
        let frac = Self::fraction(snap);
        let failed = snap
            .items
            .iter()
            .filter(|i| i.status == TransferStatus::Failed)
            .count();
        let has_failed = failed > 0;

        let mut content = div().flex().flex_col().gap(px(10.)).flex_1().min_h(px(0.));

        // 汇总栏
        let (summary_title, summary_detail, pct_text) = if active > 0 {
            let mut detail = if agg.total_bytes > 0 {
                format!(
                    "{} / {}",
                    transfers::format_bytes(agg.done_bytes),
                    transfers::format_bytes(agg.total_bytes)
                )
            } else {
                "文件已写入本地缓存，等待开始上传".to_string()
            };
            if !agg.speed.is_empty() && agg.total_bytes > 0 {
                detail.push_str(&format!(" · {}", agg.speed));
                if !agg.eta.is_empty() && agg.eta != "-" {
                    detail.push_str(&format!(" · 剩余 {}", agg.eta));
                }
            }
            (
                format!("正在上传 {active} 个文件"),
                detail,
                if agg.total_bytes > 0 {
                    format!("{:.0}%", frac * 100.0)
                } else {
                    "等待".to_string()
                },
            )
        } else if failed > 0 {
            (
                format!("有 {failed} 个文件上传失败"),
                "请查看下方失败原因，清除失败任务后窗口会自动关闭".to_string(),
                String::new(),
            )
        } else if snap.items.is_empty() {
            ("暂无上传任务".to_string(), String::new(), String::new())
        } else {
            (
                "上传完成".to_string(),
                "任务即将自动清理，窗口会自动关闭".to_string(),
                String::new(),
            )
        };

        let (summary_icon, summary_fg, summary_bg, summary_border) = if active > 0 {
            ("arrow-up-down", C_PRIMARY, C_PRIMARY_WASH, 0xc7d8fb)
        } else if failed > 0 {
            ("circle-alert", C_DANGER, C_DANGER_WASH, C_DANGER_BORDER)
        } else {
            ("check", C_ACCENT, C_ACCENT_WASH, C_ACCENT_BORDER)
        };

        let mut summary = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(12.))
            .rounded(px(11.))
            .border_1()
            .border_color(rgb(C_BORDER))
            .bg(rgb(C_RAISED))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .size(px(30.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(rgb(summary_border))
                            .bg(rgb(summary_bg))
                            .child(icon(summary_icon, 15., summary_fg)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .flex_1()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight(600.))
                                    .text_color(rgb(C_FG))
                                    .child(summary_title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(C_MUTED))
                                    .child(summary_detail),
                            ),
                    )
                    .children(
                        (active > 0).then(|| badge(pct_text, C_PRIMARY, C_PRIMARY_WASH, 0xc7d8fb)),
                    ),
            );
        if active > 0 {
            summary = summary.child(
                div()
                    .flex()
                    .flex_row()
                    .w_full()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(rgb(C_PLASTIC_DEEP))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(frac.max(0.02)))
                            .rounded(px(3.))
                            .bg(rgb(C_PRIMARY)),
                    ),
            );
        }
        content = content.child(summary);

        // 任务列表
        let rows: Vec<AnyElement> = snap
            .items
            .iter()
            .map(|item| self.render_row(item, cx))
            .collect();
        if rows.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .py(px(36.))
                    .text_color(rgb(C_MUTED))
                    .text_size(px(11.))
                    .child(icon("arrow-up-down", 24., C_MUTED))
                    .child("通过任意挂载盘复制或保存文件时，上传进度会显示在这里。"),
            );
        } else {
            content = content.child(
                div()
                    .id("transfer-list")
                    .flex()
                    .flex_col()
                    .gap(px(7.))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .children(rows),
            );
        }

        let mut footer = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .flex_none()
            .pt(px(2.))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(rgb(C_MUTED))
                    .child("取消会删除云端文件；成功或取消后自动清理，全部清理后窗口自动关闭。"),
            )
            .child(div().flex_1());
        if has_failed {
            footer = footer.child(
                button("transfer-clear-failed", "清除失败", "normal").on_click(cx.listener(
                    |this, _: &ClickEvent, window, cx| {
                        transfers::clear_finished();
                        this.snapshot = transfers::snapshot();
                        if this.snapshot.items.is_empty() {
                            window.remove_window();
                        } else {
                            cx.notify();
                        }
                    },
                )),
            );
        }
        content = content.child(footer);

        content.into_any_element()
    }
}

impl Render for TransferView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 任务栏进度：进行中显示进度，暂停时黄条，完成后清除
        let snap = &self.snapshot;
        let any_paused = snap.items.iter().any(|i| i.is_active() && i.paused);
        let (state, completed, total) = if snap.active > 0 {
            let total = snap.aggregate.total_bytes;
            let done = if total > 0 {
                snap.aggregate.done_bytes.min(total)
            } else {
                0
            };
            if any_paused {
                (crate::taskbar::TaskbarState::Paused, done, total)
            } else if total > 0 {
                (crate::taskbar::TaskbarState::Normal, done, total)
            } else {
                (crate::taskbar::TaskbarState::Indeterminate, 0, 0)
            }
        } else {
            (crate::taskbar::TaskbarState::None, 0, 0)
        };
        crate::taskbar::set_progress(window, completed, total, state);
        let body = self.render_body(cx);
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(C_SURFACE))
            .text_color(rgb(C_FG))
            .text_size(px(12.))
            .px(px(16.))
            .py(px(12.))
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight(600.))
                            .text_color(rgb(C_FG))
                            .child("文件上传"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(C_MUTED))
                            .child("CloudFile · 后台上传进度"),
                    ),
            )
            .child(div().flex().flex_col().flex_1().min_h(px(0.)).child(body))
    }
}
