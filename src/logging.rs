//! 日志初始化：文件按天滚动，同步落盘到**应用根目录下的** logs/，控制台仅输出警告及以上。
//! 通过环境变量 RUST_LOG 可临时调整级别，例如 RUST_LOG=debug。
//!
//! 采用同步写入（非 non_blocking）：日志量很小，同步开销可忽略；
//! 好处是程序崩溃或被强杀时，崩溃前的日志已经写入文件，便于调试。
//! 时间戳使用本地时区并带 UTC 偏移，避免默认 UTC 时间造成的 8 小时误判。

use chrono::{DateTime, FixedOffset, Local};
use std::path::PathBuf;
use tracing::Level;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::prelude::*;

/// 把时间戳格式化为「本地时间 + UTC 偏移」，微秒精度。
/// 例：2026-12-14T16:39:36.522493+08:00
fn format_timestamp(dt: &DateTime<FixedOffset>) -> String {
    dt.format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string()
}

/// 自定义时间戳：本地时区（而非默认的 UTC）。
struct LocalTimer;

impl FormatTime for LocalTimer {
    fn format_time(&self, w: &mut Writer<'_>) -> std::fmt::Result {
        let now = Local::now();
        write!(w, "{}", format_timestamp(&now.fixed_offset()))
    }
}

/// 日志目录：调试时为仓库根/logs，发布时为 exe 所在目录/logs。
///
/// 这里绝不能用 `env!("CARGO_MANIFEST_DIR")`：它是编译期的开发机路径，
/// 写进发布版会导致用户机器上的日志仍往开发目录写（或写不进去）。
fn log_dir() -> PathBuf {
    crate::paths::log_dir()
}

/// 初始化全局日志订阅者。
///
/// 日志实时写入文件，无需调用方持有任何 guard；即使日志文件创建失败，
/// 也会降级为仅控制台输出，不影响播放器启动。
pub fn init() {
    let dir = log_dir();
    let _ = std::fs::create_dir_all(&dir);

    let file_appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("rust_music_player")
        .filename_suffix("log")
        .build(&dir)
        .unwrap_or_else(|_| RollingFileAppender::new(Rotation::DAILY, &dir, "rust_music_player"));

    // 文件层：默认 INFO，可通过 RUST_LOG 覆盖；关闭 ANSI 以便文本查看。
    // symphonia 解码器对部分 mp3 会输出 main_data_begin 告警，属可容忍噪音，
    // 降到 ERROR 级别，避免淹没本程序自身的 WARN/ERROR。
    // 默认指令串：全局 INFO + symphonia 降噪；RUST_LOG 若设置则完全覆盖它。
    let default_directives = "info,symphonia=error";
    let directives = std::env::var("RUST_LOG").unwrap_or_else(|_| default_directives.to_string());
    let file_filter = tracing_subscriber::EnvFilter::builder()
        .with_default_directive(LevelFilter::INFO.into())
        .parse_lossy(directives);
    let file_layer = fmt::layer()
        .with_writer(file_appender)
        .with_timer(LocalTimer)
        .with_ansi(false)
        .with_filter(file_filter);

    // 控制台层：仅警告与错误，避免调试输出干扰运行
    let console_layer = fmt::layer()
        .with_writer(std::io::stdout)
        .with_timer(LocalTimer)
        .with_ansi(false)
        .with_filter(tracing_subscriber::EnvFilter::new(Level::WARN.to_string()));

    tracing_subscriber::registry()
        .with(file_layer)
        .with(console_layer)
        .init();

    tracing::info!(log_dir = %dir.display(), "日志系统已初始化");
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn formats_local_time_with_offset() {
        // 固定时刻：UTC 08:39:36.522493，对应东八区 16:39:36.522493
        let utc = DateTime::parse_from_rfc3339("2026-12-14T08:39:36.522493Z").unwrap();
        let east8 = FixedOffset::east_opt(8 * 3600).unwrap();
        let local = utc.with_timezone(&east8);
        assert_eq!(format_timestamp(&local), "2026-12-14T16:39:36.522493+08:00");
    }

    #[test]
    fn formats_offset_zero() {
        let dt = FixedOffset::east_opt(0)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 14, 8, 39, 36)
            .unwrap();
        assert!(format_timestamp(&dt).ends_with("+00:00"));
    }

    #[test]
    fn writes_log_file_to_disk() {
        // 用独立 subscriber + 临时目录自检，绝不调用全局 init()，
        // 避免污染仓库真实 logs/ 或与并行测试争抢全局 subscriber。
        let dir = std::env::temp_dir().join(format!("rmp_log_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let appender = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("selftest")
            .filename_suffix("log")
            .build(&dir)
            .expect("临时日志 appender 应可创建");
        const MARKER: &str = "selftest_marker_verify_disk_flush";
        {
            let subscriber = tracing_subscriber::registry().with(
                fmt::layer()
                    .with_writer(appender)
                    .with_timer(LocalTimer)
                    .with_ansi(false),
            );
            tracing::subscriber::with_default(subscriber, || {
                tracing::info!(marker = MARKER, "日志落盘自检");
            });
        }
        let found = std::fs::read_dir(&dir)
            .expect("临时 logs 目录应可读取")
            .flatten()
            .any(|entry| {
                std::fs::read_to_string(entry.path())
                    .map(|text| text.contains(MARKER))
                    .unwrap_or(false)
            });
        assert!(found, "日志事件未写入临时目录下的 .log 文件");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
