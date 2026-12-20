//! 在线搜索结果落盘缓存：每首歌一个文件夹，文件夹里按来源分目录，
//! 把每个来源搜到的曲目信息 + 歌词（含封面 URL）整体缓存下来。
//!
//! 设计目标（对应用户诉求）：
//! - 用户点某个来源搜索过一次后，关闭窗口 / 下次打开 / 切走再切回，都直接读本地缓存，
//!   不再重复联网——降低被音乐平台风控的概率；
//! - 只有用户显式点「重新搜索」才清掉该来源缓存、重新联网刷新落盘；
//! - 缓存落在 `<缓存根>/search/<曲目>/<来源>.json`，不往用户音乐目录写任何文件；
//!   历史 `data/artwork/<曲目key>/search/` 只读兼容。
//!
//! 信息与歌词统一为一次搜索：歌词随曲目信息候选一起返回，不再分标签、分目录。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::artifacts;

/// 一条落盘的搜索候选（UI 层的 `MatchItem` 与本结构互转）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CachedItem {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    /// 稳定来源 id（`qqmusic` / `netease`…）
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub cover_url: String,
    /// 歌词正文（随曲目信息候选一起返回；源无歌词时为空）
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub word_lyric: bool,
    #[serde(default)]
    pub score: u8,
}

fn track_key(track: &Path) -> String {
    track.to_string_lossy().into_owned()
}

fn legacy_items_path(track: &Path, source_id: &str) -> PathBuf {
    artifacts::dir(track)
        .join("search")
        .join(source_id)
        .join("items.json")
}

fn items_path(track: &Path, source_id: &str) -> PathBuf {
    let root = crate::cache::root();
    let catalog = crate::cache_layout::Catalog::load(&root);
    catalog
        .tracks
        .get(&track_key(track))
        .map(|entry| crate::cache_layout::search_path(&root, &entry.identity, source_id))
        .unwrap_or_else(|| legacy_items_path(track, source_id))
}

/// 读取某来源的落盘候选；新布局缺失时回退历史路径，两者都缺才视为未搜索。
pub fn load(track: &Path, source_id: &str) -> Option<Vec<CachedItem>> {
    let path = items_path(track, source_id);
    let text = crate::persist::read_text(&path)
        .or_else(|| crate::persist::read_text(&legacy_items_path(track, source_id)))?;
    serde_json::from_str(&text).ok()
}

/// 写入某来源的候选：空结果也落盘（记住「搜过且没有」，避免反复联网）。
pub fn save(track: &Path, source_id: &str, items: &[CachedItem]) {
    // 未登记曲目先以文件名兜底登记，保证 search/ 下目录名可读。
    let root = crate::cache::root();
    let mut catalog = crate::cache_layout::Catalog::load(&root);
    if !catalog.tracks.contains_key(&track_key(track)) {
        let stem = track
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("未知曲目");
        catalog.resolve(track, "未知艺术家", stem, "", 0, &artifacts::key(track));
        catalog.save(&root);
    }
    let path = items_path(track, source_id);
    let Some(parent) = path.parent() else {
        return;
    };
    if let Err(reason) = std::fs::create_dir_all(parent) {
        tracing::warn!(dir = %parent.display(), error = %reason, "创建搜索缓存目录失败");
        return;
    }
    match serde_json::to_string_pretty(items) {
        Ok(text) => {
            if let Err(reason) = crate::persist::write_atomic(&path, &text) {
                tracing::warn!(error = %reason, "写入搜索缓存失败");
            }
        }
        Err(reason) => tracing::warn!(error = %reason, "序列化搜索缓存失败"),
    }
}

/// 清除某来源的落盘候选（「重新搜索」时调用）。
pub fn clear(track: &Path, source_id: &str) {
    let path = items_path(track, source_id);
    if path.exists() {
        let _ = std::fs::remove_file(path);
    }
    let legacy = legacy_items_path(track, source_id);
    if legacy.exists() {
        let _ = std::fs::remove_file(legacy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_items_round_trip() {
        let items = vec![
            CachedItem {
                title: "不凡2024".into(),
                artist: "王铮亮".into(),
                album: String::new(),
                source: "kugou".into(),
                cover_url: "https://example.com/c.jpg".into(),
                text: String::new(),
                word_lyric: false,
                score: 100,
            },
            CachedItem {
                title: "不凡2024".into(),
                source: "qqmusic".into(),
                text: "[00:00.000]<00:00.000>不".into(),
                word_lyric: true,
                score: 99,
                ..Default::default()
            },
        ];
        let text = serde_json::to_string(&items).unwrap();
        let back: Vec<CachedItem> = serde_json::from_str(&text).unwrap();
        assert_eq!(back.len(), 2);
        assert!(back[1].word_lyric);
        assert_eq!(back[0].score, 100);
    }

    #[test]
    fn cache_path_is_per_source() {
        // 信息与歌词统一后，缓存按曲目 + 来源分目录，不再有 info/lyric 之分。
        let root = std::env::temp_dir().join(format!("rmp_cache_path_test_{}", std::process::id()));
        let path = root.join("song.mp3");
        save(&path, "kugou", &[]);
        let p = items_path(&path, "kugou");
        assert!(
            p.to_string_lossy().contains("search"),
            "路径为 {}",
            p.display()
        );
        assert!(
            p.to_string_lossy().ends_with("kugou.json"),
            "路径为 {}",
            p.display()
        );
        clear(&path, "kugou");
    }
}
