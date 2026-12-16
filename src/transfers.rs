//! 传输监控：解析 rclone mount 的日志，跟踪 VFS 缓存后台上传（所有协议共用）。
//!
//! rclone 在 Full / Minimal 缓存模式下把文件写入本地缓存后立刻返回成功，
//! 随后在后台异步上传到远端。这里把 `vfs cache: queuing for upload` /
//! `Copied (new)` / `upload succeeded / failed` 以及 `--stats-one-line`
//! 的进度行转成可见的传输列表，并支持按挂载暂停/取消。

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

const MAX_ITEMS: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransferStatus {
    Queued,
    Uploading,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct TransferItem {
    pub id: u64,
    /// 所属挂载 id（用于暂停/取消）
    pub mount_id: String,
    /// 所属挂载显示名称
    pub mount: String,
    pub file: String,
    pub status: TransferStatus,
    /// 是否处于暂停（该挂载的全部上传被限速暂停）
    pub paused: bool,
    pub percent: Option<f32>,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub speed: String,
    pub eta: String,
    pub error: Option<String>,
}

impl TransferItem {
    pub fn is_active(&self) -> bool {
        matches!(
            self.status,
            TransferStatus::Queued | TransferStatus::Uploading
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aggregate {
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub percent: Option<f32>,
    pub speed: String,
    pub eta: String,
}

impl Aggregate {
    pub fn is_active(&self) -> bool {
        self.total_bytes > 0
            || !self.speed.is_empty() && self.speed != "0 B/s" && self.done_bytes > 0
    }
}

#[derive(Clone, Debug)]
pub struct TransferSnapshot {
    /// 最新的在前。
    pub items: Vec<TransferItem>,
    /// 等待上传 + 上传中的数量。
    pub active: usize,
    pub aggregate: Aggregate,
    pub version: u64,
}

struct State {
    items: VecDeque<TransferItem>,
    aggregate: Aggregate,
    next_id: u64,
    version: u64,
}

impl State {
    fn new() -> Self {
        Self {
            items: VecDeque::new(),
            aggregate: Aggregate::default(),
            next_id: 1,
            version: 1,
        }
    }

    fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    fn active_count(&self) -> usize {
        self.items.iter().filter(|i| i.is_active()).count()
    }

    fn active_ids(&self) -> Vec<u64> {
        self.items
            .iter()
            .filter(|i| i.is_active())
            .map(|i| i.id)
            .collect()
    }

    fn trim(&mut self) {
        while self.items.len() > MAX_ITEMS {
            // 优先丢弃最早的已结束记录
            if let Some(pos) = self.items.iter().position(|i| {
                matches!(
                    i.status,
                    TransferStatus::Completed | TransferStatus::Failed | TransferStatus::Cancelled
                )
            }) {
                self.items.remove(pos);
            } else {
                self.items.pop_front();
            }
        }
    }

    fn find_active_mut(&mut self, mount_id: &str, file: &str) -> Option<&mut TransferItem> {
        self.items
            .iter_mut()
            .rev()
            .find(|i| i.mount_id == mount_id && i.file == file && i.is_active())
    }

    fn apply_line(&mut self, mount_id: &str, mount_label: &str, raw: &str) {
        let Some((level, msg)) = split_log_line(raw) else {
            return;
        };

        if level == "NOTICE" {
            if let Some(agg) = parse_stats(&msg) {
                self.apply_stats(agg);
            }
            return;
        }

        // 文件级事件
        if let Some(idx) = msg.find("vfs cache: queuing for upload") {
            let file = trim_file_prefix(&msg[..idx]);
            if file.is_empty() {
                return;
            }
            // 同一文件重复排队时重置已有条目
            if let Some(existing) = self.find_active_mut(mount_id, &file) {
                existing.status = TransferStatus::Queued;
                existing.paused = false;
                existing.percent = None;
                existing.done_bytes = 0;
                existing.total_bytes = 0;
                existing.error = None;
            } else {
                let id = self.next_id;
                self.next_id += 1;
                let mount_paused = self
                    .items
                    .iter()
                    .any(|i| i.mount_id == mount_id && i.paused && i.is_active());
                self.items.push_back(TransferItem {
                    id,
                    mount_id: mount_id.to_string(),
                    mount: mount_label.to_string(),
                    file,
                    status: TransferStatus::Queued,
                    paused: mount_paused,
                    percent: None,
                    done_bytes: 0,
                    total_bytes: 0,
                    speed: String::new(),
                    eta: String::new(),
                    error: None,
                });
                self.trim();
            }
            // 新一轮传输开始，清空上一轮残留的聚合进度
            if self.items.iter().all(|i| {
                !matches!(i.status, TransferStatus::Uploading)
                    && i.id != self.next_id.saturating_sub(1)
            }) {
                self.aggregate = Aggregate::default();
            }
            self.bump();
            return;
        }

        if msg.contains("vfs cache: upload succeeded") {
            let file = msg
                .split("vfs cache: upload succeeded")
                .next()
                .map(trim_file_prefix)
                .unwrap_or_default();
            let agg_total = self.aggregate.total_bytes;
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Completed;
                item.paused = false;
                item.percent = Some(100.0);
                if item.total_bytes == 0 {
                    item.total_bytes = agg_total;
                }
                item.done_bytes = item.total_bytes.max(item.done_bytes);
                item.error = None;
            }
            if self.active_count() == 0 {
                self.aggregate = Aggregate::default();
            }
            self.bump();
            return;
        }

        if let Some(idx) = msg.find("Copied (") {
            let file = trim_file_prefix(&msg[..idx]);
            let agg_total = self.aggregate.total_bytes;
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Completed;
                item.paused = false;
                item.percent = Some(100.0);
                if item.total_bytes == 0 && agg_total > 0 {
                    item.total_bytes = agg_total;
                    item.done_bytes = agg_total;
                }
                item.done_bytes = item.total_bytes.max(item.done_bytes);
                item.error = None;
            }
            if self.active_count() == 0 {
                self.aggregate = Aggregate::default();
            }
            self.bump();
            return;
        }

        if msg.contains("upload canceled") || msg.contains("upload cancelled") {
            let file = msg
                .split(':')
                .next()
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if let Some(item) = self
                .items
                .iter_mut()
                .rev()
                .find(|i| i.mount_id == mount_id && i.file == file && i.is_active())
            {
                item.status = TransferStatus::Cancelled;
                item.paused = false;
                item.speed.clear();
                item.eta.clear();
            }
            if self.active_count() == 0 {
                self.aggregate = Aggregate::default();
            }
            self.bump();
            return;
        }

        if msg.contains("vfs cache: upload failed")
            || msg.contains("Failed to copy")
            || msg.contains("vfs cache: failed to upload")
        {
            let file = msg
                .split(':')
                .next()
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Failed;
                item.paused = false;
                item.error = Some(msg.clone());
                item.speed.clear();
                item.eta.clear();
            }
            if self.active_count() == 0 {
                self.aggregate = Aggregate::default();
            }
            self.bump();
            return;
        }

        if msg.contains("vfs cache: retry") {
            let file = msg
                .split(':')
                .next()
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Uploading;
                self.bump();
            }
        }
    }

    fn apply_stats(&mut self, agg: Aggregate) {
        let active_ids = self.active_ids();
        if active_ids.is_empty() {
            return;
        }
        let changed = self.aggregate != agg;
        self.aggregate = agg.clone();
        if active_ids.len() == 1 {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == active_ids[0]) {
                if item.status == TransferStatus::Queued
                    && (agg.done_bytes > 0 || agg.total_bytes > 0)
                {
                    item.status = TransferStatus::Uploading;
                }
                if agg.total_bytes > 0 {
                    item.status = TransferStatus::Uploading;
                    item.total_bytes = agg.total_bytes;
                    item.done_bytes = agg.done_bytes;
                    item.percent = agg.percent;
                    item.speed = agg.speed.clone();
                    item.eta = agg.eta.clone();
                }
            }
        } else {
            // 多个文件同时上传：聚合进度在窗口顶部展示，条目只标记为上传中
            for id in active_ids {
                if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                    if agg.done_bytes > 0 && item.status == TransferStatus::Queued {
                        item.status = TransferStatus::Uploading;
                    }
                    item.speed = agg.speed.clone();
                    item.eta = agg.eta.clone();
                }
            }
        }
        if changed {
            self.bump();
        }
    }

    fn mount_stopped(&mut self, mount_id: &str) {
        let mut changed = false;
        for item in self.items.iter_mut() {
            if item.mount_id == mount_id && item.is_active() {
                item.status = TransferStatus::Failed;
                item.paused = false;
                item.error = Some("挂载已卸载，上传未完成".to_string());
                item.speed.clear();
                item.eta.clear();
                changed = true;
            }
        }
        if self.active_count() == 0 {
            self.aggregate = Aggregate::default();
        }
        if changed {
            self.bump();
        }
    }

    fn set_mount_paused(&mut self, mount_id: &str, paused: bool) {
        let mut changed = false;
        for item in self.items.iter_mut() {
            if item.mount_id == mount_id && item.is_active() {
                item.paused = paused;
                changed = true;
            }
        }
        if changed {
            self.bump();
        }
    }

    fn mark_cancelled(&mut self, mount_id: &str, file: &str) {
        if let Some(item) = self.find_active_mut(mount_id, file) {
            item.status = TransferStatus::Cancelled;
            item.paused = false;
            item.error = None;
            item.speed.clear();
            item.eta.clear();
            self.bump();
        }
        if self.active_count() == 0 {
            self.aggregate = Aggregate::default();
        }
    }

    fn clear_finished(&mut self) {
        let before = self.items.len();
        self.items.retain(|i| i.is_active());
        if self.items.len() != before {
            self.bump();
        }
    }
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State::new()))
}

