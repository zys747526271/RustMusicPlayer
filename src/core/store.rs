//! 用户资料持久化：喜欢、最近播放、播放热度、自建列表、链接曲目、元数据覆盖。
//!
//! 全部落在 `data/library.toml`，与 `config.toml`（界面偏好）分开，
//! 避免频繁写偏好时把收藏列表一起重写。首次运行会把旧版 `data/favorites.txt` 迁移进来。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::paths;

/// 自建收藏列表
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
    /// 每首歌的播放次数，随机播放的热度权重来源
    #[serde(default)]
    pub plays: BTreeMap<String, u32>,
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
                    // 先隔离损坏原文，避免下次 save 直接覆盖掉可恢复的收藏 / 自建列表。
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
        tracing::info!(count = likes.len(), "迁移旧版收藏列表");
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

    /// 记录一次播放：累加热度 + 更新最近播放。
    pub fn record_play(&mut self, path: &str) {
        self.push_recent(path);
        let counter = self.plays.entry(path.to_string()).or_insert(0);
        // 上限防止长期使用后数值溢出（10 万次已远超任何真实听力）
        *counter = counter.saturating_add(1).min(100_000);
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

    /// 新建自建列表，名称重复时自动追加序号。
    pub fn create_playlist(&mut self, name: &str) -> usize {
        let base = if name.trim().is_empty() {
            "新建列表"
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

    /// 删除列表，返回被删除的列表。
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
    fn play_heat_accumulates() {
        let mut store = Store::default();
        store.record_play("a.flac");
        store.record_play("a.flac");
        store.record_play("b.flac");
        assert_eq!(store.plays.get("a.flac"), Some(&2));
        assert_eq!(store.plays.get("b.flac"), Some(&1));
        assert_eq!(store.plays.get("missing"), None);
        assert_eq!(store.recent[0], "b.flac", "最近播放按时间倒序");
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
        assert_eq!(store.playlists[blank].name, "新建列表");
        assert!(
            store.playlists[blank].icon.is_empty(),
            "新列表默认用封面图标"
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
        store.record_play("x.flac");
        store.add_link("z.flac");
        let text = toml::to_string_pretty(&store).unwrap();
        let back: Store = toml::from_str(&text).unwrap();
        assert_eq!(back.recent, store.recent);
        assert_eq!(back.playlists.len(), 1);
        assert_eq!(back.plays.get("x.flac"), Some(&1));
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
            name: "列表".into(),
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
