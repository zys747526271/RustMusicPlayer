//! 用户资料持久化：喜欢、最近播放、播放热度、歌单、链接曲目、元数据覆盖。
//!
//! 全部落在 `data/library.toml`，与 `config.toml`（界面偏好）分开，
//! 避免频繁写偏好时把收藏歌单一起重写。首次运行会把旧版 `data/favorites.txt` 迁移进来。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::core::heat::{self, TrackStats};
use crate::paths;

/// 一次有效收听事件：Unix 秒 + 实际收听秒数。
/// 仅保存窗口内的事件，供近 30 天多因子热度与统计聚合复用。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlayEvent {
    pub at: i64,
    pub listened: f32,
}

/// 首页推荐缓存：按自然日（本地日期 YYYY-MM-DD）固定，
/// 同一天重启不重算、不跳变。各字段存曲目 key（路径），与 likes 一同做路径搬迁。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecommendCache {
    /// 生成当天的本地日期；与今天不一致时刷新
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub daily: Vec<String>,
    #[serde(default)]
    pub guess_like: Vec<String>,
    #[serde(default)]
    pub also_listen: Vec<String>,
    #[serde(default)]
    pub new_songs: Vec<String>,
    #[serde(default)]
    pub most_played: Vec<String>,
    /// 大家都在听的刷新日期 / 随机种子。与三张卡的 `day` 独立，
    /// 点刷新只换这一块，不影响每日推荐 / 猜你喜欢 / 新歌推荐。
    #[serde(default)]
    pub most_played_day: String,
    #[serde(default)]
    pub most_played_seed: u64,
}

/// 自建收藏歌单
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Playlist {
    pub name: String,
    #[serde(default)]
    pub tracks: Vec<String>,
    /// 图标：空串表示「自动」（用列表里最新一首的封面），
    /// 否则是 `icons::Icon` 的语义名（note / heart / star / folder / mic / clock）。
    #[serde(default)]
    pub icon: String,
}

/// 在线匹配后写入的元数据覆盖（不修改音频标签文件）
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MetaOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub likes: Vec<String>,
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    /// 在线匹配得到的元数据覆盖（旧版本写在这里，新版本写 data/artwork）
    #[serde(default)]
    pub overrides: BTreeMap<String, MetaOverride>,
    /// 每首歌的播放次数，随机播放的热度权重来源（累计值，兼容旧资料）
    #[serde(default)]
    pub plays: BTreeMap<String, u32>,
    /// 近 30 天有效收听事件（Unix 秒 + 收听时长），热度/统计多因子共用
    #[serde(default)]
    pub history: BTreeMap<String, Vec<PlayEvent>>,
    /// 首页推荐结果缓存（按自然日固定）
    #[serde(default)]
    pub recommend_cache: RecommendCache,
    /// 每首歌独立的歌词时间偏移（秒）；没有条目的曲目沿用全局默认值。
    #[serde(default)]
    pub lyric_offsets: BTreeMap<String, f32>,
    /// 链接模式导入的曲目（不复制文件，只引用原路径）
    #[serde(default)]
    pub linked: Vec<String>,
    /// 写入这份资料时的应用根目录，用于整文件夹搬迁时重定位曲目路径。
    #[serde(default)]
    pub saved_root: Option<PathBuf>,
}

/// 最近播放保留条数
pub const RECENT_LIMIT: usize = 120;

fn relocate_vec(items: &mut [String], old: &Path, root: &Path) {
    for item in items {
        *item = paths::relocate_str(item, old, root);
    }
}

fn portable_vec(items: &mut [String], root: &Path) {
    for item in items {
        *item = paths::portable_str(item, root);
    }
}

fn relocate_keys<V>(map: BTreeMap<String, V>, old: &Path, root: &Path) -> BTreeMap<String, V> {
    map.into_iter()
        .map(|(key, value)| (paths::relocate_str(&key, old, root), value))
        .collect()
}

fn portable_keys<V>(map: BTreeMap<String, V>, root: &Path) -> BTreeMap<String, V> {
    map.into_iter()
        .map(|(key, value)| (paths::portable_str(&key, root), value))
        .collect()
}