/// 解析一行 rclone 日志。返回 true 表示该行是纯进度统计，不应再写入事件日志。
pub fn observe(mount_id: &str, mount_label: &str, raw: &str) -> bool {
    let stats_only = split_log_line(raw)
        .map(|(level, msg)| level == "NOTICE" && parse_stats(&msg).is_some())
        .unwrap_or(false);
    if let Ok(mut st) = state().lock() {
        st.apply_line(mount_id, mount_label, raw);
    }
    stats_only
}

pub fn snapshot() -> TransferSnapshot {
    let st = match state().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    TransferSnapshot {
        items: st.items.iter().rev().cloned().collect(),
        active: st.active_count(),
        aggregate: st.aggregate.clone(),
        version: st.version,
    }
}

/// 查询单个上传任务（用于取消时获取挂载、文件信息）。
pub fn item(mount_id: &str, file: &str) -> Option<TransferItem> {
    let st = match state().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    st.items
        .iter()
        .rev()
        .find(|i| i.mount_id == mount_id && i.file == file)
        .cloned()
}

/// 卸载挂载时把尚未完成的上传标记为失败。
pub fn mount_stopped(mount_id: &str) {
    if let Ok(mut st) = state().lock() {
        st.mount_stopped(mount_id);
    }
}

/// 暂停或恢复某个挂载下的全部上传任务（界面状态）。
pub fn set_mount_paused(mount_id: &str, paused: bool) {
    if let Ok(mut st) = state().lock() {
        st.set_mount_paused(mount_id, paused);
    }
}

