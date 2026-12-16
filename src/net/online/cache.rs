//! 跨会话的匹配缓存：歌词缓存 + 人工确认的搜索映射。
//!
//! 借鉴 BetterLyrics 的两个机制：
//! 1. 歌词缓存：同一首歌再次自动匹配时直接命中，不再请求网络；
//! 2. 搜索映射：人工在匹配窗口确认「哪条候选是对的」后记住修正后的标题 / 艺术家 / 来源，
//!    下次自动匹配按修正后的信息搜索，并在命中过的来源里优先尝试。
//!
//! 数据落在 `data/match_cache.toml`。`Store` 可注入内存或临时文件，便于单元测试不碰真实数据。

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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct CacheFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    lyrics: BTreeMap<String, LyricRecord>,
    #[serde(default)]
    mappings: BTreeMap<String, MappingRecord>,
}

const CACHE_VERSION: u32 = 2;

pub struct Store {
    path: Option<PathBuf>,
    data: Mutex<CacheFile>,
}

static GLOBAL: OnceLock<Store> = OnceLock::new();

pub(crate) fn global() -> &'static Store {
    GLOBAL.get_or_init(|| Store::open(Some(path())))
}

pub(crate) fn path() -> PathBuf {
    crate::paths::data_dir().join("match_cache.toml")
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn load(path: &Path) -> CacheFile {
    let Ok(text) = std::fs::read_to_string(path) else {
        return CacheFile::default();
    };
    match toml::from_str::<CacheFile>(&text) {
        Ok(mut data) => {
            data.version = CACHE_VERSION;
            data
        }
        Err(reason) => {
            tracing::warn!(error = %reason, "匹配缓存解析失败，将重新建立");
            CacheFile::default()
        }
    }
}

impl Store {
    pub(crate) fn open(path: Option<PathBuf>) -> Self {
        let data = path.as_deref().map(load).unwrap_or_default();
        Self {
            path,
            data: Mutex::new(data),
        }
    }

    /// 内存存储：单元测试与临时会话使用，不落盘。
    #[cfg(test)]
    pub(crate) fn memory() -> Self {
        Self::open(None)
    }

    #[cfg(test)]
    pub(crate) fn temp(name: &str) -> (Self, PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "rhythm_match_cache_{}_{}_{}.toml",
            std::process::id(),
            name,
            now_secs()
        ));
        let _ = std::fs::remove_file(&path);
        (Self::open(Some(path.clone())), path)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheFile> {
        self.data.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn flush(&self, data: &CacheFile) {
        let Some(target) = self.path.as_ref() else {
            return;
        };
        let Some(parent) = target.parent() else {
            return;
        };
        if let Err(reason) = std::fs::create_dir_all(parent) {
            tracing::warn!(error = %reason, "创建匹配缓存目录失败");
            return;
        }
        let temp = target.with_extension("toml.tmp");
        let mut out = data.clone();
        out.version = CACHE_VERSION;
        match toml::to_string_pretty(&out) {
            Ok(text) => {
                if let Err(reason) = std::fs::write(&temp, text) {
                    tracing::warn!(error = %reason, "写入匹配缓存失败");
                    return;
                }
                if let Err(reason) = std::fs::rename(&temp, target) {
                    tracing::warn!(error = %reason, "替换匹配缓存失败");
                }
            }
            Err(reason) => tracing::warn!(error = %reason, "序列化匹配缓存失败"),
        }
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
        let entry = data.lyrics.entry(key).or_default();
        entry.title = title.to_string();
        entry.artist = artist.to_string();
        entry.album = album.to_string();
        entry.duration_ms = query.duration_ms;
        entry.score = score;
        entry.text = text.trim().to_string();
        entry.at = now_secs();
        entry.hits = entry.hits.saturating_add(1);
        self.flush(&data);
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
        let entry = data.mappings.entry(key).or_default();
        entry.original_title = query.title.clone();
        entry.original_artist = query.artist.clone();
        entry.original_album = query.album.clone();
        entry.title = title.to_string();
        entry.artist = artist.to_string();
        entry.album = album.to_string();
        entry.source = source.id().to_string();
        entry.pure_music = false;
        self.flush(&data);
    }

    pub(crate) fn mark_pure_music(&self, query: &Query) {
        let mut data = self.lock();
        let key = Self::mapping_key(query);
        let entry = data.mappings.entry(key).or_default();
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
        self.flush(&data);
    }

    pub(crate) fn forget(&self, query: &Query) {
        let mut data = self.lock();
        if data.mappings.remove(&Self::mapping_key(query)).is_some() {
            self.flush(&data);
        }
    }

    pub(crate) fn clear(&self) {
        let mut data = self.lock();
        *data = CacheFile {
            version: CACHE_VERSION,
            ..Default::default()
        };
        self.flush(&data);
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
    fn persists_to_disk_and_reloads() {
        let (store, path) = Store::temp("roundtrip");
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
        drop(store);

        let reopened = Store::open(Some(path.clone()));
        let mapping = reopened.mapping(&query).unwrap();
        assert_eq!(mapping.source, "qqmusic");
        assert_eq!(reopened.lyric(&query, Source::QQMusic).unwrap().score, 88);
        reopened.clear();
        assert_eq!(reopened.summary(), (0, 0));
        let _ = std::fs::remove_file(path);
    }
}
