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
