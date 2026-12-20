//! 跨会话的匹配缓存：歌词命中 + 人工确认的搜索映射。
//!
//! 采用方案 B：按曲目分文件，落在 `<缓存根>/info/<曲目>/match-hits.json` 与
//! `mapping.json`。全局单文件（旧 `data/match_cache.toml`）只在首次启动时只读兼容，
//! 不再重写：每次匹配只写当前曲目约几 KB，一处损坏也只影响一首歌。
//!
//! `Store` 可注入内存或临时目录，便于单元测试不碰真实数据。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::model::{Query, Source};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LyricRecord {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u32,
    #[serde(default)]
    pub score: u8,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub at: u64,
    #[serde(default)]
    pub hits: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MappingRecord {
    #[serde(default)]
    pub original_title: String,
    #[serde(default)]
    pub original_artist: String,
    #[serde(default)]
    pub original_album: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    /// 稳定来源 id（`qqmusic` / `netease`…）；兼容旧版中文来源名。
    #[serde(default)]
    pub source: String,
    /// 标记为纯音乐：之后自动匹配直接跳过。
    #[serde(default)]
    pub pure_music: bool,
}

impl MappingRecord {
    /// 把人工映射应用到查询；空字段保持原值。
    pub fn apply(&self, query: &Query) -> Query {
        Query {
            title: if self.title.is_empty() {
                query.title.clone()
            } else {
                self.title.clone()
            },
            artist: if self.artist.is_empty() {
                query.artist.clone()
            } else {
                self.artist.clone()
            },
            album: if self.album.is_empty() {
                query.album.clone()
            } else {
                self.album.clone()
            },
            duration_ms: query.duration_ms,
        }
    }

    pub fn preferred_source(&self) -> Option<Source> {
        Source::parse_stored(&self.source)
    }
}

/// 单个曲目的歌词命中文件。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct TrackHits {
    #[serde(default)]
    entries: BTreeMap<String, LyricRecord>,
}

/// 单个曲目的人工映射文件。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct TrackMapping {
    #[serde(default)]
    key: String,
    #[serde(default)]
    record: MappingRecord,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    lyrics: BTreeMap<String, LyricRecord>,
    #[serde(default)]
    mappings: BTreeMap<String, MappingRecord>,
}

const CACHE_VERSION: u32 = 3;

pub struct Store {
    /// 固定根目录（测试用）；None 表示每次都取运行时缓存根，支持设置页改目录。
    root: Option<PathBuf>,
    memory_only: bool,
    data: Mutex<CacheFile>,
}

static GLOBAL: OnceLock<Store> = OnceLock::new();

pub(crate) fn global() -> &'static Store {
    GLOBAL.get_or_init(|| Store::open(None, false))
}

/// 旧版全局匹配缓存路径：仅用于首次启动的只读兼容。
pub(crate) fn legacy_path() -> PathBuf {
    crate::paths::data_dir().join("match_cache.toml")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

/// 读取按曲目分文件的匹配记忆；为空时再尝试旧全局文件（只读）。
fn load(root: &Path) -> CacheFile {
    let mut out = CacheFile {
        version: CACHE_VERSION,
        ..Default::default()
    };
    let info = root.join("info");
    if let Ok(entries) = std::fs::read_dir(&info) {
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if let Some(text) = crate::persist::read_text(&dir.join("match-hits.json")) {
                match serde_json::from_str::<TrackHits>(&text) {
                    Ok(hits) => out.lyrics.extend(hits.entries),
                    Err(reason) => tracing::warn!(dir = name, error = %reason, "曲目歌词命中损坏"),
                }
            }
            if let Some(text) = crate::persist::read_text(&dir.join("mapping.json")) {
                match serde_json::from_str::<TrackMapping>(&text) {
                    Ok(item) if !item.key.is_empty() => {
                        out.mappings.insert(item.key, item.record);
                    }
                    Ok(_) => {}
                    Err(reason) => tracing::warn!(dir = name, error = %reason, "曲目映射损坏"),
                }
            }
        }
    }
    if out.lyrics.is_empty() && out.mappings.is_empty() {
        let legacy = legacy_path();
        if let Some(text) = crate::persist::read_text(&legacy)
            && let Ok(mut old) = toml::from_str::<CacheFile>(&text)
        {
            old.version = CACHE_VERSION;
            out = old;
            tracing::info!(
                count = out.lyrics.len() + out.mappings.len(),
                "兼容读取旧匹配缓存"
            );
        }
    }
    out
}

