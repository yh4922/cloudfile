//! 传输监控：解析 rclone mount 的日志，跟踪 VFS 缓存后台上传（所有协议共用）。
//!
//! rclone 在 Full / Minimal 缓存模式下把文件写入本地缓存后立刻返回成功，
//! 随后在后台异步上传到远端。这里把 `vfs cache: queuing for upload` /
//! `Copied (new)` / `upload succeeded / failed` 以及 `--stats-one-line`
//! 的进度行转成可见的传输列表，并支持按挂载暂停/取消。

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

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
    /// 每个挂载本轮上传中已完成文件的字节数（rclone 的统计是进程累计值，需要扣除）
    completed_offsets: HashMap<String, u64>,
    /// 每个挂载当前正在上传的剩余进度（rclone 每秒输出的 NOTICE 统计按挂载隔离）
    mount_stats: HashMap<String, Aggregate>,
    /// 最近一次重试错误对应的 (挂载 id, 文件)，用于关联 rclone 多行错误正文（如 HTTP 413）
    pending_retry: Option<(String, String)>,
    /// 自动清理已完成/已取消任务的截止时间与对应条目，用于成功后短暂展示再清理
    auto_clean_deadline: Option<Instant>,
    auto_clean_ids: Vec<u64>,
    next_id: u64,
    version: u64,
}

