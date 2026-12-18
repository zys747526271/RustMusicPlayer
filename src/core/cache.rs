//! 缓存治理（UI-117）。
//!
//! 所有衍生数据统一落在应用根目录下：
//! - `data/artwork/<key>/cover.*`：歌手 / 专辑 / 单曲封面图；
//! - `data/artwork/<key>/lyrics.lrc`：已匹配歌词；
//! - `data/artwork/<key>/meta.toml`：在线匹配元数据覆盖；
//! - `data/match_cache.toml`：搜索映射与歌词文本缓存；
//! - `data/library.toml`：资料库（含过期最近播放、死链等无效数据）。
//!
//! 本模块扫描各类占用（文件数 + 字节数），并提供逐类清理动作。
//! 扫描/清理接受显式根目录，便于单元测试在临时目录里跑，绝不触碰真实资料。

use std::path::Path;

/// 缓存分类
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CacheKind {
    /// 过期最近播放（30 天未听 / 指向已删除文件）
    StaleRecent,
    /// 元数据覆盖（artwork/meta.toml + library.toml 的 overrides）
    Metadata,
    /// 歌手 / 专辑 / 单曲封面图
    CoverArt,
    /// 已匹配歌词（artwork/lyrics.lrc + 匹配缓存文本）
    MatchedLyrics,
    /// 无效数据（死链、孤儿 artwork 目录）
    InvalidData,
}

impl CacheKind {
    pub const ALL: [CacheKind; 5] = [
        Self::StaleRecent,
        Self::Metadata,
        Self::CoverArt,
        Self::MatchedLyrics,
        Self::InvalidData,
    ];

    /// 面向用户的分类名
    pub fn label(self) -> &'static str {
        match self {
            Self::StaleRecent => "过期最近播放",
            Self::Metadata => "元数据覆盖",
            Self::CoverArt => "封面图缓存",
            Self::MatchedLyrics => "已匹配歌词",
            Self::InvalidData => "无效数据",
        }
    }

    /// 这类缓存的内容说明
    pub fn description(self) -> &'static str {
        match self {
            Self::StaleRecent => "30 天前的播放记录，以及指向已删除歌曲的条目",
            Self::Metadata => "在线匹配写下的标题 / 歌手 / 专辑覆盖（不改原音乐文件）",
            Self::CoverArt => "data/artwork 下解码缓存的封面图",
            Self::MatchedLyrics => "匹配下载的 .lrc 歌词与搜索映射缓存",
            Self::InvalidData => "已失效的链接曲目与没有对应歌曲的孤儿缓存目录",
        }
    }

    /// 清理影响，逐类明示
    pub fn impact(self) -> &'static str {
        match self {
            Self::StaleRecent => "最近播放列表变短；曲库、歌单不受影响",
            Self::Metadata => "曲目信息回到音频文件内嵌标签；封面与歌词保留",
            Self::CoverArt => "下次显示封面需重新解码 / 下载，曲库不受影响",
            Self::MatchedLyrics => "匹配过的歌词需重新下载；已嵌入文件的歌词保留",
            Self::InvalidData => "仅清理死链与孤儿目录，不影响有效曲目",
        }
    }
}

/// 单类缓存占用
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CacheUsage {
    pub kind: CacheKind,
    /// 命中文件 / 条目数
    pub files: usize,
    /// 占用字节数（磁盘文件；纯资料条目按 0 计）
    pub bytes: u64,
}

/// 递归统计目录里符合谓词的文件数与字节数。
pub fn measure_files<F: Fn(&Path) -> bool>(dir: &Path, accept: &F) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (n, b) = measure_files(&path, accept);
            files += n;
            bytes += b;
        } else if path.is_file() && accept(&path) {
            files += 1;
            bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (files, bytes)
}

fn is_cover(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp")
    )
}

fn is_lyric(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
}

fn is_meta(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("meta.toml"))
}

/// 扫描磁盘缓存：封面 / 歌词 / 元数据文件占用。
/// 传入统一缓存根（`data/artwork`）与匹配缓存文件（`data/match_cache.toml`）。
pub fn scan_disk(artwork_dir: &Path, match_cache: &Path) -> Vec<CacheUsage> {
    let (cover_files, cover_bytes) = measure_files(artwork_dir, &is_cover);
    let (lyric_files, lyric_bytes) = measure_files(artwork_dir, &is_lyric);
    let (meta_files, meta_bytes) = measure_files(artwork_dir, &is_meta);
    let match_bytes = std::fs::metadata(match_cache).map(|m| m.len()).unwrap_or(0);
    let match_files = if match_bytes > 0 { 1 } else { 0 };
    vec![
        CacheUsage {
            kind: CacheKind::CoverArt,
            files: cover_files,
            bytes: cover_bytes,
        },
        CacheUsage {
            kind: CacheKind::MatchedLyrics,
            files: lyric_files + match_files,
            bytes: lyric_bytes + match_bytes,
        },
        CacheUsage {
            kind: CacheKind::Metadata,
            files: meta_files,
            bytes: meta_bytes,
        },
    ]
}