impl Store {
    pub(crate) fn open(root: Option<PathBuf>, memory_only: bool) -> Self {
        let data = if memory_only {
            CacheFile {
                version: CACHE_VERSION,
                ..Default::default()
            }
        } else {
            load(&root.clone().unwrap_or_else(crate::cache::root))
        };
        Self {
            root,
            memory_only,
            data: Mutex::new(data),
        }
    }

    fn cache_root(&self) -> PathBuf {
        self.root
            .clone()
            .filter(|_| !self.memory_only)
            .unwrap_or_else(crate::cache::root)
    }

    /// 内存存储：单元测试与临时会话使用，不落盘。
    #[cfg(test)]
    pub(crate) fn memory() -> Self {
        Self::open(None, true)
    }

    #[cfg(test)]
    pub(crate) fn temp(name: &str) -> (Self, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "rhythm_match_cache_{}_{}_{}",
            std::process::id(),
            name,
            now_secs()
        ));
        let _ = std::fs::remove_dir_all(&path);
        let _ = std::fs::create_dir_all(&path);
        (Self::open(Some(path.clone()), false), path)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheFile> {
        self.data.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// 只重写当前曲目的命中文件，不触碰其它曲目。
    fn flush_hits(&self, identity: &str, data: &CacheFile) {
        if self.memory_only {
            return;
        }
        let entries: BTreeMap<_, _> = data
            .lyrics
            .iter()
            .filter(|(key, _)| crate::cache_layout::identity_from_key(key) == identity)
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let target = crate::cache_layout::match_hits_path(&self.cache_root(), identity);
        if entries.is_empty() {
            let _ = std::fs::remove_file(&target);
            return;
        }
        if let Ok(text) = serde_json::to_string_pretty(&TrackHits { entries })
            && let Err(reason) = crate::persist::write_atomic(&target, &text)
        {
            tracing::warn!(error = %reason, "写入曲目歌词命中失败");
        }
    }

    /// 只重写当前曲目的映射文件。
    fn flush_mapping(&self, identity: &str, key: &str, data: &CacheFile) {
        if self.memory_only {
            return;
        }
        let target = crate::cache_layout::mapping_path(&self.cache_root(), identity);
        let Some(record) = data.mappings.get(key) else {
            let _ = std::fs::remove_file(&target);
            return;
        };
        let item = TrackMapping {
            key: key.to_string(),
            record: record.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&item)
            && let Err(reason) = crate::persist::write_atomic(&target, &text)
        {
            tracing::warn!(error = %reason, "写入曲目匹配映射失败");
        }
    }

    /// 命中文件与映射文件必须落在同一曲目目录，身份名统一从查询推导。
    fn identity_for_query(query: &Query) -> String {
        crate::cache_layout::identity(
            &query.artist,
            &query.title,
            query.duration_ms / 1000,
            &query.cache_key(),
        )
    }

    fn lyric_key(query: &Query, source: Source) -> String {
        format!("{}::{}", query.cache_key(), source.id())
    }

    fn mapping_key(query: &Query) -> String {
        query.mapping_key()
    }

    pub(crate) fn lyric(&self, query: &Query, source: Source) -> Option<LyricRecord> {
        let data = self.lock();
        data.lyrics.get(&Self::lyric_key(query, source)).cloned()
    }

    // 缓存字段来自查询 / 候选与歌词正文，拆结构体反而增加调用方噪声。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn put_lyric(
        &self,
        query: &Query,
        source: Source,
        title: &str,
        artist: &str,
        album: &str,
        score: u8,
        text: &str,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let mut data = self.lock();
        let key = Self::lyric_key(query, source);
        let identity = Self::identity_for_query(query);
        let entry = data.lyrics.entry(key).or_default();
        entry.title = title.to_string();
        entry.artist = artist.to_string();
        entry.album = album.to_string();
        entry.duration_ms = query.duration_ms;
        entry.score = score;
        entry.text = text.trim().to_string();
        entry.at = now_secs();
        entry.hits = entry.hits.saturating_add(1);
        self.flush_hits(&identity, &data);
    }

    pub(crate) fn mapping(&self, query: &Query) -> Option<MappingRecord> {
        let data = self.lock();
        data.mappings.get(&Self::mapping_key(query)).cloned()
    }

    pub(crate) fn remember_mapping(
        &self,
        query: &Query,
        title: &str,
        artist: &str,
        album: &str,
        source: Source,
    ) {
        let mut data = self.lock();
        let key = Self::mapping_key(query);
        let identity = Self::identity_for_query(query);
        let entry = data.mappings.entry(key.clone()).or_default();
        entry.original_title = query.title.clone();
        entry.original_artist = query.artist.clone();
        entry.original_album = query.album.clone();
        entry.title = title.to_string();
        entry.artist = artist.to_string();
        entry.album = album.to_string();
        entry.source = source.id().to_string();
        entry.pure_music = false;
        self.flush_mapping(&identity, &key, &data);
    }

    #[allow(dead_code)]
    pub(crate) fn mark_pure_music(&self, query: &Query) {
        let mut data = self.lock();
        let key = Self::mapping_key(query);
        let identity = Self::identity_for_query(query);
        let entry = data.mappings.entry(key.clone()).or_default();
        entry.original_title = query.title.clone();
        entry.original_artist = query.artist.clone();
        entry.original_album = query.album.clone();
        if entry.title.is_empty() {
            entry.title = query.title.clone();
        }
        if entry.artist.is_empty() {
            entry.artist = query.artist.clone();
        }
        entry.pure_music = true;
        self.flush_mapping(&identity, &key, &data);
    }

    #[allow(dead_code)]
    pub(crate) fn forget(&self, query: &Query) {
        let mut data = self.lock();
        let key = Self::mapping_key(query);
        let identity = Self::identity_for_query(query);
        if data.mappings.remove(&key).is_some() {
            self.flush_mapping(&identity, &key, &data);
        }
    }

    pub(crate) fn clear(&self) {
        let mut data = self.lock();
        *data = CacheFile {
            version: CACHE_VERSION,
            ..Default::default()
        };
        if !self.memory_only {
            let info = self.cache_root().join("info");
            if let Ok(entries) = std::fs::read_dir(&info) {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    if !dir.is_dir() {
                        continue;
                    }
                    let _ = std::fs::remove_file(dir.join("match-hits.json"));
                    let _ = std::fs::remove_file(dir.join("mapping.json"));
                }
            }
        }
    }

    pub(crate) fn summary(&self) -> (usize, usize) {
        let data = self.lock();
        (data.lyrics.len(), data.mappings.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyric_and_mapping_round_trip_in_memory() {
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        store.remember_mapping(&query, "稻香", "周杰伦", "魔杰座", Source::Netease);
        store.put_lyric(
            &query,
            Source::Netease,
            "稻香",
            "周杰伦",
            "魔杰座",
            92,
            "[00:01.00]hi",
        );
        let mapping = store.mapping(&query).unwrap();
        assert_eq!(mapping.preferred_source(), Some(Source::Netease));
        assert_eq!(mapping.apply(&query).album, "魔杰座");
        let lyric = store.lyric(&query, Source::Netease).unwrap();
        assert_eq!(lyric.text, "[00:01.00]hi");
        assert!(store.lyric(&query, Source::QQMusic).is_none());
        assert_eq!(store.summary(), (1, 1));
    }

    #[test]
    fn pure_music_and_forget() {
        let store = Store::memory();
        let query = Query::new("River Flows in You", "Yiruma");
        store.mark_pure_music(&query);
        assert!(store.mapping(&query).unwrap().pure_music);
        store.forget(&query);
        assert!(store.mapping(&query).is_none());
    }

    #[test]
    fn persists_per_track_and_reloads() {
        let (store, root) = Store::temp("roundtrip");
        let query = Query::new("晴天", "周杰伦");
        store.remember_mapping(&query, "晴天", "周杰伦", "叶惠美", Source::QQMusic);
        store.put_lyric(
            &query,
            Source::QQMusic,
            "晴天",
            "周杰伦",
            "叶惠美",
            88,
            "[00:02.00]故事的小黄花",
        );
        let id = Store::identity_for_query(&query);
        assert!(crate::cache_layout::match_hits_path(&root, &id).is_file());
        assert!(crate::cache_layout::mapping_path(&root, &id).is_file());
        drop(store);

        let reopened = Store::open(Some(root.clone()), false);
        let mapping = reopened.mapping(&query).unwrap();
        assert_eq!(mapping.source, "qqmusic");
        assert_eq!(reopened.lyric(&query, Source::QQMusic).unwrap().score, 88);
        reopened.clear();
        assert_eq!(reopened.summary(), (0, 0));
        assert!(!crate::cache_layout::match_hits_path(&root, &id).exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