impl State {
    fn new() -> Self {
        Self {
            items: VecDeque::new(),
            aggregate: Aggregate::default(),
            completed_offsets: HashMap::new(),
            mount_stats: HashMap::new(),
            pending_retry: None,
            auto_clean_deadline: None,
            auto_clean_ids: Vec::new(),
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

    fn active_ids_for_mount(&self, mount_id: &str) -> Vec<u64> {
        self.items
            .iter()
            .filter(|i| i.mount_id == mount_id && i.is_active())
            .map(|i| i.id)
            .collect()
    }

    /// 清理某个挂载不再有活跃任务时的统计状态。
    fn clear_mount_if_idle(&mut self, mount_id: &str) {
        if self.active_ids_for_mount(mount_id).is_empty() {
            self.completed_offsets.remove(mount_id);
            self.mount_stats.remove(mount_id);
        }
    }

    /// 根据各挂载当前进度重新汇总全局进度（避免把空闲挂载的 0 B/s 统计混进来）。
    fn recompute_aggregate(&mut self) {
        let mut done = 0u64;
        let mut total = 0u64;
        let mut speed = String::new();
        let mut eta = String::new();
        for (mount_id, stats) in &self.mount_stats {
            if self.active_ids_for_mount(mount_id).is_empty() {
                continue;
            }
            done = done.saturating_add(stats.done_bytes);
            total = total.saturating_add(stats.total_bytes);
            if speed.is_empty() && !stats.speed.is_empty() {
                speed = stats.speed.clone();
                eta = stats.eta.clone();
            } else if eta.is_empty() && !stats.eta.is_empty() {
                eta = stats.eta.clone();
            }
        }
        let percent = if total > 0 {
            Some((done as f32 / total as f32) * 100.0)
        } else {
            None
        };
        self.aggregate = Aggregate {
            done_bytes: done,
            total_bytes: total,
            percent,
            speed,
            eta,
        };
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

    fn fail_for_413(&mut self, mount_id: &str, file: &str) {
        let mut changed = false;
        if let Some(item) = self
            .items
            .iter_mut()
            .rev()
            .find(|i| i.mount_id == mount_id && i.file == file && i.is_active())
        {
            item.status = TransferStatus::Failed;
            item.paused = false;
            item.error = Some(
                "服务器拒绝上传：文件超过网盘服务器单次上传上限（HTTP 413 Request Entity Too Large），请联系网盘管理员调大上传大小限制"
                    .to_string(),
            );
            item.speed.clear();
            item.eta.clear();
            changed = true;
        }
        if changed {
            self.clear_mount_if_idle(mount_id);
            self.recompute_aggregate();
            self.bump();
        }
    }

    fn apply_line(&mut self, mount_id: &str, mount_label: &str, raw: &str) {
        let Some((level, msg)) = split_log_line(raw) else {
            // rclone 的多行错误正文（如 OpenResty 返回的 HTML 错误页）没有日志前缀，
            // 单独一行包含 413 Request Entity Too Large，直接判定为永久失败，不再显示“等待重试”。
            if is_413_message(raw) {
                if let Some((mid, file)) = self.pending_retry.take() {
                    if mid == mount_id {
                        self.fail_for_413(&mid, &file);
                    }
                }
            }
            return;
        };

        if level == "NOTICE" {
            if let Some(agg) = parse_stats(&msg) {
                self.apply_stats(mount_id, agg);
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
                let known_size = crate::mounts::cached_file_size(mount_id, &file);
                if self.active_ids_for_mount(mount_id).is_empty() {
                    self.completed_offsets.remove(mount_id);
                    self.mount_stats.remove(mount_id);
                    if self.active_count() == 0 {
                        self.aggregate = Aggregate::default();
                    }
                }
                self.items.push_back(TransferItem {
                    id,
                    mount_id: mount_id.to_string(),
                    mount: mount_label.to_string(),
                    file,
                    status: TransferStatus::Queued,
                    paused: mount_paused,
                    percent: None,
                    done_bytes: 0,
                    total_bytes: known_size,
                    speed: String::new(),
                    eta: String::new(),
                    error: None,
                });
                self.trim();
            }
            self.bump();
            return;
        }

        if let Some(idx) = msg.find("vfs cache: failed to upload try #") {
            // rclone 会自动按指数退避重试上传（没有最大次数），这里保持任务活跃，仅记录重试提示
            let file = trim_file_prefix(&msg[..idx]);
            let note = msg[idx..].to_string();
            if is_413_message(&note) {
                // 413 是服务器永久拒绝，不再按“等待重试”处理
                self.pending_retry = None;
                self.fail_for_413(mount_id, &file);
                return;
            }
            self.pending_retry = Some((mount_id.to_string(), file.clone()));
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Queued;
                item.error = Some(note);
                item.speed.clear();
                item.eta.clear();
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
            let mount_total = self
                .mount_stats
                .get(mount_id)
                .map(|a| a.total_bytes)
                .unwrap_or(0);
            let offset = *self.completed_offsets.get(mount_id).unwrap_or(&0);
            let mut finished_size = 0u64;
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Completed;
                item.paused = false;
                item.percent = Some(100.0);
                if item.total_bytes == 0 {
                    item.total_bytes = mount_total.saturating_sub(offset);
                }
                item.done_bytes = item.total_bytes.max(item.done_bytes);
                item.error = None;
                finished_size = item.total_bytes;
            }
            if self.active_ids_for_mount(mount_id).is_empty() {
                self.completed_offsets.remove(mount_id);
                self.mount_stats.remove(mount_id);
            } else {
                let new_offset = offset.saturating_add(finished_size);
                self.completed_offsets
                    .insert(mount_id.to_string(), new_offset);
            }
            self.recompute_aggregate();
            self.bump();
            return;
        }

        if let Some(idx) = msg.find("Copied (") {
            let file = trim_file_prefix(&msg[..idx]);
            let mount_total = self
                .mount_stats
                .get(mount_id)
                .map(|a| a.total_bytes)
                .unwrap_or(0);
            let offset = *self.completed_offsets.get(mount_id).unwrap_or(&0);
            let mut finished_size = 0u64;
            if let Some(item) = self.find_active_mut(mount_id, &file) {
                item.status = TransferStatus::Completed;
                item.paused = false;
                item.percent = Some(100.0);
                if item.total_bytes == 0 && mount_total > offset {
                    item.total_bytes = mount_total - offset;
                    item.done_bytes = item.total_bytes;
                }
                item.done_bytes = item.total_bytes.max(item.done_bytes);
                item.error = None;
                finished_size = item.total_bytes;
            }
            if self.active_ids_for_mount(mount_id).is_empty() {
                self.completed_offsets.remove(mount_id);
                self.mount_stats.remove(mount_id);
            } else {
                let new_offset = offset.saturating_add(finished_size);
                self.completed_offsets
                    .insert(mount_id.to_string(), new_offset);
            }
            self.recompute_aggregate();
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
            self.clear_mount_if_idle(mount_id);
            self.recompute_aggregate();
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

    fn apply_stats(&mut self, mount_id: &str, agg: Aggregate) {
        // 只处理属于当前挂载的统计行。多挂载同时运行时，空闲挂载每秒也会输出
        // `0 B / 0 B, -, 0 B/s`，若不按挂载隔离会把正在上传的进度和速度反复清零。
        let active_ids = self.active_ids_for_mount(mount_id);
        if active_ids.is_empty() {
            return;
        }
        // rclone 的统计是该挂载进程的累计值（包含已完成文件），换算成本轮活跃任务的进度
        let offset = *self.completed_offsets.get(mount_id).unwrap_or(&0);
        let active_known_total: u64 = self
            .items
            .iter()
            .filter(|i| i.mount_id == mount_id && i.is_active())
            .map(|i| i.total_bytes)
            .sum();
        let all_known = self
            .items
            .iter()
            .filter(|i| i.mount_id == mount_id && i.is_active())
            .all(|i| i.total_bytes > 0);
        let remaining_total = if all_known && active_known_total > 0 {
            active_known_total
        } else {
            agg.total_bytes.saturating_sub(offset)
        };
        let remaining_done = agg.done_bytes.saturating_sub(offset).min(remaining_total);
        let converted = Aggregate {
            done_bytes: remaining_done,
            total_bytes: remaining_total,
            percent: if remaining_total > 0 {
                Some((remaining_done as f32 / remaining_total as f32) * 100.0)
            } else {
                agg.percent
            },
            speed: agg.speed.clone(),
            eta: agg.eta.clone(),
        };
        let previous_stats = self.mount_stats.get(mount_id).cloned();
        let previous_aggregate = self.aggregate.clone();
        let mut changed = previous_stats.as_ref() != Some(&converted);
        self.mount_stats
            .insert(mount_id.to_string(), converted.clone());
        if active_ids.len() == 1 {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == active_ids[0]) {
                if item.status == TransferStatus::Queued
                    && (converted.done_bytes > 0 || converted.total_bytes > 0)
                {
                    item.status = TransferStatus::Uploading;
                    changed = true;
                }
                if converted.total_bytes > 0 {
                    if item.total_bytes == 0 {
                        item.total_bytes = converted.total_bytes;
                    }
                    let done = converted.done_bytes.min(item.total_bytes);
                    let percent = Some((done as f32 / item.total_bytes.max(1) as f32) * 100.0);
                    if item.done_bytes != done
                        || item.percent != percent
                        || item.speed != converted.speed
                        || item.eta != converted.eta
                    {
                        changed = true;
                    }
                    item.status = TransferStatus::Uploading;
                    item.done_bytes = done;
                    item.percent = percent;
                    item.speed = converted.speed.clone();
                    item.eta = converted.eta.clone();
                }
            }
        } else {
            // 多个文件同时上传：聚合进度在窗口顶部展示，条目只标记为上传中
            for id in active_ids {
                if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                    if converted.done_bytes > 0 && item.status == TransferStatus::Queued {
                        item.status = TransferStatus::Uploading;
                        changed = true;
                    }
                    if item.speed != converted.speed || item.eta != converted.eta {
                        changed = true;
                    }
                    item.speed = converted.speed.clone();
                    item.eta = converted.eta.clone();
                }
            }
        }
        self.recompute_aggregate();
        if self.aggregate != previous_aggregate {
            changed = true;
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
        self.completed_offsets.remove(mount_id);
        self.mount_stats.remove(mount_id);
        self.recompute_aggregate();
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
        self.clear_mount_if_idle(mount_id);
        self.recompute_aggregate();
    }

    /// 自动清理已完成（成功）与已取消的任务；失败任务保留等待手动清理。
    /// 返回 true 表示发生了清理。
    fn tick_auto_cleanup(&mut self, grace: Duration) -> bool {
        let ids: Vec<u64> = self
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    TransferStatus::Completed | TransferStatus::Cancelled
                )
            })
            .map(|i| i.id)
            .collect();
        if ids.is_empty() {
            self.auto_clean_deadline = None;
            self.auto_clean_ids.clear();
            return false;
        }
        let now = Instant::now();
        if self.auto_clean_ids != ids || self.auto_clean_deadline.is_none() {
            self.auto_clean_ids = ids;
            self.auto_clean_deadline = Some(now + grace);
            return false;
        }
        if self
            .auto_clean_deadline
            .map(|deadline| now >= deadline)
            .unwrap_or(false)
        {
            self.items.retain(|i| {
                !matches!(
                    i.status,
                    TransferStatus::Completed | TransferStatus::Cancelled
                )
            });
            self.auto_clean_deadline = None;
            self.auto_clean_ids.clear();
            if self.active_count() == 0 {
                self.mount_stats.clear();
                self.completed_offsets.clear();
                self.aggregate = Aggregate::default();
            } else {
                self.recompute_aggregate();
            }
            self.bump();
            return true;
        }
        false
    }

