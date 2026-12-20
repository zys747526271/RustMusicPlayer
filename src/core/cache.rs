//! 缓存治理（UI-117 / 批次 5）。
//!
//! 缓存分两类落盘，**互不相混**：
//! - 历史 `data/`：`data/artwork/<key>/{cover.*,lyrics.lrc,meta.toml}`、
//!   `data/match_cache.toml`、`data/library.toml`。改缓存目录时不迁移这些资料。
//! - 派生缓存（可重建）：默认落在 `data/cache`，可在设置里改到任意目录：
//!   - `covers/{60,240,640}/<key>.jpg` —— 三档封面，按显示尺寸取用，避免大图反复解码；
//!   - `lyrics/<key>.json` —— 解析后的逐字歌词时间轴，附源文件指纹，避免每次启动
//!     都从音频文件重新读取 / 解码内嵌歌词；
//!   - `recommend.json` / `shuffle.json` —— 每日推荐结果与随机权重快照。
//!
//! 容量策略：手动阈值（默认 512MB），超限后按类别轮流淘汰最旧文件
//! （[`lru_eviction_plan`]），保证不会因为某一类暴涨就把其它缓存全清掉。
//!
//! 所有扫描 / 清理都接受显式根目录，单元测试在临时目录里跑，绝不触碰真实资料。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use std::time::SystemTime;

use crate::lyrics::LyricLine;

// ---------------------------------------------------------------- 三档封面

/// 封面尺寸档（像素边长）：小图标 / 列表缩略图 / 播放页大图。
pub const COVER_TIERS: [u32; 3] = [60, 240, 640];

/// 按显示边长选最小够用的档位，避免列表里给 40px 图标解码 640px 大图。
pub fn cover_tier_for(max_side: f32) -> u32 {
    if max_side <= COVER_TIERS[0] as f32 {
        COVER_TIERS[0]
    } else if max_side <= COVER_TIERS[1] as f32 {
        COVER_TIERS[1]
    } else {
        COVER_TIERS[2]
    }
}

/// 某档封面的落盘路径：`<root>/covers/<tier>/<key>.jpg`。
pub fn cover_tier_path(root: &Path, tier: u32, key: &str) -> PathBuf {
    root.join("covers")
        .join(tier.to_string())
        .join(format!("{key}.jpg"))
}

/// 解析歌词缓存路径：`<root>/lyrics/<key>.json`（裸 hash，历史兼容用）。
pub fn lyrics_cache_path(root: &Path, key: &str) -> PathBuf {
    root.join("lyrics").join(format!("{key}.json"))
}

/// QQ 音乐式语义化歌词缓存文件名：`歌手 - 歌名 - 时长秒 - 歌名_qm.json`。
/// 例：`Li敖 - 对你说 - 242 - 对你说_qm.json`。
/// - 清洗 Windows / POSIX 非法文件名字符，避免落盘失败；
/// - 元数据缺失时回退到 hash key，保证文件名始终可用且唯一。
pub fn lyric_cache_name(artist: &str, title: &str, duration_secs: u32, key: &str) -> String {
    let clean = |value: &str| -> String {
        value
            .trim()
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' => '_',
                _ => c,
            })
            .collect()
    };
    let artist = clean(artist);
    let title = clean(title);
    if artist.is_empty() || title.is_empty() {
        // 元数据不全：用 key 兜底，仍保留 _qm 后缀表明是解析缓存
        return format!("{key}_qm");
    }
    format!("{artist} - {title} - {duration_secs} - {title}_qm")
}

/// 语义化歌词缓存路径：`<root>/lyrics/<语义名>.json`。
pub fn lyrics_cache_path_named(root: &Path, name: &str) -> PathBuf {
    root.join("lyrics").join(format!("{name}.json"))
}

/// 封面取色快照路径：`<root>/cover_colors/<key>.json`。
/// 取色（主色 + 四边色）只依赖封面字节，重算结果恒定；落盘后切页 / 重启
/// 都直接读盘，不再从图片重新解码，避免猜你想听大卡渐变闪一下。
pub fn cover_color_path(root: &Path, key: &str) -> PathBuf {
    root.join("cover_colors").join(format!("{key}.json"))
}

/// 推荐结果快照路径。
pub fn recommend_path(root: &Path) -> PathBuf {
    root.join("recommend.json")
}

/// 随机权重快照路径。
pub fn shuffle_path(root: &Path) -> PathBuf {
    root.join("shuffle.json")
}

// ---------------------------------------------------------------- 派生缓存根

/// 全局派生缓存根：由启动时读取 config 设置；默认 `data/cache`。
static CACHE_ROOT: OnceLock<RwLock<PathBuf>> = OnceLock::new();

fn root_slot() -> &'static RwLock<PathBuf> {
    CACHE_ROOT.get_or_init(|| RwLock::new(crate::paths::default_cache_dir()))
}

/// 更新派生缓存根（设置页改目录后调用；不迁移历史 data）。
pub fn set_root(dir: &Path) {
    if let Ok(mut slot) = root_slot().write() {
        *slot = dir.to_path_buf();
    }
}

/// 当前派生缓存根。
pub fn root() -> PathBuf {
    root_slot()
        .read()
        .map(|slot| slot.clone())
        .unwrap_or_else(|_| crate::paths::default_cache_dir())
}

// ---------------------------------------------------------------- 缓存分类

/// 缓存分类：与新功能目录一一对应，清理时明确删哪个文件夹。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CacheKind {
    /// 歌曲信息 + 匹配记忆：`info/`
    Info,
    /// 歌词原件与解析轴：`lyrics/`
    Lyrics,
    /// 专辑图与取色：`artwork/`
    Artwork,
    /// 搜索候选：`search/`
    Search,
    /// 推荐卡：`recom/`
    Recom,
    /// 热度 / 排行 / 每曲因子：`ranking/`
    Ranking,
    /// 统计报表：`stats/`
    Stats,
    /// 随机权重：`shuffle.json`
    ShuffleWeights,
}

