//! 功能优先的缓存目录布局。
//!
//! 一级目录 = 功能（info / lyrics / artwork / search / recom / ranking / stats），
//! 二级目录 = 曲目身份名（`<歌手> - <歌名> - <秒>`，仅冲突时追加 8 位短哈希），
//! 文件名 = 类型后缀（info.toml / match-hits.json / source.lrc / parsed.json …）。
//!
//! 曲目绝对路径是唯一身份；[`Catalog`] 保存「可读名 ↔ 路径」的索引，
//! 全局只有 `catalog.json` 一个索引文件，启动读一次、变更时写一次。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 功能一级目录（随机权重是队列级单文件，单列）。
pub const FEATURE_DIRS: [&str; 7] = [
    "info", "lyrics", "artwork", "search", "recom", "ranking", "stats",
];

/// 写进缓存根的人可读说明。
pub const MANIFEST: &str = "\
# 韵律Music 缓存目录说明

本目录只放**可重建的缓存**，用户资料（喜欢 / 歌单 / 最近播放 / 收听历史 / 播放次数 /
歌词偏移）在 `../library.toml`，偏好在 `../config.toml`，不随缓存清理删除。

- `info/<曲目>/`：曲目信息与匹配记忆。`info.toml` 是匹配得到的信息；
  `match-hits.json`、`mapping.json` 是该曲目的歌词命中与人工映射。
- `lyrics/<曲目>/`：`source.lrc` 是带项目文件头的歌词原件，`parsed.json` 是解析时间轴。
- `artwork/<曲目>/`：`original.jpg`、`cover-60/240/640.jpg`、`colors.json`。
- `search/<曲目>/<来源>.json`：该曲目在对应来源的搜索候选。
- `recom/`：每日 / 猜你喜欢 / 大家都在听 / 新歌推荐，一卡一文件。
- `ranking/`：口味画像、热度排序与每首歌的派生因子，一语义一文件。
- `stats/`：概览 / 歌曲 / 歌手 / 专辑 / 歌单，一维度一文件。
- `shuffle.json`：当前播放队列的随机权重（队列级整体）。
- `catalog.json`：可读名到曲目路径的唯一全局索引。

清理某一类缓存只删对应功能目录；用户资料不在清理范围内。
";

/// 清洗文件名非法字符，保留中日韩文字与常见标点。
pub fn sanitize(value: &str) -> String {
    value
        .trim()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect::<String>()
        .chars()
        .take(80)
        .collect()
}

/// 曲目目录名：`<歌手> - <歌名> - <秒>`；元数据缺失时用传入的 key 兜底。
pub fn identity(artist: &str, title: &str, duration_secs: u32, key: &str) -> String {
    let artist = sanitize(artist);
    let title = sanitize(title);
    if artist.is_empty() || title.is_empty() {
        return format!(
            "未知曲目 - {}",
            sanitize(key).chars().take(24).collect::<String>()
        );
    }
    format!("{artist} - {title} - {duration_secs}")
}

/// 从匹配缓存键反推可读身份名：`标题|歌手|专辑|秒::来源`。
pub fn identity_from_key(key: &str) -> String {
    let head = key.split("::").next().unwrap_or(key);
    let parts: Vec<&str> = head.split('|').collect();
    if parts.len() >= 4 {
        let secs = parts[3].parse::<u32>().unwrap_or(0);
        identity(
            parts.get(1).copied().unwrap_or(""),
            parts.first().copied().unwrap_or(""),
            secs,
            key,
        )
    } else {
        format!(
            "未知曲目 - {}",
            sanitize(key).chars().take(24).collect::<String>()
        )
    }
}

/// 短哈希：仅在同名曲目冲突时追加，正常目录名保持可读。
fn short_hash(path: &Path) -> String {
    let text = path.to_string_lossy().to_lowercase();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    format!("{hash:08x}")
}

/// 索引中的一首曲目。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub identity: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_secs: u32,
}

/// 可读名 ↔ 曲目路径索引。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub tracks: BTreeMap<String, CatalogEntry>,
}