/// 将某个上传标记为已取消。
pub fn mark_cancelled(mount_id: &str, file: &str) {
    if let Ok(mut st) = state().lock() {
        st.mark_cancelled(mount_id, file);
    }
}

pub fn clear_finished() {
    if let Ok(mut st) = state().lock() {
        st.clear_finished();
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else if value >= 100.0 {
        format!("{:.0} {}", value, UNITS[unit])
    } else if value >= 10.0 {
        format!("{:.1} {}", value, UNITS[unit])
    } else {
        format!("{:.2} {}", value, UNITS[unit])
    }
}

fn trim_file_prefix(prefix: &str) -> String {
    prefix
        .trim()
        .trim_end_matches(':')
        .trim()
        .trim_start_matches('/')
        .to_string()
}

fn split_log_line(raw: &str) -> Option<(&'static str, String)> {
    let s = raw.trim();
    let parts: Vec<&str> = s.splitn(3, ' ').collect();
    let msg = if parts.len() == 3
        && parts[0].len() == 10
        && parts[0].chars().all(|c| c.is_ascii_digit() || c == '/')
        && parts[1].len() == 8
        && parts[1].chars().all(|c| c.is_ascii_digit() || c == ':')
    {
        parts[2].trim_start().to_string()
    } else {
        s.to_string()
    };
    let table: [(&str, &str); 9] = [
        ("ERROR : ", "ERROR"),
        ("ERROR: ", "ERROR"),
        ("INFO  : ", "INFO"),
        ("INFO : ", "INFO"),
        ("WARN  : ", "WARN"),
        ("WARN : ", "WARN"),
        ("NOTICE: ", "NOTICE"),
        ("NOTICE : ", "NOTICE"),
        ("DEBUG : ", "DEBUG"),
    ];
    for (prefix, level) in table {
        if let Some(rest) = msg.strip_prefix(prefix) {
            return Some((level, rest.trim().to_string()));
        }
    }
    None
}

fn parse_stats(msg: &str) -> Option<Aggregate> {
    let msg = msg.trim();
    let msg = msg.strip_prefix("transferred:").unwrap_or(msg).trim();
    let parts: Vec<&str> = msg.split(',').map(|s| s.trim()).collect();
    if parts.len() < 4 {
        return None;
    }
    let (done_s, total_s) = parts[0].split_once('/')?;
    let done = parse_size(done_s)?;
    let total = parse_size(total_s)?;
    let pct_s = parts[1].trim();
    let percent = pct_s
        .strip_suffix('%')
        .and_then(|v| v.trim().parse::<f32>().ok())
        .or_else(|| {
            if total == 0 && done == 0 {
                Some(0.0)
            } else {
                None
            }
        });
    let speed = parts[2].trim().to_string();
    if !speed.ends_with("/s") {
        return None;
    }
    let eta = parts[3..]
        .join(",")
        .trim()
        .trim_start_matches("ETA")
        .trim()
        .to_string();
    Some(Aggregate {
        done_bytes: done,
        total_bytes: total,
        percent,
        speed,
        eta,
    })
}

fn parse_size(input: &str) -> Option<u64> {
    let input = input.trim();
    let mut split = input.split_whitespace();
    let num: f64 = split.next()?.parse().ok()?;
    let unit = split.next().unwrap_or("B");
    let multiplier: f64 = match unit {
        "B" | "b" => 1.0,
        "KiB" | "kB" | "KB" => 1024.0,
        "MiB" | "MB" => 1024.0 * 1024.0,
        "GiB" | "GB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" | "TB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * multiplier) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stats_line() {
        let agg = parse_stats("36.215 MiB / 40 MiB, 91%, 0 B/s, ETA -").unwrap();
        assert_eq!(agg.total_bytes, 40 * 1024 * 1024);
        assert_eq!(agg.percent, Some(91.0));
        assert_eq!(agg.speed, "0 B/s");
        assert_eq!(agg.eta, "-");

        let idle = parse_stats("0 B / 0 B, -, 0 B/s, ETA -").unwrap();
        assert_eq!(idle.done_bytes, 0);
        assert_eq!(idle.percent, Some(0.0));
    }

    #[test]
    fn tracks_queued_uploading_and_completed() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:00 INFO  : big.bin: vfs cache: queuing for upload in 5s",
        );
        assert_eq!(st.active_count(), 1);
        assert_eq!(st.items[0].file, "big.bin");
        assert_eq!(st.items[0].status, TransferStatus::Queued);

        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:05 NOTICE:   36.215 MiB / 40 MiB, 91%, 1.2 MiB/s, ETA 3s",
        );
        assert_eq!(st.items[0].status, TransferStatus::Uploading);
        assert_eq!(st.items[0].percent, Some(91.0));
        assert_eq!(st.aggregate.total_bytes, 40 * 1024 * 1024);

        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:05 INFO  : big.bin: Copied (new)",
        );
        assert_eq!(st.items[0].status, TransferStatus::Completed);
        assert_eq!(st.active_count(), 0);
        assert_eq!(st.items[0].percent, Some(100.0));
        assert_eq!(st.items[0].total_bytes, 40 * 1024 * 1024);
    }

    #[test]
    fn marks_failed_on_upload_failure() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:00 INFO  : dir/a.zip: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:02 ERROR : dir/a.zip: vfs cache: upload failed: connection reset",
        );
        assert_eq!(st.items[0].status, TransferStatus::Failed);
        assert!(st.items[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("connection reset"));
    }

    #[test]
    fn pause_and_cancel() {
        let mut st = State::new();
        st.apply_line(
            "m1",
            "mount-one",
            "2026/12/16 11:19:00 INFO  : a.bin: vfs cache: queuing for upload in 1s",
        );
        st.set_mount_paused("m1", true);
        assert!(st.items[0].paused);
        st.set_mount_paused("m1", false);
        assert!(!st.items[0].paused);
        st.mark_cancelled("m1", "a.bin");
        assert_eq!(st.items[0].status, TransferStatus::Cancelled);
        assert_eq!(st.active_count(), 0);
    }

    #[test]
    fn formats_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.00 KiB");
        assert_eq!(format_bytes(40 * 1024 * 1024), "40.0 MiB");
    }
}