impl CacheKind {
    pub const ALL: [CacheKind; 8] = [
        Self::Info,
        Self::Lyrics,
        Self::Artwork,
        Self::Search,
        Self::Recom,
        Self::Ranking,
        Self::Stats,
        Self::ShuffleWeights,
    ];

    pub fn on_disk(self) -> bool {
        true
    }

    /// 面向用户的分类名
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "歌曲信息与匹配记忆",
            Self::Lyrics => "歌词缓存",
            Self::Artwork => "专辑图缓存",
            Self::Search => "搜索候选缓存",
            Self::Recom => "推荐缓存",
            Self::Ranking => "热度排行缓存",
            Self::Stats => "统计报表缓存",
            Self::ShuffleWeights => "随机权重缓存",
        }
    }

    /// 对应物理目录（相对缓存根）
    pub fn folder(self) -> &'static str {
        match self {
            Self::Info => "info/",
            Self::Lyrics => "lyrics/",
            Self::Artwork => "artwork/",
            Self::Search => "search/",
            Self::Recom => "recom/",
            Self::Ranking => "ranking/",
            Self::Stats => "stats/",
            Self::ShuffleWeights => "shuffle.json",
        }
    }

    /// 这类缓存的内容说明
    pub fn description(self) -> &'static str {
        match self {
            Self::Info => "匹配得到的歌曲信息、逐曲目命中记录与人工映射",
            Self::Lyrics => "带项目文件头的歌词原件与解析后的逐字时间轴",
            Self::Artwork => "原始封面、60/240/640 三档缩略与取色快照",
            Self::Search => "各来源的在线搜索候选，切源 / 重开不重复联网",
            Self::Recom => "每日 / 猜你喜欢 / 大家都在听 / 新歌推荐，一卡一文件",
            Self::Ranking => "口味画像、全局热度排序与每首歌的派生因子",
            Self::Stats => "概览 / 歌曲 / 歌手 / 专辑 / 歌单，一维度一文件",
            Self::ShuffleWeights => "随机播放的加权跳转表，每播 10 首才重算一次",
        }
    }

    /// 清理影响，逐类明示
    pub fn impact(self) -> &'static str {
        match self {
            Self::Info => "曲目信息回到内嵌标签；下次需重新匹配",
            Self::Lyrics => "下次播放需重新读取 / 下载歌词",
            Self::Artwork => "下次显示封面需重新下载，曲库不受影响",
            Self::Search => "下次打开匹配窗口需重新搜索",
            Self::Recom => "下次打开首页重算四张推荐卡",
            Self::Ranking => "下次推荐重算热度，原始数据仍在 library.toml",
            Self::Stats => "下次打开统计页重算报表，原始数据仍在 library.toml",
            Self::ShuffleWeights => "下次随机切曲重算权重表，播放习惯不变",
        }
    }
}

/// 单类缓存占用
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CacheUsage {
    pub kind: CacheKind,
    /// 命中文件 / 条目数
    pub files: usize,
    /// 占用字节数（磁盘文件；纯资料条目按 0 计）
    pub bytes: u64,
}

/// 缓存明细快照：一次完整磁盘扫描的结果。
///
/// 缓存页是 egui 立即模式界面，每帧都会重绘；若每帧都递归扫描磁盘，
/// 在缓存目录文件多时会导致 CPU 飙升、帧率下降。此快照把"扫描结果"落地：
/// 进入页面时计算一次并落盘，停留期间读内存，点刷新重算，离开页面销毁。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CacheDetailSnapshot {
    /// 各类缓存占用
    pub rows: Vec<CacheUsage>,
    /// 磁盘类缓存总字节
    pub total_bytes: u64,
    /// 派生缓存根总字节
    pub derived_bytes: u64,
    /// 计算时间戳（Unix 秒），仅供展示"更新于"
    pub computed_at: i64,
}

/// 缓存明细临时快照路径（退出缓存页即删除，不长期占用磁盘）。
pub fn cache_detail_path() -> PathBuf {
    crate::paths::data_dir().join("cache-detail.json")
}

/// 落盘缓存明细快照。
pub fn write_cache_detail(snapshot: &CacheDetailSnapshot) {
    write_cache_detail_to(&cache_detail_path(), snapshot);
}

/// 写快照到指定路径（便于测试隔离）。
pub fn write_cache_detail_to(path: &Path, snapshot: &CacheDetailSnapshot) {
    if let Ok(text) = serde_json::to_string(snapshot)
        && let Err(reason) = crate::persist::write_atomic(path, &text)
    {
        tracing::warn!(error = %reason, "写入缓存明细快照失败");
    }
}

/// 读缓存明细快照；缺失、损坏或过期（>5 分钟，通常是上次异常退出残留）返回 None。
pub fn read_cache_detail() -> Option<CacheDetailSnapshot> {
    read_cache_detail_from(&cache_detail_path())
}

/// 从指定路径读快照（便于测试隔离）；过期阈值 300 秒。
pub fn read_cache_detail_from(path: &Path) -> Option<CacheDetailSnapshot> {
    let text = crate::persist::read_text(path)?;
    let snapshot: CacheDetailSnapshot = serde_json::from_str(&text).ok()?;
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    if now.saturating_sub(snapshot.computed_at) > 300 {
        return None;
    }
    Some(snapshot)
}