impl Catalog {
    pub fn path(root: &Path) -> PathBuf {
        root.join("catalog.json")
    }

    pub fn load(root: &Path) -> Self {
        let Some(text) = crate::persist::read_text(&Self::path(root)) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_else(|reason| {
            tracing::warn!(error = %reason, "缓存目录索引损坏，将重建");
            Self::default()
        })
    }

    pub fn save(&self, root: &Path) {
        if let Ok(text) = serde_json::to_string_pretty(self)
            && let Err(reason) = crate::persist::write_atomic(&Self::path(root), &text)
        {
            tracing::warn!(error = %reason, "写入缓存目录索引失败");
        }
    }

    /// 登记曲目并返回身份名。同名不同路径时追加短哈希，避免串目录。
    pub fn resolve(
        &mut self,
        path: &Path,
        artist: &str,
        title: &str,
        album: &str,
        duration_ms: u32,
        key: &str,
    ) -> String {
        let path_key = path.to_string_lossy().into_owned();
        let secs = duration_ms / 1000;
        let base = identity(artist, title, secs, key);
        if let Some(entry) = self.tracks.get(&path_key) {
            // 元数据变化后沿用旧身份名，避免缓存目录改名造成命中丢失。
            return entry.identity.clone();
        }
        let mut name = base.clone();
        if self.tracks.values().any(|entry| entry.identity == name) {
            name = format!("{base}-{}", short_hash(path));
        }
        self.tracks.insert(
            path_key,
            CatalogEntry {
                identity: name.clone(),
                title: title.to_string(),
                artist: artist.to_string(),
                album: album.to_string(),
                duration_secs: secs,
            },
        );
        name
    }

    /// 只读查询；未登记时按当前元数据推导（不写索引）。
    pub fn identity_for(&self, path: &Path, artist: &str, title: &str, duration_ms: u32) -> String {
        let key = crate::media::artifacts::key(path);
        self.tracks
            .get(&path.to_string_lossy().into_owned())
            .map(|entry| entry.identity.clone())
            .unwrap_or_else(|| identity(artist, title, duration_ms / 1000, &key))
    }
}

/// 确保功能目录骨架存在，并写入说明文件。
pub fn ensure_layout(root: &Path) {
    for dir in FEATURE_DIRS {
        let _ = std::fs::create_dir_all(root.join(dir));
    }
    let _ = std::fs::create_dir_all(root.join("ranking").join("factors"));
    let manifest = root.join("CACHE-MANIFEST.md");
    if !manifest.exists() {
        let _ = crate::persist::write_atomic(&manifest, MANIFEST);
    }
}

// ---------------------------------------------------------------- 路径助手

pub fn info_dir(root: &Path, id: &str) -> PathBuf {
    root.join("info").join(id)
}
pub fn info_path(root: &Path, id: &str) -> PathBuf {
    info_dir(root, id).join("info.toml")
}
pub fn match_hits_path(root: &Path, id: &str) -> PathBuf {
    info_dir(root, id).join("match-hits.json")
}
pub fn mapping_path(root: &Path, id: &str) -> PathBuf {
    info_dir(root, id).join("mapping.json")
}

pub fn lyrics_dir(root: &Path, id: &str) -> PathBuf {
    root.join("lyrics").join(id)
}
pub fn source_lrc_path(root: &Path, id: &str) -> PathBuf {
    lyrics_dir(root, id).join("source.lrc")
}
pub fn parsed_path(root: &Path, id: &str) -> PathBuf {
    lyrics_dir(root, id).join("parsed.json")
}

pub fn art_dir(root: &Path, id: &str) -> PathBuf {
    root.join("artwork").join(id)
}
pub fn original_cover_path(root: &Path, id: &str) -> PathBuf {
    art_dir(root, id).join("original.jpg")
}
pub fn cover_path(root: &Path, id: &str, tier: u32) -> PathBuf {
    art_dir(root, id).join(format!("cover-{tier}.jpg"))
}
pub fn colors_path(root: &Path, id: &str) -> PathBuf {
    art_dir(root, id).join("colors.json")
}