/// 本地时区的自然日标识（YYYY-MM-DD）。推荐按此固定，跨天自动刷新。
pub fn today_key() -> String {
    use chrono::Local;
    Local::now().format("%Y-%m-%d").to_string()
}

impl RecommendCache {
    /// 对缓存内所有曲目 key 应用路径变换（保存压相对 / 读取还原绝对 / 搬迁）。
    fn map_paths(&mut self, transform: impl Fn(&mut String)) {
        for list in [
            &mut self.daily,
            &mut self.guess_like,
            &mut self.also_listen,
            &mut self.new_songs,
            &mut self.most_played,
        ] {
            for key in list.iter_mut() {
                transform(key);
            }
        }
    }
}

impl Store {
    pub fn path() -> PathBuf {
        paths::data_dir().join("library.toml")
    }

    pub fn load() -> Self {
        let path = Self::path();
        if let Some(text) = crate::persist::read_text(&path) {
            match toml::from_str::<Store>(&text) {
                Ok(mut store) => {
                    store.relocate_to_current_root();
                    return store;
                }
                Err(reason) => {
                    // 先隔离损坏原文，避免下次 save 直接覆盖掉可恢复的收藏 / 歌单。
                    tracing::error!(error = %reason, "library.toml 解析失败，使用空资料");
                    crate::persist::quarantine(&path);
                }
            }
        }
        Self::migrate_favorites()
    }

    fn relocate_to_current_root(&mut self) {
        let root = paths::app_root();
        let old = self.saved_root.clone();
        let moved = old.as_deref().is_some_and(|old| old != root);
        self.relocate_paths(old.as_deref(), &root);
        // 立刻落盘：下次搬迁以新根目录为基准，避免一直从最初的开发目录重定位。
        if moved {
            self.save();
        }
    }

    /// 可独立测试的迁移：只重写指向旧应用根的路径，用户自选的外部曲库保持原样。
    fn relocate_paths(&mut self, old: Option<&std::path::Path>, root: &std::path::Path) {
        if let Some(old) = old.filter(|old| *old != root) {
            relocate_vec(&mut self.likes, old, root);
            relocate_vec(&mut self.recent, old, root);
            relocate_vec(&mut self.linked, old, root);
            for playlist in &mut self.playlists {
                relocate_vec(&mut playlist.tracks, old, root);
            }
            self.plays = relocate_keys(std::mem::take(&mut self.plays), old, root);
            self.history = relocate_keys(std::mem::take(&mut self.history), old, root);
            self.recommend_cache
                .map_paths(|key| *key = paths::relocate_str(key, old, root));
            self.lyric_offsets = relocate_keys(std::mem::take(&mut self.lyric_offsets), old, root);
            self.overrides = relocate_keys(std::mem::take(&mut self.overrides), old, root);
            tracing::info!(from = %old.display(), to = %root.display(), "曲库资料路径已随应用目录迁移");
        }
        // 同根目录重启时，保存的相对路径同样要解析回绝对路径，否则喜欢/最近播放会失配。
        relocate_vec(&mut self.likes, root, root);
        relocate_vec(&mut self.recent, root, root);
        relocate_vec(&mut self.linked, root, root);
        for playlist in &mut self.playlists {
            relocate_vec(&mut playlist.tracks, root, root);
        }
        self.plays = relocate_keys(std::mem::take(&mut self.plays), root, root);
        self.history = relocate_keys(std::mem::take(&mut self.history), root, root);
        self.recommend_cache
            .map_paths(|key| *key = paths::relocate_str(key, root, root));
        self.lyric_offsets = relocate_keys(std::mem::take(&mut self.lyric_offsets), root, root);
        self.overrides = relocate_keys(std::mem::take(&mut self.overrides), root, root);
        self.saved_root = Some(root.to_path_buf());
    }

    /// 旧版 favorites.txt：每行一个路径。
    fn migrate_favorites() -> Self {
        let legacy = paths::data_dir().join("favorites.txt");
        let Some(text) = crate::text::read_file(&legacy) else {
            return Self::default();
        };
        let likes: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        if likes.is_empty() {
            return Self::default();
        }
        tracing::info!(count = likes.len(), "迁移旧版收藏歌单");
        Self {
            likes,
            ..Default::default()
        }
    }

