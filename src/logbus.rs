use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LogEntry {
    pub seq: u64,
    pub time: String,
    pub source: String,
    pub level: String,
    pub text: String,
}

struct Inner {
    entries: Vec<LogEntry>,
    next_seq: u64,
}

static BUS: OnceLock<Mutex<Inner>> = OnceLock::new();

fn bus() -> &'static Mutex<Inner> {
    BUS.get_or_init(|| {
        Mutex::new(Inner {
            entries: Vec::new(),
            next_seq: 1,
        })
    })
}

const MAX_ENTRIES: usize = 500;

/// 追加一条日志。`source` 为连接名或 "system"；`level` 为 INFO / WARN / ERROR。
pub fn push(source: &str, level: &str, text: impl Into<String>) {
    push_at(
        source,
        level,
        text,
        chrono::Local::now().format("%H:%M:%S").to_string(),
    );
}

pub fn push_at(source: &str, level: &str, text: impl Into<String>, time: String) {
    let text = sanitize(&text.into());
    if text.is_empty() {
        return;
    }
    let mut inner = match bus().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    let seq = inner.next_seq;
    inner.next_seq += 1;
    inner.entries.push(LogEntry {
        seq,
        time,
        source: source.to_string(),
        level: level.to_string(),
        text,
    });
    if inner.entries.len() > MAX_ENTRIES {
        let overflow = inner.entries.len() - MAX_ENTRIES;
        inner.entries.drain(0..overflow);
    }
}

/// 去掉 rclone 日志里的时间戳前缀与 ANSI 转义，便于界面展示。
fn sanitize(line: &str) -> String {
    let mut s = line.trim().to_string();
    if let Some(rest) = s.strip_prefix('\u{1b}') {
        // 去掉 ANSI CSI 序列
        let mut out = String::new();
        let mut chars = rest.chars().peekable();
        let mut in_esc = true;
        while let Some(c) = chars.next() {
            if in_esc {
                if c == 'm' {
                    in_esc = false;
                }
                continue;
            }
            if c == '\u{1b}' {
                in_esc = true;
                continue;
            }
            out.push(c);
        }
        s = out.trim().to_string();
    }
    // rclone 默认行格式：2026/12/15 09:41:02 INFO  : message
    let parts: Vec<&str> = s.splitn(3, ' ').collect();
    if parts.len() == 3
        && parts[0].len() == 10
        && parts[0].chars().all(|c| c.is_ascii_digit() || c == '/')
        && parts[1].len() == 8
        && parts[1].chars().all(|c| c.is_ascii_digit() || c == ':')
    {
        let rest = parts[2].trim_start();
        // 去掉 "INFO  : " / "ERROR : " / "DEBUG : " 级别前缀，保留级别信息
        for kw in [
            "INFO  : ", "INFO : ", "ERROR : ", "WARN  : ", "DEBUG : ", "NOTICE: ",
        ] {
            if let Some(msg) = rest.strip_prefix(kw) {
                return msg.trim().to_string();
            }
        }
        return rest.trim().to_string();
    }
    s
}

/// 返回 seq 大于 `after` 的日志。
pub fn since(after: u64) -> Vec<LogEntry> {
    let inner = match bus().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    inner
        .entries
        .iter()
        .filter(|e| e.seq > after)
        .cloned()
        .collect()
}

pub fn clear() {
    if let Ok(mut inner) = bus().lock() {
        inner.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_rclone_prefix() {
        assert_eq!(
            sanitize("2026/12/15 09:41:02 INFO  : vfs cache: cleaned: objects 0"),
            "vfs cache: cleaned: objects 0"
        );
        assert_eq!(sanitize("plain line"), "plain line");
    }

    #[test]
    fn seq_increments() {
        let base = since(0).last().map(|e| e.seq).unwrap_or(0);
        push("system", "INFO", "hello");
        let got = since(base);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].text, "hello");
    }
}