/// 销毁缓存明细快照（离开缓存页时调用）。
pub fn remove_cache_detail() {
    let path = cache_detail_path();
    if path.exists() && std::fs::remove_file(&path).is_ok() {
        tracing::debug!("缓存明细快照已销毁");
    }
}

/// 一次性扫描全部缓存占用，返回完整快照（供进入缓存页时计算一次）。
///
/// 这是原来每帧在 `section_cache` 里执行的扫描逻辑，现集中到此，
/// 由 UI 层按需调用（进入页面 / 点刷新），避免每帧递归磁盘。
pub fn compute_cache_detail(
    artwork_dir: &Path,
    match_cache: &Path,
    derived: &Path,
    extra: CacheDetailExtra,
) -> CacheDetailSnapshot {
    let rows = merge_usage(&[scan_disk(artwork_dir, match_cache), scan_derived(derived)]);
    let total_bytes = rows
        .iter()
        .filter(|row| row.kind.on_disk())
        .map(|row| row.bytes)
        .sum();
    CacheDetailSnapshot {
        rows,
        total_bytes,
        derived_bytes: derived_bytes(derived),
        computed_at: extra.now,
    }
}

/// 扫描时间（由 App 层提供，避免缓存层依赖 Store）。
pub struct CacheDetailExtra {
    pub now: i64,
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

fn is_json(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
}

/// 单文件占用（不存在时 0 项 0 字节）。
fn file_usage(path: PathBuf) -> CacheUsage {
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    CacheUsage {
        kind: CacheKind::Info, // 由调用方覆盖 kind
        files: usize::from(bytes > 0),
        bytes,
    }
}

fn is_info_file(path: &Path) -> bool {
    is_json(path) || is_meta(path)
}

fn is_lyric_file(path: &Path) -> bool {
    is_json(path) || is_lyric(path)
}

fn is_artwork_file(path: &Path) -> bool {
    is_cover(path) || is_json(path)
}

fn usage(kind: CacheKind, dir: &Path, accept: &impl Fn(&Path) -> bool) -> CacheUsage {
    let (files, bytes) = measure_files(dir, accept);
    CacheUsage { kind, files, bytes }
}

/// 扫描历史 `data/artwork` + 旧匹配缓存，归入新分类（只读兼容）。
pub fn scan_disk(artwork_dir: &Path, match_cache: &Path) -> Vec<CacheUsage> {
    let (match_bytes, match_files) = match std::fs::metadata(match_cache) {
        Ok(meta) => (meta.len(), 1),
        Err(_) => (0, 0),
    };
    let mut info = usage(CacheKind::Info, artwork_dir, &is_info_file);
    info.files += match_files;
    info.bytes += match_bytes;
    vec![
        info,
        usage(CacheKind::Lyrics, artwork_dir, &is_lyric),
        usage(CacheKind::Artwork, artwork_dir, &is_cover),
    ]
}

/// 扫描新功能目录 + 历史派生缓存，归入新分类。
pub fn scan_derived(derived: &Path) -> Vec<CacheUsage> {
    let root = derived;
    let mut recom = usage(CacheKind::Recom, &root.join("recom"), &is_json);
    let legacy_recommend = file_usage(recommend_path(root));
    recom.files += legacy_recommend.files;
    recom.bytes += legacy_recommend.bytes;
    let mut artwork = usage(CacheKind::Artwork, &root.join("artwork"), &is_artwork_file);
    let legacy_covers = usage(CacheKind::Artwork, &root.join("covers"), &is_cover);
    artwork.files += legacy_covers.files;
    artwork.bytes += legacy_covers.bytes;
    let lyrics = usage(CacheKind::Lyrics, &root.join("lyrics"), &is_lyric_file);
    let mut shuffle = file_usage(crate::cache_layout::shuffle_path(root));
    shuffle.kind = CacheKind::ShuffleWeights;
    vec![
        usage(CacheKind::Info, &root.join("info"), &is_info_file),
        lyrics,
        artwork,
        usage(CacheKind::Search, &root.join("search"), &is_json),
        recom,
        usage(CacheKind::Ranking, &root.join("ranking"), &is_json),
        usage(CacheKind::Stats, &root.join("stats"), &is_json),
        shuffle,
    ]
}

/// 合并两份扫描结果（同类相加），供缓存面板一次拿到全部占用。
pub fn merge_usage(groups: &[Vec<CacheUsage>]) -> Vec<CacheUsage> {
    let mut out: Vec<CacheUsage> = CacheKind::ALL
        .iter()
        .map(|&kind| CacheUsage {
            kind,
            files: 0,
            bytes: 0,
        })
        .collect();
    for group in groups {
        for usage in group {
            if let Some(total) = out.iter_mut().find(|u| u.kind == usage.kind) {
                total.files += usage.files;
                total.bytes += usage.bytes;
            }
        }
    }
    out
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

/// 按新功能分类清理，同时兼容历史路径；返回（删除数，回收字节）。
pub fn clean_by_kind(
    kind: CacheKind,
    derived: &Path,
    legacy_artwork: &Path,
    legacy_match_cache: &Path,
) -> (usize, u64) {
    let all = &|_: &Path| true;
    let mut total = (0usize, 0u64);
    let mut add = |item: (usize, u64)| {
        total.0 += item.0;
        total.1 += item.1;
    };
    match kind {
        CacheKind::Info => {
            add(remove_files(&derived.join("info"), all));
            add(remove_files(legacy_artwork, &is_meta));
            add(clean_snapshot(legacy_match_cache));
        }
        CacheKind::Lyrics => {
            add(remove_files(&derived.join("lyrics"), all));
            add(remove_files(legacy_artwork, &is_lyric));
        }
        CacheKind::Artwork => {
            add(remove_files(&derived.join("artwork"), all));
            add(remove_files(&derived.join("covers"), all));
            add(remove_files(legacy_artwork, &is_cover));
        }
        CacheKind::Search => add(remove_files(&derived.join("search"), all)),
        CacheKind::Recom => {
            add(remove_files(&derived.join("recom"), all));
            add(clean_snapshot(&recommend_path(derived)));
        }
        CacheKind::Ranking => add(remove_files(&derived.join("ranking"), all)),
        CacheKind::Stats => add(remove_files(&derived.join("stats"), all)),
        CacheKind::ShuffleWeights => {
            add(clean_snapshot(&crate::cache_layout::shuffle_path(derived)))
        }
    }
    total
}

/// 一键清空：新布局全部清掉，历史路径也一并清理（用户资料保留）。
pub fn clear_all_caches(
    derived: &Path,
    legacy_artwork: &Path,
    legacy_match_cache: &Path,
) -> (usize, u64) {
    let mut total = clear_derived(derived);
    for kind in CacheKind::ALL {
        // 新布局已由 clear_derived 覆盖；这里只补历史路径。
        if matches!(
            kind,
            CacheKind::Info | CacheKind::Lyrics | CacheKind::Artwork | CacheKind::Recom
        ) {
            let (n, b) = match kind {
                CacheKind::Info => {
                    let mut sum = remove_files(legacy_artwork, &is_meta);
                    let extra = clean_snapshot(legacy_match_cache);
                    sum.0 += extra.0;
                    sum.1 += extra.1;
                    sum
                }
                CacheKind::Lyrics => remove_files(legacy_artwork, &is_lyric),
                CacheKind::Artwork => remove_files(legacy_artwork, &is_cover),
                CacheKind::Recom => clean_snapshot(&recommend_path(derived)),
                _ => (0, 0),
            };
            total.0 += n;
            total.1 += b;
        }
    }
    total
}

/// 清空一个派生快照文件，返回（删除数，回收字节）。
pub fn clean_snapshot(path: &Path) -> (usize, u64) {
    match std::fs::metadata(path) {
        Ok(meta) if std::fs::remove_file(path).is_ok() => (1, meta.len()),
        _ => (0, 0),
    }
}

/// 清空整个派生缓存目录（一键清理）。保留目录骨架，只删文件。
pub fn clear_derived(derived: &Path) -> (usize, u64) {
    remove_files(derived, &|_| true)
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

// ---------------------------------------------------------------- 容量治理 / 分类 LRU

/// 一个可淘汰的缓存文件条目。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvictEntry {
    pub path: PathBuf,
    /// 类别 = 派生根下的第一层目录名（covers / lyrics / recommend.json / shuffle.json）。
    pub category: String,
    pub bytes: u64,
    pub modified: SystemTime,
}

/// 收集派生缓存目录下的全部文件，供 LRU 决策。
pub fn collect_evictable(root: &Path) -> Vec<EvictEntry> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<EvictEntry>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, root, out);
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let category = path
                .strip_prefix(root)
                .ok()
                .and_then(|rel| rel.components().next())
                .and_then(|part| part.as_os_str().to_str())
                .unwrap_or("other")
                .to_string();
            out.push(EvictEntry {
                path,
                category,
                bytes: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }

    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

/// 分类 LRU 淘汰计划（纯函数，便于测试）。
///
/// - 总量不超过 `target` 时不淘汰；
/// - 超限后每轮从「剩余字节最多」的类别里挑最旧的一个文件淘汰，
///   类别字节数相同按类别名字典序，保证结果稳定；
/// - 这样某一类暴涨不会把其它类别全部挤掉，符合「按类别 LRU」的治理预期。
pub fn lru_eviction_plan(entries: Vec<EvictEntry>, target: u64) -> Vec<PathBuf> {
    let mut total: u64 = entries.iter().map(|entry| entry.bytes).sum();
    if total <= target {
        return Vec::new();
    }

    let mut groups: BTreeMap<String, Vec<EvictEntry>> = BTreeMap::new();
    for entry in entries {
        let category = entry.category.clone();
        groups.entry(category).or_default().push(entry);
    }
    for files in groups.values_mut() {
        files.sort_by(|a, b| {
            a.modified
                .cmp(&b.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
    }

    let mut plan = Vec::new();
    while total > target {
        let pick = groups
            .iter()
            .filter(|(_, files)| !files.is_empty())
            .max_by(|(name_a, files_a), (name_b, files_b)| {
                let size_a: u64 = files_a.iter().map(|file| file.bytes).sum();
                let size_b: u64 = files_b.iter().map(|file| file.bytes).sum();
                // max_by 取「更大」；名字用反序比较，让字典序小者在平局时胜出。
                size_a.cmp(&size_b).then_with(|| name_b.cmp(name_a))
            })
            .map(|(name, _)| name.clone());
        let Some(category) = pick else {
            break;
        };
        let entry = groups
            .get_mut(&category)
            .expect("pick 来自 groups")
            .remove(0);
        total = total.saturating_sub(entry.bytes);
        plan.push(entry.path);
    }
    plan
}

/// 执行容量治理：超限后按类别 LRU 淘汰，返回（删除数，回收字节）。
pub fn enforce_limit(root: &Path, limit_bytes: u64) -> (usize, u64) {
    let plan = lru_eviction_plan(collect_evictable(root), limit_bytes);
    let mut removed = 0usize;
    let mut reclaimed = 0u64;
    for path in plan {
        if let Ok(meta) = std::fs::metadata(&path) {
            reclaimed += meta.len();
        }
        if std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        prune_empty_dirs(root);
    }
    (removed, reclaimed)
}

/// 派生缓存总占用（字节）。
pub fn derived_bytes(root: &Path) -> u64 {
    measure_files(root, &|_| true).1
}

// ---------------------------------------------------------------- 歌词解析缓存

#[derive(serde::Serialize, serde::Deserialize)]
struct LyricCacheFile {
    fingerprint: String,
    lines: Vec<LyricLine>,
}

/// 单文件指纹（修改时间纳秒 + 字节数）。
fn file_fingerprint(path: &Path) -> String {
    let meta = std::fs::metadata(path).ok();
    let stamp = meta
        .as_ref()
        .and_then(|info| info.modified().ok())
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let len = meta.map(|info| info.len()).unwrap_or(0);
    format!("{stamp}:{len}")
}

/// 逐字歌词解析逻辑版本。改动 `parse_inline_timestamps` / 词组模型等解析行为时
/// 必须递增，让已缓存的 `char_times` 自动失效重建——否则缓存命中会直接返回旧
/// 时间轴，新解析逻辑对已缓存歌曲永远不生效（如行首无标签文字继承首时间戳的修复）。
const LYRIC_PARSE_VERSION: u32 = 2;

/// 歌词来源指纹：解析版本 + 音频文件 + 所有可能的 sidecar（.lrc/.krc/.qrc）与应用内歌词。
/// 任一来源变化或解析逻辑升级都会让解析缓存失效，避免「改了外置歌词却还在用旧缓存」。
pub fn lyric_source_fingerprint(path: &Path) -> String {
    let mut sources = vec![path.to_path_buf(), path.with_extension("lrc")];
    let krc = path.with_extension("krc");
    let qrc = path.with_extension("qrc");
    sources.push(krc);
    sources.push(qrc);
    sources.push(crate::artifacts::dir(path).join("lyrics.lrc"));
    let mut parts = sources
        .iter()
        .map(|source| file_fingerprint(source))
        .collect::<Vec<_>>();
    parts.insert(0, LYRIC_PARSE_VERSION.to_string());
    parts.join("|")
}

/// 读解析歌词缓存（裸 hash 路径，历史兼容）；指纹不匹配或文件损坏返回 None。
pub fn read_lyric_cache(root: &Path, key: &str, fingerprint: &str) -> Option<Vec<LyricLine>> {
    read_lyric_cache_at(&lyrics_cache_path(root, key), fingerprint)
}

/// 读语义化命名的歌词缓存；不存在或指纹不符返回 None。
pub fn read_lyric_cache_named(
    root: &Path,
    name: &str,
    fingerprint: &str,
) -> Option<Vec<LyricLine>> {
    read_lyric_cache_at(&lyrics_cache_path_named(root, name), fingerprint)
}

fn read_lyric_cache_at(path: &Path, fingerprint: &str) -> Option<Vec<LyricLine>> {
    let text = crate::persist::read_text(path)?;
    let file: LyricCacheFile = serde_json::from_str(&text).ok()?;
    (file.fingerprint == fingerprint).then_some(file.lines)
}

/// 写语义化命名的歌词缓存（原子写）。历史写入口保留，便于诊断 / 迁移回退。
#[allow(dead_code)]
pub fn write_lyric_cache_named(root: &Path, name: &str, fingerprint: &str, lines: &[LyricLine]) {
    write_lyric_cache_at(&lyrics_cache_path_named(root, name), fingerprint, lines);
}

#[allow(dead_code)]
fn write_lyric_cache_at(path: &Path, fingerprint: &str, lines: &[LyricLine]) {
    write_parsed_at(path, fingerprint, lines);
}

/// 读新布局的解析歌词：`<缓存根>/lyrics/<曲目>/parsed.json`。
pub fn read_parsed_at(path: &Path, fingerprint: &str) -> Option<Vec<LyricLine>> {
    let text = crate::persist::read_text(path)?;
    let file: LyricCacheFile = serde_json::from_str(&text).ok()?;
    (file.fingerprint == fingerprint).then_some(file.lines)
}

/// 写新布局的解析歌词（原子写）。
pub fn write_parsed_at(path: &Path, fingerprint: &str, lines: &[LyricLine]) {
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let file = LyricCacheFile {
        fingerprint: fingerprint.to_string(),
        lines: lines.to_vec(),
    };
    if let Ok(text) = serde_json::to_string(&file)
        && let Err(reason) = crate::persist::write_atomic(path, &text)
    {
        tracing::warn!(error = %reason, "写入歌词解析缓存失败");
    }
}

/// 写任意 JSON 快照（推荐 / 随机权重）。
pub fn write_snapshot(path: &Path, value: &impl serde::Serialize) {
    if let Some(parent) = path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    if let Ok(text) = serde_json::to_string(value)
        && let Err(reason) = crate::persist::write_atomic(path, &text)
    {
        tracing::warn!(error = %reason, "写入缓存快照失败");
    }
}

/// 读 JSON 快照；文件缺失或损坏返回 None。
pub fn read_snapshot<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let text = crate::persist::read_text(path)?;
    serde_json::from_str(&text).ok()
}

/// 推荐配方版本：算法/配比改动时手动 +1，旧快照立即失效重算。
pub const RECOMMEND_RECIPE_VERSION: u32 = 2;

/// 推荐结果快照：带自然日 + 配方版本，任一变化即失效。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RecommendSnapshot {
    pub day: String,
    pub cache: crate::store::RecommendCache,
    #[serde(default)]
    pub recipe_version: u32,
}

impl Default for RecommendSnapshot {
    fn default() -> Self {
        Self {
            day: String::new(),
            cache: crate::store::RecommendCache::default(),
            recipe_version: RECOMMEND_RECIPE_VERSION,
        }
    }
}

/// 随机权重快照：曲目 key 序列 + 对应权重，序列变化时失效。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ShuffleSnapshot {
    pub keys: Vec<String>,
    pub weights: Vec<f32>,
}

impl ShuffleSnapshot {
    /// 与当前队列 key 对齐才可用，避免曲库变化后拿旧权重。
    pub fn matches(&self, keys: &[String]) -> bool {
        self.keys == keys && self.weights.len() == keys.len()
    }
}

// ---------------------------------------------------------------- 功能快照（一功能一文件）

/// 曲库指纹：曲目 key 去重排序后做 FNV-1a，曲库增删即失效派生快照。
pub fn library_fingerprint(keys: &[String]) -> String {
    let mut unique: Vec<&String> = keys.iter().collect();
    unique.sort();
    unique.dedup();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for key in unique {
        for byte in key.as_bytes() {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x1000_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    format!("{hash:016x}")
}

/// 带自然日 + 曲库指纹的派生快照包装。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct DatedSnapshot<T> {
    pub computed_day: String,
    pub library_fingerprint: String,
    pub value: T,
}

impl<T> DatedSnapshot<T> {
    pub fn valid(&self, today: &str, fingerprint: &str) -> bool {
        self.computed_day == today && self.library_fingerprint == fingerprint
    }
}

/// 推荐卡快照：按自然日 + 配方版本失效，一卡一文件互不影响。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CardSnapshot<T> {
    pub day: String,
    pub recipe_version: u32,
    pub value: T,
}

impl<T> CardSnapshot<T> {
    pub fn valid(&self, today: &str) -> bool {
        self.day == today && self.recipe_version == RECOMMEND_RECIPE_VERSION
    }
}

/// 「大家都在听」独立刷新状态，与三张卡的日期互不牵连。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct AlsoListenCard {
    pub tracks: Vec<String>,
    pub day: String,
    pub seed: u64,
}

/// 每首歌的派生因子（跨日 / 曲库变化失效）。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct FactorSnapshot {
    pub computed_day: String,
    pub library_fingerprint: String,
    pub count: u32,
    pub listened: f32,
    pub affinity: f32,
    pub recency: f32,
    pub heat_score: f32,
}