    pub fn save(&self) {
        let path = Self::path();
        // 与 config 同样：内存保持绝对路径，落盘时应用内路径压成相对路径。
        let root = paths::app_root();
        let mut out = self.clone();
        portable_vec(&mut out.likes, &root);
        portable_vec(&mut out.recent, &root);
        portable_vec(&mut out.linked, &root);
        for playlist in &mut out.playlists {
            portable_vec(&mut playlist.tracks, &root);
        }
        out.plays = portable_keys(std::mem::take(&mut out.plays), &root);
        out.history = portable_keys(std::mem::take(&mut out.history), &root);
        out.recommend_cache
            .map_paths(|key| *key = paths::portable_str(key, &root));
        out.lyric_offsets = portable_keys(std::mem::take(&mut out.lyric_offsets), &root);
        out.overrides = portable_keys(std::mem::take(&mut out.overrides), &root);
        out.saved_root = Some(root);
        match toml::to_string_pretty(&out) {
            Ok(text) => {
                if let Err(reason) = crate::persist::write_atomic(&path, &text) {
                    tracing::error!(error = %reason, "写入 library.toml 失败");
                }
            }
            Err(reason) => tracing::error!(error = %reason, "序列化 library.toml 失败"),
        }
    }

    /// 记录最近播放：置顶去重，超出上限裁剪。
    pub fn push_recent(&mut self, path: &str) {
        self.recent.retain(|entry| entry != path);
        self.recent.insert(0, path.to_string());
        if self.recent.len() > RECENT_LIMIT {
            self.recent.truncate(RECENT_LIMIT);
        }
    }

    /// 播放开始：即时置顶「最近播放」。次数与时长不在此时计入，
    /// 而要等 `settle_listen` 在切歌 / 停止时按听满规则结算。
    pub fn record_play(&mut self, path: &str) {
        self.push_recent(path);
    }

    /// 结算一次收听会话：按 scrobble 规则判定，有效则写入近 30 天 history
    /// 并累加累计次数。返回本次是否计入。
    ///
    /// - 曲长 ≥ 30 秒：需听满一半；切歌试听前奏不计次、不计时长；
    /// - 曲长 < 30 秒：播放即计。
    pub fn settle_listen(
        &mut self,
        path: &str,
        track_secs: f32,
        listened_secs: f32,
        now: i64,
    ) -> bool {
        if !heat::is_valid_scrobble(track_secs, listened_secs) {
            return false;
        }
        let events = self.history.entry(path.to_string()).or_default();
        // 只保留窗口内事件，避免长期运行无限膨胀。
        events.retain(|event| event.at >= heat::window_start(now));
        events.push(PlayEvent {
            at: now,
            listened: listened_secs.max(0.0),
        });
        // 单曲事件上限保护：极端循环播放也不会撑爆资料文件。
        const MAX_EVENTS: usize = 512;
        if events.len() > MAX_EVENTS {
            let drop = events.len() - MAX_EVENTS;
            events.drain(..drop);
        }
        let counter = self.plays.entry(path.to_string()).or_insert(0);
        *counter = counter.saturating_add(1).min(100_000);
        true
    }

    /// 按近 30 天窗口聚合每首歌的统计（次数 / 时长 / 最近播放）。
    /// 热度算法与统计卡片共用这一份聚合结果。
    pub fn stats_within_window(&self, now: i64) -> BTreeMap<String, TrackStats> {
        let from = heat::window_start(now);
        let mut out = BTreeMap::new();
        for (path, events) in &self.history {
            let mut stats = TrackStats::default();
            for event in events.iter().filter(|event| event.at >= from) {
                stats.absorb(event.listened, event.at);
            }
            if stats.count > 0 {
                out.insert(path.clone(), stats);
            }
        }
        out
    }