/// 删除目录下符合谓词的文件，返回（删除数，回收字节）。
pub fn remove_files<F: Fn(&Path) -> bool>(dir: &Path, accept: &F) -> (usize, u64) {
    let mut removed = 0usize;
    let mut reclaimed = 0u64;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let (n, b) = remove_files(&path, accept);
            removed += n;
            reclaimed += b;
        } else if path.is_file() && accept(&path) && std::fs::remove_file(&path).is_ok() {
            removed += 1;
            reclaimed += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (removed, reclaimed)
}

/// 清理封面图缓存。
pub fn clean_cover_art(artwork_dir: &Path) -> (usize, u64) {
    remove_files(artwork_dir, &is_cover)
}

/// 清理已匹配歌词（含匹配缓存文本）。
pub fn clean_matched_lyrics(artwork_dir: &Path, match_cache: &Path) -> (usize, u64) {
    let (n, b) = remove_files(artwork_dir, &is_lyric);
    if let Ok(len) = std::fs::metadata(match_cache).map(|m| m.len())
        && std::fs::remove_file(match_cache).is_ok()
    {
        return (n + 1, b + len);
    }
    (n, b)
}

/// 清理元数据覆盖文件。
pub fn clean_metadata_files(artwork_dir: &Path) -> (usize, u64) {
    remove_files(artwork_dir, &is_meta)
}

/// 回收空目录：artwork 下没有任何文件的子目录视为孤儿。
/// 返回删除的目录数。只删空目录，绝不递归删有内容的文件。
pub fn prune_empty_dirs(dir: &Path) -> usize {
    let mut removed = 0usize;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            removed += prune_empty_dirs(&path);
            if std::fs::read_dir(&path)
                .map(|mut it| it.next().is_none())
                .unwrap_or(false)
                && std::fs::remove_dir(&path).is_ok()
            {
                removed += 1;
            }
        }
    }
    removed
}

/// 把字节数格式化为可读大小（1024 进制）。
pub fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// 便于测试：在指定根构造一套最小缓存布局。
#[cfg(test)]
fn make_layout(root: &Path) -> std::path::PathBuf {
    let artwork = root.join("data").join("artwork");
    for key in ["a", "b"] {
        let dir = artwork.join(key);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"coverbytes").unwrap();
        std::fs::write(dir.join("lyrics.lrc"), b"[00:01.00]hi").unwrap();
        std::fs::write(dir.join("meta.toml"), b"title = \"x\"").unwrap();
    }
    std::fs::create_dir_all(artwork.join("orphan")).unwrap();
    std::fs::write(root.join("data").join("match_cache.toml"), b"cache").unwrap();
    artwork
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("rmp_cache_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn kind_metadata_is_complete() {
        assert_eq!(CacheKind::ALL.len(), 5);
        for kind in CacheKind::ALL {
            assert!(!kind.label().is_empty());
            assert!(!kind.description().is_empty());
            assert!(!kind.impact().is_empty());
        }
    }

    #[test]
    fn scan_counts_each_category() {
        let root = temp_root("scan");
        let artwork = make_layout(&root);
        let match_cache = root.join("data").join("match_cache.toml");
        let usage = scan_disk(&artwork, &match_cache);
        let cover = usage
            .iter()
            .find(|u| u.kind == CacheKind::CoverArt)
            .unwrap();
        assert_eq!(cover.files, 2);
        assert_eq!(cover.bytes, 10 * 2);
        let lyric = usage
            .iter()
            .find(|u| u.kind == CacheKind::MatchedLyrics)
            .unwrap();
        assert_eq!(lyric.files, 3, "两份 .lrc + 一份匹配缓存");
        let meta = usage
            .iter()
            .find(|u| u.kind == CacheKind::Metadata)
            .unwrap();
        assert_eq!(meta.files, 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clean_and_prune_empty_dirs() {
        let root = temp_root("clean");
        let artwork = make_layout(&root);
        let match_cache = root.join("data").join("match_cache.toml");
        let (n, _) = clean_cover_art(&artwork);
        assert_eq!(n, 2);
        assert_eq!(scan_disk(&artwork, &match_cache)[0].files, 0);
        let (n, _) = clean_matched_lyrics(&artwork, &match_cache);
        assert_eq!(n, 3);
        assert!(!match_cache.exists());
        let (n, _) = clean_metadata_files(&artwork);
        assert_eq!(n, 2);
        // 三类文件都被清掉后，a/b/orphan 三个子目录均为空，全部回收
        assert_eq!(prune_empty_dirs(&artwork), 3);
        assert!(!artwork.join("a").exists());
        assert!(!artwork.join("orphan").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn human_bytes_scales() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(2048), "2.0 KB");
        assert_eq!(human_bytes(1024 * 1024), "1.0 MB");
    }
}