pub fn search_dir(root: &Path, id: &str) -> PathBuf {
    root.join("search").join(id)
}
pub fn search_path(root: &Path, id: &str, source: &str) -> PathBuf {
    search_dir(root, id).join(format!("{source}.json"))
}

/// 推荐卡名：每日 / 猜你喜欢 / 大家都在听 / 新歌推荐。
pub const RECOM_CARDS: [&str; 4] = ["daily", "guess-like", "also-listen", "new-songs"];
pub fn recom_path(root: &Path, card: &str) -> PathBuf {
    root.join("recom").join(format!("{card}.json"))
}

pub fn ranking_path(root: &Path, name: &str) -> PathBuf {
    root.join("ranking").join(format!("{name}.json"))
}
pub fn factors_path(root: &Path, id: &str) -> PathBuf {
    root.join("ranking")
        .join("factors")
        .join(id)
        .join("factors.json")
}

/// 统计维度：概览 / 歌曲 / 歌手 / 专辑 / 歌单。
pub const STATS_DIMS: [&str; 5] = ["overview", "songs", "artists", "albums", "playlists"];
pub fn stats_path(root: &Path, dim: &str) -> PathBuf {
    root.join("stats").join(format!("{dim}.json"))
}

pub fn shuffle_path(root: &Path) -> PathBuf {
    root.join("shuffle.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_readable_and_sanitized() {
        let name = identity("周杰伦", "稻香:现场", 223, "abc");
        assert_eq!(name, "周杰伦 - 稻香_现场 - 223");
        assert_eq!(identity("", "稻香", 223, "deadbeef"), "未知曲目 - deadbeef");
    }

    #[test]
    fn catalog_keeps_stable_identity_and_resolves_collision() {
        let a = Path::new("D:/music/a/晴天.flac");
        let b = Path::new("D:/music/b/晴天.flac");
        let mut catalog = Catalog::default();
        let first = catalog.resolve(a, "周杰伦", "晴天", "叶惠美", 269_000, "key-a");
        let second = catalog.resolve(b, "周杰伦", "晴天", "叶惠美", 269_000, "key-b");
        assert_eq!(first, "周杰伦 - 晴天 - 269");
        assert_ne!(first, second);
        assert!(second.starts_with(&first));
        // 元数据变化后仍沿用旧身份，缓存不改名。
        assert_eq!(
            catalog.resolve(a, "Jay", "晴天(instrumental)", "", 200_000, "key-a"),
            first
        );
    }

    #[test]
    fn layout_paths_are_feature_first() {
        let root = Path::new("cache");
        assert_eq!(
            match_hits_path(root, "周杰伦 - 晴天 - 269"),
            root.join("info")
                .join("周杰伦 - 晴天 - 269")
                .join("match-hits.json")
        );
        assert_eq!(
            cover_path(root, "周杰伦 - 晴天 - 269", 240),
            root.join("artwork")
                .join("周杰伦 - 晴天 - 269")
                .join("cover-240.jpg")
        );
        assert_eq!(
            stats_path(root, "artists"),
            root.join("stats").join("artists.json")
        );
    }

    #[test]
    fn catalog_round_trip_and_layout_creation() {
        let root = std::env::temp_dir().join(format!(
            "rmp_layout_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        ensure_layout(&root);
        for dir in FEATURE_DIRS {
            assert!(root.join(dir).is_dir(), "缺少 {dir}");
        }
        assert!(root.join("CACHE-MANIFEST.md").is_file());
        let mut catalog = Catalog::default();
        catalog.resolve(
            Path::new("D:/music/a.flac"),
            "李敖",
            "对你说",
            "专辑",
            242_000,
            "key",
        );
        catalog.save(&root);
        let loaded = Catalog::load(&root);
        assert_eq!(loaded.tracks.len(), 1);
        assert_eq!(
            loaded.identity_for(Path::new("D:/music/a.flac"), "李敖", "对你说", 242_000),
            "李敖 - 对你说 - 242"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