    fn clear_finished(&mut self) {
        let before = self.items.len();
        self.items.retain(|i| i.is_active());
        self.auto_clean_deadline = None;
        self.auto_clean_ids.clear();
        if self.active_count() == 0 {
            self.mount_stats.clear();
            self.completed_offsets.clear();
            self.aggregate = Aggregate::default();
        } else {
            let stale: Vec<String> = self
                .mount_stats
                .keys()
                .filter(|m| self.active_ids_for_mount(m).is_empty())
                .cloned()
                .collect();
            for m in stale {
                self.mount_stats.remove(&m);
                self.completed_offsets.remove(&m);
            }
            self.recompute_aggregate();
        }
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

/// 自动清理已完成/已取消任务（保留失败任务）。需要定期调用。
pub fn tick_auto_cleanup(grace: Duration) -> bool {
    match state().lock() {
        Ok(mut st) => st.tick_auto_cleanup(grace),
        Err(p) => p.into_inner().tick_auto_cleanup(grace),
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

/// 判断错误文本是否表示 HTTP 413（不同服务器/Go 版本的 reason phrase 可能不同）。
fn is_413_message(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("413 request entity too large")
        || lower.contains("413 content too large")
        || lower.contains("413 payload too large")
        || lower.contains("413 entity too large")
        || lower.contains("failed: 413")
        || lower.contains("status 413")
        || lower.contains("code 413")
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
        assert!((st.items[0].percent.unwrap() - 90.54).abs() < 0.1);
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
    fn keeps_active_and_retries_on_upload_failure() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:00 INFO  : dir/a.zip: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:02 ERROR : dir/a.zip: vfs cache: failed to upload try #1, will retry in 2s: connection reset",
        );
        // rclone 会自动重试，任务保持活跃而不是直接失败
        assert_eq!(st.items[0].status, TransferStatus::Queued);
        assert_eq!(st.active_count(), 1);
        assert!(st.items[0]
            .error
            .as_deref()
            .unwrap_or("")
            .contains("will retry"));

        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:05 INFO  : dir/a.zip: Copied (new)",
        );
        assert_eq!(st.items[0].status, TransferStatus::Completed);
        assert_eq!(st.active_count(), 0);
    }

    #[test]
    fn marks_failed_on_http_413_error_page() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:20 INFO  : cf-probe-164m.bin: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:20 ERROR : cf-probe-164m.bin: vfs cache: failed to upload try #3, will retry in 8s: vfs cache: failed to transfer file from cache to remote: unchunked simple update failed: <html>",
        );
        assert_eq!(st.items[0].status, TransferStatus::Queued);
        st.apply_line(
            "m",
            "公司网盘CS",
            "<head><title>413 Request Entity Too Large</title></head>",
        );
        assert_eq!(st.items[0].status, TransferStatus::Failed);
        assert_eq!(st.active_count(), 0);
        assert!(st.items[0].error.as_deref().unwrap_or("").contains("413"));
        // 之后 rclone 仍会继续重试并打印新的 ERROR 行，不应把已失败的任务重新标成活跃
        st.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:28 ERROR : cf-probe-164m.bin: vfs cache: failed to upload try #4, will retry in 16s: vfs cache: failed to transfer file from cache to remote: unchunked simple update failed: <html>",
        );
        assert_eq!(st.items[0].status, TransferStatus::Failed);
        assert_eq!(st.active_count(), 0);
    }

    #[test]
    fn marks_failed_when_413_is_inline_in_retry_line() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:20 INFO  : fail413.bin: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:21 ERROR : fail413.bin: vfs cache: failed to upload try #1, will retry in 2s: vfs cache: failed to transfer file from cache to remote: unchunked simple update failed: 413 Request Entity Too Large",
        );
        assert_eq!(st.items[0].status, TransferStatus::Failed);
        assert_eq!(st.active_count(), 0);

        let mut st2 = State::new();
        st2.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:20 INFO  : fail413.bin: vfs cache: queuing for upload in 1s",
        );
        st2.apply_line(
            "m",
            "公司网盘CS",
            "2026/12/16 21:28:21 ERROR : fail413.bin: vfs cache: failed to upload try #1, will retry in 2s: vfs cache: failed to transfer file from cache to remote: unchunked simple update failed: 413 Content Too Large",
        );
        assert_eq!(st2.items[0].status, TransferStatus::Failed);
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
    fn idle_mount_stats_do_not_reset_active_upload() {
        let mut st = State::new();
        st.apply_line(
            "a",
            "SFTP挂载",
            "2026/12/16 11:19:00 INFO  : big.bin: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "a",
            "SFTP挂载",
            "2026/12/16 11:19:05 NOTICE:   36.215 MiB / 40 MiB, 91%, 1.2 MiB/s, ETA 3s",
        );
        assert_eq!(st.items[0].status, TransferStatus::Uploading);
        let done_before = st.items[0].done_bytes;
        let speed_before = st.items[0].speed.clone();
        assert_eq!(speed_before, "1.2 MiB/s");
        assert_eq!(st.aggregate.speed, "1.2 MiB/s");

        // 另一个已挂载但空闲的挂载每秒也会输出 0 B/s 统计，不能覆盖正在上传的任务
        st.apply_line(
            "b",
            "S3挂载",
            "2026/12/16 11:19:05 NOTICE:   0 B / 0 B, -, 0 B/s, ETA -",
        );
        st.apply_line(
            "c",
            "WebDAV挂载",
            "2026/12/16 11:19:05 NOTICE:   0 B / 0 B, -, 0 B/s, ETA -",
        );
        assert_eq!(st.items[0].done_bytes, done_before);
        assert_eq!(st.items[0].speed, speed_before);
        assert_eq!(st.aggregate.speed, "1.2 MiB/s");
        assert!(st.aggregate.done_bytes > 0);
    }

    #[test]
    fn auto_cleans_completed_and_cancelled_but_keeps_failed() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:00 INFO  : ok.bin: vfs cache: queuing for upload in 1s",
        );
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:01 INFO  : bad.bin: vfs cache: queuing for upload in 1s",
        );
        st.apply_line("m", "m", "2026/12/16 11:19:02 INFO  : ok.bin: Copied (new)");
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:03 ERROR : bad.bin: vfs cache: failed to upload try #1, will retry in 1s: <html>",
        );
        st.apply_line("m", "m", "<title>413 Request Entity Too Large</title>");
        assert_eq!(st.items.len(), 2);
        assert_eq!(st.items[1].status, TransferStatus::Failed);

        // 第一次 tick 设定清理时间，第二次到达期限后清理成功/取消任务
        st.tick_auto_cleanup(Duration::ZERO);
        assert_eq!(st.items.len(), 2);
        assert!(st.tick_auto_cleanup(Duration::ZERO));
        assert_eq!(st.items.len(), 1);
        assert_eq!(st.items[0].file, "bad.bin");
        assert_eq!(st.items[0].status, TransferStatus::Failed);

        // 失败的保留到手动清除
        st.clear_finished();
        assert!(st.items.is_empty());
    }

    #[test]
    fn auto_cleans_cancelled_uploads() {
        let mut st = State::new();
        st.apply_line(
            "m",
            "m",
            "2026/12/16 11:19:00 INFO  : a.bin: vfs cache: queuing for upload in 1s",
        );
        st.mark_cancelled("m", "a.bin");
        assert_eq!(st.items[0].status, TransferStatus::Cancelled);
        st.tick_auto_cleanup(Duration::ZERO);
        assert!(st.tick_auto_cleanup(Duration::ZERO));
        assert!(st.items.is_empty());
    }

    #[test]
    fn formats_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1024), "1.00 KiB");
        assert_eq!(format_bytes(40 * 1024 * 1024), "40.0 MiB");
    }
}
