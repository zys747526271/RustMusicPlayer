//! 应用内纯函数小工具：时间格式化、路径映射、文本宽度判断与图标映射。
//!
//! 从 `app/mod.rs` 拆出，供各视图子模块复用。

use super::*;

/// 把路径列表映射成曲库下标（保持列表顺序，忽略已不存在的文件）。
pub(crate) fn paths_to_indices(tracks: &[Track], paths: &[String]) -> Vec<usize> {
    paths
        .iter()
        .filter_map(|path| {
            tracks
                .iter()
                .position(|track| track.path.to_string_lossy() == path.as_str())
        })
        .collect()
}

pub(crate) fn format_time(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub(crate) fn human_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    if hours > 0 {
        format!("{hours} 小时 {minutes} 分钟")
    } else if minutes > 0 {
        format!("{minutes} 分钟")
    } else {
        format!("{seconds} 秒")
    }
}

pub(crate) fn logging_dir() -> PathBuf {
    paths::app_root().join("logs")
}

/// 文本是否超出给定宽度（决定要不要跑马灯）
pub(crate) fn overflows(ui: &egui::Ui, text: &str, size: f32, width: f32) -> bool {
    theme::single_line(ui, text, crate::fonts::font(size, false), Color32::WHITE)
        .size()
        .x
        > width
}

/// 给自定义列表图标用的可选图标
pub(crate) fn playlist_icon(key: &str) -> Option<Icon> {
    match key {
        "note" => Some(Icon::MusicNote),
        "heart" => Some(Icon::Heart),
        "star" => Some(Icon::Sparkle),
        "folder" => Some(Icon::Folder),
        "list" => Some(Icon::List),
        "clock" => Some(Icon::Clock),
        _ => None,
    }
}

/// 列表自定义图标候选
pub(crate) const PLAYLIST_ICONS: [(&str, &str); 6] = [
    ("note", "音符"),
    ("heart", "心形"),
    ("star", "星标"),
    ("folder", "文件夹"),
    ("list", "列表"),
    ("clock", "时间"),
];

impl MusicApp {
    /// 播放页 / 播放条共用：当前曲目的取色结果。
    pub(crate) fn theme_colors(&self) -> Option<ThemeColors> {
        self.bar_colors.map(|colors| colors.for_theme(self.dark()))
    }
}

/// 播放位置的本地单调时钟推进（扫色 / 进度条 / SMTC 共用）。
///
/// 不用 rodio `get_pos()` 作为播放期时钟：它读的是送入解码缓冲的采样位置，
/// 领先实际听感一个缓冲期，并在 coarse seek 后回填关键帧时跳变，会让逐字
/// 扫色「整体偏快」且「个别字刷一下就全上色」。本地时钟与音频同为实时速率，
/// 只在 seek / 切歌时校准起点，播放期用 dt 平滑推进、暂停时冻结。
pub(crate) fn advance_play_clock(current: f32, dt: f32, playing: bool) -> f32 {
    if playing {
        (current + dt).max(0.0)
    } else {
        current.max(0.0)
    }
}

/// 猜你喜欢接力补位判定：当前曲目之后只剩 ≤1 首时才补下一批。
///
/// 这样开局先播满 5 首，播到接近队尾（还剩最后 1 首）才再补 5 首，
/// 避免首帧就把队列补成 10 首、让"5 首一批接力"失去意义。
pub(crate) fn guess_refill_needed(remaining: usize) -> bool {
    remaining <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guess_refill_only_when_last_track() {
        // 开局 5 首、播第 1 首：身后还有 4 首，不补。
        assert!(!guess_refill_needed(4));
        assert!(!guess_refill_needed(3));
        assert!(!guess_refill_needed(2));
        // 播到只剩最后 1 首 / 已到队尾：补下一批。
        assert!(guess_refill_needed(1));
        assert!(guess_refill_needed(0));
    }

    #[test]
    fn play_clock_advances_only_while_playing() {
        assert_eq!(advance_play_clock(10.0, 0.25, true), 10.25);
        assert_eq!(advance_play_clock(10.0, 0.25, false), 10.0);
        assert_eq!(advance_play_clock(-1.0, 0.25, true), 0.0, "时钟不为负");
    }

    #[test]
    fn play_clock_is_monotonic_and_step_matches_frame_delta() {
        // 模拟引擎位置在缓冲回填时的跳变；本地时钟必须恒定步进、不回退、不跳字。
        let frame_deltas = [0.016_f32, 0.017, 0.016, 0.015, 0.018];
        let mut clock = 0.0_f32;
        let mut prev = 0.0_f32;
        for dt in frame_deltas {
            clock = advance_play_clock(clock, dt, true);
            assert!(clock >= prev, "时钟不得回退");
            assert!((clock - prev - dt).abs() < 1e-6, "步进必须等于真实帧时长");
            prev = clock;
        }
    }
}
