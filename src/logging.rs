//! File logging and crash reporting, using only the standard library.
//!
//! A GUI launched from a desktop entry has nowhere to print, so every diagnostic has to
//! reach a file: `run.log` records lifecycle events and bridge traffic, `crash.log` gets
//! the panic hook output (the release profile aborts on panic, so this is the only trace).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// Rotate `run.log` once it grows past this size.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

static LOG_FILE: OnceLock<Mutex<Option<File>>> = OnceLock::new();

fn file_slot() -> &'static Mutex<Option<File>> {
    LOG_FILE.get_or_init(|| Mutex::new(None))
}

/// Directory holding `run.log` / `crash.log`.
pub fn log_dir() -> PathBuf {
    dirs::state_dir()
        .unwrap_or_else(crate::config::config_dir)
        .join("RustDBWorkbench")
}

pub fn log_path() -> PathBuf {
    log_dir().join("run.log")
}

pub fn crash_log_path() -> PathBuf {
    log_dir().join("crash.log")
}

/// 供 `--help` 与「帮助 → 打开日志目录」展示的日志位置。
pub fn log_hint() -> String {
    log_dir().display().to_string()
}

/// Installs the panic hook and opens the run log. Safe to call more than once.
pub fn init() {
    let dir = log_dir();
    let _ = std::fs::create_dir_all(&dir);
    rotate_if_needed(&log_path());
    if let Ok(file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
        && let Ok(mut slot) = file_slot().lock()
    {
        *slot = Some(file);
    }
    std::panic::set_hook(Box::new(|info| {
        let payload = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| crate::i18n::tr("s0157"));
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| crate::i18n::tr("s0158"));
        let backtrace = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "[{}] PANIC {location}: {payload}\n版本: {}\n{backtrace}\n",
            timestamp(),
            env!("CARGO_PKG_VERSION")
        );
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(crash_log_path())
        {
            let _ = file.write_all(text.as_bytes());
            let _ = file.flush();
        }
        write("PANIC", &format!("{location}: {payload}"));
    }));
}

fn rotate_if_needed(path: &PathBuf) {
    let too_big = std::fs::metadata(path)
        .map(|m| m.len() > MAX_LOG_BYTES)
        .unwrap_or(false);
    if too_big {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
}

pub fn info(message: &str) {
    write("INFO", message);
}

pub fn error(message: &str) {
    write("ERROR", message);
}

/// Appends one timestamped line. Never panics: logging must not break the caller.
pub fn write(level: &str, message: &str) {
    let line = format!("[{}] {level} {message}\n", timestamp());
    if let Ok(mut slot) = file_slot().lock() {
        if slot.is_none() {
            let _ = std::fs::create_dir_all(log_dir());
            *slot = OpenOptions::new()
                .create(true)
                .append(true)
                .open(log_path())
                .ok();
        }
        if let Some(file) = slot.as_mut() {
            let _ = file.write_all(line.as_bytes());
            let _ = file.flush();
        }
    }
}

/// UTC timestamp: logging must work before any locale or timezone setup.
fn timestamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's days-to-civil algorithm, so no date crate is needed.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_epoch_days_to_utc_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn timestamp_has_expected_shape() {
        let ts = timestamp();
        assert_eq!(ts.len(), 20, "unexpected timestamp: {ts}");
        assert!(ts.ends_with('Z'));
        assert!(ts.starts_with("20"), "unexpected timestamp: {ts}");
    }
}