/// 写功能快照（原子写，自动建目录）。
pub fn write_dated<T: serde::Serialize>(path: &Path, today: &str, fingerprint: &str, value: &T) {
    let snapshot = DatedSnapshot {
        computed_day: today.to_string(),
        library_fingerprint: fingerprint.to_string(),
        value,
    };
    write_snapshot(path, &snapshot);
}

/// 读功能快照；日期或曲库指纹不匹配返回 None。
pub fn read_dated<T: serde::de::DeserializeOwned>(
    path: &Path,
    today: &str,
    fingerprint: &str,
) -> Option<T> {
    let snapshot = read_snapshot::<DatedSnapshot<T>>(path)?;
    snapshot.valid(today, fingerprint).then_some(snapshot.value)
}

/// 写一张推荐卡。
pub fn write_card<T: serde::Serialize>(path: &Path, today: &str, value: &T) {
    write_snapshot(
        path,
        &CardSnapshot {
            day: today.to_string(),
            recipe_version: RECOMMEND_RECIPE_VERSION,
            value,
        },
    );
}

/// 读一张推荐卡；日期或配方版本不匹配返回 None。
pub fn read_card<T: serde::de::DeserializeOwned>(path: &Path, today: &str) -> Option<T> {
    let snapshot = read_snapshot::<CardSnapshot<T>>(path)?;
    snapshot.valid(today).then_some(snapshot.value)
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
    use std::time::{Duration, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("rmp_cache_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn entry(path: &Path, category: &str, bytes: u64, age_secs: u64) -> EvictEntry {
        EvictEntry {
            path: path.to_path_buf(),
            category: category.to_string(),
            bytes,
            modified: UNIX_EPOCH + Duration::from_secs(age_secs),
        }
    }

    #[test]
    fn kind_metadata_is_complete() {
        assert_eq!(CacheKind::ALL.len(), 8);
        for kind in CacheKind::ALL {
            assert!(!kind.folder().is_empty());
        }
        for kind in CacheKind::ALL {
            assert!(!kind.label().is_empty());
            assert!(!kind.description().is_empty());
            assert!(!kind.impact().is_empty());
        }
    }

    #[test]
    fn cover_tier_picks_smallest_sufficient() {
        assert_eq!(cover_tier_for(32.0), 60);
        assert_eq!(cover_tier_for(60.0), 60);
        assert_eq!(cover_tier_for(120.0), 240);
        assert_eq!(cover_tier_for(240.0), 240);
        assert_eq!(cover_tier_for(400.0), 640);
    }

    #[test]
    fn cover_tier_path_contains_size() {
        let path = cover_tier_path(Path::new(r"D:\cache"), 240, "abc");
        assert_eq!(path, PathBuf::from(r"D:\cache\covers\240\abc.jpg"));
    }

    #[test]
    fn scan_counts_each_category() {
        let root = temp_root("scan");
        let artwork = make_layout(&root);
        let match_cache = root.join("data").join("match_cache.toml");
        let usage = scan_disk(&artwork, &match_cache);
        let cover = usage.iter().find(|u| u.kind == CacheKind::Artwork).unwrap();
        assert_eq!(cover.files, 2);
        assert_eq!(cover.bytes, 10 * 2);
        let lyric = usage.iter().find(|u| u.kind == CacheKind::Lyrics).unwrap();
        assert_eq!(lyric.files, 2, "两份 .lrc");
        let info = usage.iter().find(|u| u.kind == CacheKind::Info).unwrap();
        assert_eq!(info.files, 3, "两份 meta.toml + 一份旧匹配缓存");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_derived_counts_tiers_and_snapshots() {
        let root = temp_root("scan_derived");
        for tier in COVER_TIERS {
            let dir = root.join("covers").join(tier.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("a.jpg"), b"cover").unwrap();
        }
        std::fs::create_dir_all(root.join("lyrics")).unwrap();
        std::fs::write(root.join("lyrics").join("a.json"), b"[]").unwrap();
        std::fs::write(recommend_path(&root), b"rec").unwrap();
        let usage = scan_derived(&root);
        let cover = usage.iter().find(|u| u.kind == CacheKind::Artwork).unwrap();
        assert_eq!(cover.files, 3, "三档各一张");
        let lyric = usage.iter().find(|u| u.kind == CacheKind::Lyrics).unwrap();
        assert_eq!(lyric.files, 1);
        let rec = usage.iter().find(|u| u.kind == CacheKind::Recom).unwrap();
        assert_eq!(rec.files, 1);
        let shuffle = usage
            .iter()
            .find(|u| u.kind == CacheKind::ShuffleWeights)
            .unwrap();
        assert_eq!(shuffle.files, 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn merge_usage_sums_same_kind() {
        let a = vec![CacheUsage {
            kind: CacheKind::Info,
            files: 2,
            bytes: 10,
        }];
        let b = vec![CacheUsage {
            kind: CacheKind::Info,
            files: 3,
            bytes: 20,
        }];
        let merged = merge_usage(&[a, b]);
        let cover = merged.iter().find(|u| u.kind == CacheKind::Info).unwrap();
        assert_eq!((cover.files, cover.bytes), (5, 30));
        assert_eq!(merged.len(), CacheKind::ALL.len());
    }

    #[test]
    fn lru_plan_noop_under_limit() {
        let files = vec![entry(Path::new("a"), "covers", 10, 1)];
        assert!(lru_eviction_plan(files, 100).is_empty());
    }

    #[test]
    fn lru_plan_evicts_oldest_across_categories() {
        // covers 两类字节不同；超限时先从字节最多的类里淘汰最旧文件。
        let files = vec![
            entry(Path::new("cover-old"), "covers", 40, 1),
            entry(Path::new("cover-new"), "covers", 40, 9),
            entry(Path::new("lyric-old"), "lyrics", 20, 2),
            entry(Path::new("lyric-new"), "lyrics", 20, 8),
            entry(Path::new("rec"), "recommend.json", 10, 3),
        ];
        // 总 130，目标 60，需回收 70。
        let plan = lru_eviction_plan(files, 60);
        assert_eq!(plan.first().unwrap(), &PathBuf::from("cover-old"));
        // 两轮后 covers 剩 40、lyrics 剩 20，合计 60 达标，不应动 recommend。
        assert!(!plan.contains(&PathBuf::from("rec")));
        assert!(
            plan.contains(&PathBuf::from("cover-new"))
                || plan.contains(&PathBuf::from("lyric-old"))
        );
        assert!(plan.iter().all(|path| path != &PathBuf::from("lyric-new")));
    }

    #[test]
    fn enforce_limit_removes_files_and_prunes() {
        let root = temp_root("enforce");
        let covers = root.join("covers").join("60");
        std::fs::create_dir_all(&covers).unwrap();
        std::fs::write(covers.join("a.jpg"), b"12345").unwrap();
        std::fs::write(covers.join("b.jpg"), b"12345").unwrap();
        let (removed, reclaimed) = enforce_limit(&root, 5);
        assert_eq!(removed, 1);
        assert_eq!(reclaimed, 5);
        assert_eq!(derived_bytes(&root), 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lyric_cache_round_trip_and_fingerprint_miss() {
        use crate::lyrics::LyricLine;
        let root = temp_root("lyric_cache");
        let key = "abc";
        let lines = vec![LyricLine {
            time: Duration::from_secs(1),
            text: "你好".to_string(),
            char_times: vec![Duration::from_secs(1), Duration::from_millis(1500)],
        }];
        write_lyric_cache_named(&root, key, "fp1", &lines);
        assert_eq!(
            read_lyric_cache_named(&root, key, "fp1"),
            Some(lines.clone())
        );
        assert_eq!(
            read_lyric_cache_named(&root, key, "fp2"),
            None,
            "指纹变化应失效"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lyric_source_fingerprint_starts_with_parse_version() {
        // 解析逻辑升级必须让旧缓存失效：指纹第一段是解析版本，
        // 因此只要 LYRIC_PARSE_VERSION 递增，所有旧缓存自动作废重建。
        let root = temp_root("lyric_fp_version");
        let audio = root.join("song.mp3");
        std::fs::write(&audio, b"fake").unwrap();
        let fp = lyric_source_fingerprint(&audio);
        assert!(
            fp.starts_with(&format!("{LYRIC_PARSE_VERSION}|")),
            "歌词指纹应以解析版本开头，实际 {fp}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lyric_cache_name_follows_qqmusic_convention() {
        // 用户提供的 QQ 音乐实例：Li敖 - 对你说 - 242 - 对你说_qm.qrc
        assert_eq!(
            lyric_cache_name("Li敖", "对你说", 242, "hashkey"),
            "Li敖 - 对你说 - 242 - 对你说_qm"
        );
        // 非法文件名字符清洗
        assert_eq!(
            lyric_cache_name("A/B", "C:D?", 100, "k"),
            "A_B - C_D_ - 100 - C_D__qm"
        );
        // 元数据缺失回退 hash，仍带 _qm 后缀
        assert_eq!(lyric_cache_name("", "歌", 10, "hashkey"), "hashkey_qm");
        assert_eq!(lyric_cache_name("歌手", "", 10, "hashkey"), "hashkey_qm");
    }

    #[test]
    fn named_lyric_cache_round_trip() {
        use crate::lyrics::LyricLine;
        let root = temp_root("named_lyric");
        let name = lyric_cache_name("Li敖", "对你说", 242, "k");
        let lines = vec![LyricLine {
            time: Duration::from_secs(1),
            text: "对你说".to_string(),
            char_times: vec![],
        }];
        write_lyric_cache_named(&root, &name, "fp", &lines);
        assert_eq!(read_lyric_cache_named(&root, &name, "fp"), Some(lines));
        assert_eq!(read_lyric_cache_named(&root, &name, "bad"), None);
        assert!(lyrics_cache_path_named(&root, &name).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clean_and_prune_empty_dirs() {
        let root = temp_root("clean");
        let artwork = make_layout(&root);
        let match_cache = root.join("data").join("match_cache.toml");
        let derived = root.join("data").join("cache");
        let (n, _) = clean_by_kind(CacheKind::Artwork, &derived, &artwork, &match_cache);
        assert_eq!(n, 2);
        assert_eq!(scan_disk(&artwork, &match_cache)[2].files, 0);
        let (n, _) = clean_by_kind(CacheKind::Lyrics, &derived, &artwork, &match_cache);
        assert_eq!(n, 2);
        let (n, _) = clean_by_kind(CacheKind::Info, &derived, &artwork, &match_cache);
        assert_eq!(n, 3, "两份 meta.toml + 一份旧匹配缓存");
        assert!(!match_cache.exists());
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

    #[test]
    fn cache_detail_snapshot_roundtrip_and_expiry() {
        let root = temp_root("detail_snapshot");
        let path = root.join("cache-detail.json");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        let snapshot = CacheDetailSnapshot {
            rows: vec![CacheUsage {
                kind: CacheKind::Info,
                files: 3,
                bytes: 1024,
            }],
            total_bytes: 1024,
            derived_bytes: 2048,
            computed_at: now,
        };
        write_cache_detail_to(&path, &snapshot);
        let loaded = read_cache_detail_from(&path).expect("新鲜快照应可读");
        assert_eq!(loaded.rows, snapshot.rows);
        assert_eq!(loaded.total_bytes, 1024);
        assert_eq!(loaded.derived_bytes, 2048);

        // 过期快照（6 分钟前）应被拒绝
        let stale = CacheDetailSnapshot {
            computed_at: now - 360,
            ..snapshot.clone()
        };
        write_cache_detail_to(&path, &stale);
        assert!(read_cache_detail_from(&path).is_none(), "过期快照应失效");

        // 损坏文件应返回 None
        std::fs::write(&path, b"not json").unwrap();
        assert!(read_cache_detail_from(&path).is_none(), "损坏快照应失效");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compute_cache_detail_groups_by_feature_dirs() {
        let root = temp_root("compute_detail");
        let artwork = root.join("artwork");
        let derived = root.join("cache");
        let match_cache = root.join("match_cache.toml");
        std::fs::create_dir_all(artwork.join("a")).unwrap();
        std::fs::create_dir_all(derived.join("covers/60")).unwrap();
        std::fs::create_dir_all(derived.join("recom")).unwrap();
        std::fs::write(artwork.join("a/cover.jpg"), b"x").unwrap();
        std::fs::write(derived.join("covers/60/k.jpg"), b"y").unwrap();
        std::fs::write(derived.join("recom/daily.json"), b"[]").unwrap();
        std::fs::write(&match_cache, b"m").unwrap();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let got = compute_cache_detail(&artwork, &match_cache, &derived, CacheDetailExtra { now });
        let info = got.rows.iter().find(|r| r.kind == CacheKind::Info).unwrap();
        assert_eq!(info.files, 1, "旧匹配缓存归入歌曲信息");
        let cover = got
            .rows
            .iter()
            .find(|r| r.kind == CacheKind::Artwork)
            .unwrap();
        assert_eq!(cover.files, 2, "历史 artwork + 派生三档各 1 张封面");
        let recom = got
            .rows
            .iter()
            .find(|r| r.kind == CacheKind::Recom)
            .unwrap();
        assert_eq!(recom.files, 1);
        assert_eq!(got.computed_at, now);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn library_fingerprint_is_order_independent() {
        let a = vec!["b".to_string(), "a".to_string()];
        let b = vec!["a".to_string(), "b".to_string(), "a".to_string()];
        assert_eq!(library_fingerprint(&a), library_fingerprint(&b));
        assert_ne!(
            library_fingerprint(&a),
            library_fingerprint(&["c".to_string()])
        );
    }

    #[test]
    fn dated_and_card_snapshots_expire_by_day_and_version() {
        let root = temp_root("snapshots");
        let dated = root.join("ranking").join("taste.json");
        write_dated(&dated, "2026-12-19", "fp1", &vec![1, 2, 3]);
        assert_eq!(
            read_dated::<Vec<i32>>(&dated, "2026-12-19", "fp1"),
            Some(vec![1, 2, 3])
        );
        assert_eq!(read_dated::<Vec<i32>>(&dated, "2026-12-20", "fp1"), None);
        assert_eq!(read_dated::<Vec<i32>>(&dated, "2026-12-19", "fp2"), None);

        let card = root.join("recom").join("daily.json");
        write_card(&card, "2026-12-19", &vec!["a".to_string()]);
        assert_eq!(
            read_card::<Vec<String>>(&card, "2026-12-19"),
            Some(vec!["a".to_string()])
        );
        assert_eq!(read_card::<Vec<String>>(&card, "2026-12-20"), None);
        let _ = std::fs::remove_dir_all(&root);
    }
}