    /// 当前 Unix 秒（供收听结算与窗口过滤使用）
    pub fn now_secs() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0)
    }

    /// 读取单曲歌词偏移；没有单独设置时回落到全局默认值。
    pub fn lyric_offset(&self, path: &Path, default: f32) -> f32 {
        self.lyric_offsets
            .get(&path.to_string_lossy().to_string())
            .copied()
            .unwrap_or(default)
    }

    /// 写入单曲歌词偏移；归零相当于清除该曲目的单独设置。
    pub fn set_lyric_offset(&mut self, path: &Path, value: f32) {
        let key = path.to_string_lossy().to_string();
        if value.abs() < 0.005 {
            self.lyric_offsets.remove(&key);
        } else {
            self.lyric_offsets.insert(key, value);
        }
    }

    /// 清空所有曲目的单独歌词偏移（设置页「全局重置」用）。
    pub fn clear_all_lyric_offsets(&mut self) {
        self.lyric_offsets.clear();
    }

    /// 切换喜欢状态，返回切换后的状态。
    pub fn toggle_like(&mut self, path: &str) -> bool {
        if let Some(index) = self.likes.iter().position(|entry| entry == path) {
            self.likes.remove(index);
            false
        } else {
            self.likes.insert(0, path.to_string());
            true
        }
    }

    pub fn is_liked(&self, path: &str) -> bool {
        self.likes.iter().any(|entry| entry == path)
    }

    /// 新建歌单，名称重复时自动追加序号。
    pub fn create_playlist(&mut self, name: &str) -> usize {
        let base = if name.trim().is_empty() {
            "新建歌单"
        } else {
            name.trim()
        };
        let mut candidate = base.to_string();
        let mut suffix = 2;
        while self.playlists.iter().any(|list| list.name == candidate) {
            candidate = format!("{base} {suffix}");
            suffix += 1;
        }
        self.playlists.push(Playlist {
            name: candidate,
            tracks: Vec::new(),
            icon: String::new(),
        });
        self.playlists.len() - 1
    }

    /// 删除歌单，返回被删除的列表。
    pub fn delete_playlist(&mut self, index: usize) -> Option<Playlist> {
        if index >= self.playlists.len() {
            return None;
        }
        Some(self.playlists.remove(index))
    }

    /// 拖动排序：把 `from` 移到 `to`（to 是目标下标，超出范围时钳制）。
    pub fn move_playlist(&mut self, from: usize, to: usize) -> bool {
        if from >= self.playlists.len() {
            return false;
        }
        let to = to.min(self.playlists.len() - 1);
        if from == to {
            return false;
        }
        let list = self.playlists.remove(from);
        self.playlists.insert(to, list);
        true
    }

    /// 从列表里移除若干曲目。
    pub fn remove_from_playlist(&mut self, index: usize, paths: &[String]) -> usize {
        let Some(list) = self.playlists.get_mut(index) else {
            return 0;
        };
        let before = list.tracks.len();
        list.tracks
            .retain(|entry| !paths.iter().any(|path| path == entry));
        before - list.tracks.len()
    }

    /// 记录链接导入的曲目（去重）。
    pub fn add_link(&mut self, path: &str) {
        if !self.linked.iter().any(|entry| entry == path) {
            self.linked.push(path.to_string());
        }
    }

    pub fn remove_link(&mut self, path: &str) {
        self.linked.retain(|entry| entry != path);
    }

    /// 清理链接曲目里已经不存在的文件（外部删歌 / 搬走后留下的死链）。
    /// 返回被清掉的数量。内存中的 linked 都是绝对路径，可直接判存在。
    pub fn prune_dead_links(&mut self) -> usize {
        let before = self.linked.len();
        self.linked
            .retain(|entry| !entry.is_empty() && std::path::Path::new(entry).is_file());
        before - self.linked.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_dedup_and_limit() {
        let mut store = Store::default();
        for i in 0..(RECENT_LIMIT + 10) {
            store.push_recent(&format!("track{i}"));
        }
        assert_eq!(store.recent.len(), RECENT_LIMIT);
        assert_eq!(store.recent[0], format!("track{}", RECENT_LIMIT + 9));
        store.push_recent("track5");
        assert_eq!(store.recent[0], "track5");
        assert_eq!(
            store
                .recent
                .iter()
                .filter(|entry| *entry == "track5")
                .count(),
            1,
            "重复播放不应产生重复项"
        );
    }

    #[test]
    fn play_heat_accumulates_only_valid_listens() {
        let mut store = Store::default();
        let now = 1_700_000_000;
        // 长曲听满一半才计；试听前奏不计次、不进 history。
        assert!(!store.settle_listen("a.flac", 200.0, 30.0, now));
        assert!(store.settle_listen("a.flac", 200.0, 120.0, now));
        assert!(store.settle_listen("a.flac", 200.0, 150.0, now + 10));
        // 短曲播放即计
        assert!(store.settle_listen("b.flac", 20.0, 2.0, now));
        assert_eq!(store.plays.get("a.flac"), Some(&2));
        assert_eq!(store.plays.get("b.flac"), Some(&1));
        assert_eq!(store.plays.get("missing"), None);
        assert_eq!(store.history.get("a.flac").unwrap().len(), 2);
        assert_eq!(store.history.get("b.flac").unwrap().len(), 1);

        let stats = store.stats_within_window(now + 10);
        assert_eq!(stats.get("a.flac").unwrap().count, 2);
        assert_eq!(stats.get("a.flac").unwrap().listened, 270.0);
        assert_eq!(stats.get("b.flac").unwrap().count, 1);

        // 播放开始即时置顶最近播放，与有效收听结算相互独立。
        store.record_play("b.flac");
        assert_eq!(store.recent[0], "b.flac", "最近播放按时间倒序");
    }

    #[test]
    fn history_drops_events_outside_thirty_day_window() {
        let mut store = Store::default();
        let now = 1_700_000_000;
        store.settle_listen("old.flac", 20.0, 20.0, now - 31 * 86400);
        store.settle_listen("old.flac", 20.0, 20.0, now - 5 * 86400);
        // 结算时按当前时间裁剪窗口外事件
        store.settle_listen("old.flac", 20.0, 20.0, now);
        let stats = store.stats_within_window(now);
        assert_eq!(
            stats.get("old.flac").unwrap().count,
            2,
            "31 天前的事件应被剔除"
        );
    }

    #[test]
    fn like_toggle_is_symmetric() {
        let mut store = Store::default();
        assert!(store.toggle_like("a/b.flac"));
        assert!(store.is_liked("a/b.flac"));
        assert!(!store.toggle_like("a/b.flac"));
        assert!(!store.is_liked("a/b.flac"));
    }

    #[test]
    fn playlist_names_stay_unique() {
        let mut store = Store::default();
        let first = store.create_playlist("通勤");
        let second = store.create_playlist("通勤");
        assert_eq!(store.playlists[first].name, "通勤");
        assert_eq!(store.playlists[second].name, "通勤 2");
        let blank = store.create_playlist("  ");
        assert_eq!(store.playlists[blank].name, "新建歌单");
        assert!(
            store.playlists[blank].icon.is_empty(),
            "新歌单默认用封面图标"
        );
    }

    #[test]
    fn playlists_can_be_reordered_and_removed() {
        let mut store = Store::default();
        store.create_playlist("A");
        store.create_playlist("B");
        store.create_playlist("C");
        assert!(store.move_playlist(0, 2));
        let names: Vec<&str> = store.playlists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["B", "C", "A"]);
        assert!(!store.move_playlist(0, 0), "原地移动应返回 false");
        let removed = store.delete_playlist(1).unwrap();
        assert_eq!(removed.name, "C");
        assert_eq!(store.playlists.len(), 2);
    }

    #[test]
    fn removing_tracks_from_playlist() {
        let mut store = Store::default();
        let index = store.create_playlist("x");
        store.playlists[index].tracks = vec!["a".into(), "b".into(), "c".into()];
        let removed = store.remove_from_playlist(index, &["a".to_string(), "c".to_string()]);
        assert_eq!(removed, 2);
        assert_eq!(store.playlists[index].tracks, vec!["b".to_string()]);
    }

    #[test]
    fn prune_dead_links_keeps_existing_files() {
        let mut store = Store::default();
        let existing = std::env::temp_dir().join(format!("rmp_link_alive_{}", std::process::id()));
        std::fs::write(&existing, b"x").unwrap();
        let missing = std::env::temp_dir().join(format!("rmp_link_missing_{}", std::process::id()));
        let _ = std::fs::remove_file(&missing);
        store.add_link(&existing.to_string_lossy());
        store.add_link(&missing.to_string_lossy());
        assert_eq!(store.prune_dead_links(), 1);
        assert_eq!(store.linked, vec![existing.to_string_lossy().into_owned()]);
        let _ = std::fs::remove_file(&existing);
    }

    #[test]
    fn links_are_deduped() {
        let mut store = Store::default();
        store.add_link("D:/elsewhere/a.flac");
        store.add_link("D:/elsewhere/a.flac");
        assert_eq!(store.linked.len(), 1);
        store.remove_link("D:/elsewhere/a.flac");
        assert!(store.linked.is_empty());
    }

    #[test]
    fn round_trip_toml() {
        let mut store = Store::default();
        store.push_recent("x.flac");
        store.likes.push("y.flac".into());
        store.create_playlist("测试");
        store.settle_listen("x.flac", 20.0, 20.0, 1_700_000_000);
        store.add_link("z.flac");
        store.recommend_cache.day = "2026-12-18".to_string();
        store.recommend_cache.daily.push("x.flac".to_string());
        let text = toml::to_string_pretty(&store).unwrap();
        let back: Store = toml::from_str(&text).unwrap();
        assert_eq!(back.recent, store.recent);
        assert_eq!(back.playlists.len(), 1);
        assert_eq!(back.plays.get("x.flac"), Some(&1));
        assert_eq!(back.history.get("x.flac").unwrap().len(), 1);
        assert_eq!(back.recommend_cache.day, "2026-12-18");
        assert_eq!(back.recommend_cache.daily, vec!["x.flac"]);
        assert_eq!(back.linked.len(), 1);
    }

    #[test]
    // 逐字段改写是为了复用 Default 的其余字段，只关注路径迁移本身。
    #[allow(clippy::field_reassign_with_default)]
    fn store_paths_follow_app_folder() {
        let old = Path::new(r"C:\OldApp");
        let new = Path::new(r"D:\NewApp");
        let inside = old
            .join("music")
            .join("a.flac")
            .to_string_lossy()
            .into_owned();
        let outside = r"E:\shared\b.flac".to_string();
        let mut store = Store::default();
        store.likes = vec![inside.clone(), outside.clone()];
        store.recent = vec![inside.clone()];
        store.linked = vec![outside.clone()];
        store.playlists = vec![Playlist {
            name: "歌单".into(),
            tracks: vec![inside.clone()],
            icon: String::new(),
        }];
        store.plays.insert(inside.clone(), 3);
        store.saved_root = Some(old.to_path_buf());

        store.relocate_paths(Some(old), new);
        let moved_path = new.join("music").join("a.flac");
        let moved = moved_path.to_string_lossy();
        assert_eq!(store.likes, vec![moved.as_ref(), outside.as_str()]);
        assert_eq!(store.recent, vec![moved.as_ref()]);
        assert_eq!(store.linked, vec![outside.as_str()]);
        assert_eq!(store.playlists[0].tracks, vec![moved.as_ref()]);
        assert_eq!(store.plays.get(moved.as_ref()), Some(&3));
        assert_eq!(store.saved_root, Some(new.to_path_buf()));
    }

    #[test]
    // 只关注路径字段，其余沿用 Default。
    #[allow(clippy::field_reassign_with_default)]
    fn relative_paths_resolve_on_normal_restart() {
        let root = Path::new(r"D:\NewApp");
        let mut store = Store::default();
        store.likes = vec!["music/a.flac".into()];
        store.saved_root = Some(root.to_path_buf());

        store.relocate_paths(Some(root), root);
        let absolute = root
            .join("music")
            .join("a.flac")
            .to_string_lossy()
            .into_owned();
        assert_eq!(store.likes, vec![absolute]);
    }
}
