//! 应用状态数据结构：视图枚举、匹配任务、布局常量与共享小工具。
//!
//! 从 `app/mod.rs` 拆出，供 `app` 各视图子模块通过 `use super::*` 共同使用。

use super::{Icon, Sort, Track, online};
use eframe::egui::{Pos2, Rect};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

/// 标题栏高度（自绘）
pub(crate) const TITLEBAR_H: f32 = 44.0;
/// 展开状态侧栏宽度
pub(crate) const NAV_W: f32 = 236.0;
/// 收起状态侧栏宽度（纯图标）
pub(crate) const NAV_W_COLLAPSED: f32 = 74.0;
/// 浮动播放条高度
pub(crate) const PLAYER_H: f32 = 92.0;
/// 播放页底部操作栏高度（与主播放栏同款，略留一点下方余量）
pub(crate) const PAGE_CONTROLS_H: f32 = 100.0;
/// 卡片与窗口之间的留白
pub(crate) const GAP: f32 = 10.0;
/// 歌单行高（含行间距）
pub(crate) const ROW_HEIGHT: f32 = 54.0;
/// 行本体高度
pub(crate) const ROW_BODY: f32 = 52.0;

/// 主视图
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    /// 首页与推荐（UI-121）
    Home,
    Library,
    Playing,
    Settings,
    /// 收听统计（UI-118）
    Stats,
    /// 歌手 / 专辑独立详情页
    Detail,
    /// 全局搜索独立结果页（Tab 分面）
    Search,
    /// 推荐列表独立二级页（猜你喜欢 / 每日推荐 / 新歌推荐）
    Recommend,
}

/// 推荐二级页的种类：决定标题、说明与数据源。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecommendKind {
    GuessLike,
    Daily,
    NewSongs,
}

impl RecommendKind {
    pub(crate) fn title(self) -> &'static str {
        match self {
            RecommendKind::GuessLike => "猜你喜欢",
            RecommendKind::Daily => "每日推荐",
            RecommendKind::NewSongs => "新歌推荐",
        }
    }

    pub(crate) fn desc(self) -> &'static str {
        match self {
            RecommendKind::GuessLike => "按你的口味为你推荐 · 持续更新",
            RecommendKind::Daily => "每天 20 首 · 试新不重样",
            RecommendKind::NewSongs => "最近没听过的曲目 · 保持新鲜",
        }
    }
}

/// 曲库呈现方式（UI-004）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewMode {
    List,
    Grid,
}

impl ViewMode {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "grid" => Self::Grid,
            _ => Self::List,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::Grid => "grid",
        }
    }
}

/// 左侧导航当前选中的曲目集合
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Collection {
    All,
    Recent,
    Liked,
    Playlist(usize),
}

impl Collection {
    /// 最近播放按真实播放时间倒序展示，不参与任何表头排序。
    pub(crate) fn sortable(self) -> bool {
        self != Self::Recent
    }

    /// 点播语义分派：乐库走「单曲注入并立即播放」，绝不把整个乐库物化进队列
    /// （曲目数可达数千，且正式版乐库会隐藏）；最近 / 喜欢 / 自建歌单走
    /// 「用当前可见列表整份重建队列」。全局大搜索复用单曲注入语义。
    pub(crate) fn activates_single_track(self) -> bool {
        matches!(self, Self::All)
    }

    /// 写入配置，供重启后把续播曲目的高亮放回原列表。
    pub(crate) fn key(self) -> String {
        match self {
            Self::All => "all".to_string(),
            Self::Recent => "recent".to_string(),
            Self::Liked => "liked".to_string(),
            Self::Playlist(index) => format!("playlist:{index}"),
        }
    }

    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "recent" => Self::Recent,
            "liked" => Self::Liked,
            _ if value.starts_with("playlist:") => value["playlist:".len()..]
                .parse::<usize>()
                .map(Self::Playlist)
                .unwrap_or(Self::All),
            _ => Self::All,
        }
    }
}

/// 歌单顺序规则：最近播放固定按播放时间倒序，不参与表头排序；
/// 三态排序（升序 / 降序 / 最新添加）：`sort=None` 表示「最新添加」，保持集合天然顺序
/// （乐库为扫描顺序，喜欢 / 歌单为添加顺序），不再强制回落到标题升序。
pub(crate) fn apply_list_order(
    tracks: &[Track],
    indices: &mut [usize],
    collection: Collection,
    sort: Option<Sort>,
) {
    if !collection.sortable() {
        return;
    }
    if let Some(sort) = sort {
        crate::sort::sort_indices(tracks, indices, sort);
    }
    // None = 最新添加：保持天然顺序，不排序。
}

/// 浮层遮挡判定：点击位置落在任一浮层内时，由该浮层自己处理右键菜单。
pub(crate) fn in_overlay_rects(pos: Pos2, rects: impl IntoIterator<Item = Option<Rect>>) -> bool {
    rects.into_iter().flatten().any(|rect| rect.contains(pos))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoopMode {
    /// 列表循环：播完队尾回到队首，周而复始。
    List,
    /// 单曲循环：播完重播当前曲。
    One,
    /// 顺序播放：按队列顺序播，播完最后一首即停止（不循环）。
    Sequential,
    /// 随机播放：队列保持自然顺序，切曲时按热度加权跳转。
    Shuffle,
}

impl LoopMode {
    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "one" => Self::One,
            "sequential" => Self::Sequential,
            "shuffle" => Self::Shuffle,
            _ => Self::List,
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::List => "list",
            Self::One => "one",
            Self::Sequential => "sequential",
            Self::Shuffle => "shuffle",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::List => "列表循环",
            Self::One => "单曲循环",
            Self::Sequential => "顺序播放",
            Self::Shuffle => "随机播放",
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::List => Icon::Loop,
            Self::One => Icon::LoopOne,
            Self::Sequential => Icon::Sequential,
            Self::Shuffle => Icon::Shuffle,
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            Self::List => Self::One,
            Self::One => Self::Sequential,
            Self::Sequential => Self::Shuffle,
            Self::Shuffle => Self::List,
        }
    }

    /// 是否是「非循环」的顺序语义（自然播完队尾后停止）。
    pub(crate) fn stops_at_end(self) -> bool {
        self == Self::Sequential
    }
}

/// 右下角浮动提示
pub(crate) struct Toast {
    pub(crate) text: String,
    pub(crate) at: Instant,
}

impl Toast {
    pub(crate) fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            at: Instant::now(),
        }
    }
}

/// 网格视图中的专辑分组
#[derive(Clone)]
pub(crate) struct AlbumGroup {
    pub(crate) album: String,
    pub(crate) artist: String,
    pub(crate) cover: usize,
    pub(crate) tracks: Vec<usize>,
}

/// 列表列坐标（表头与行共用）
#[derive(Clone, Copy)]
pub(crate) struct Columns {
    /// 勾选 / 序号 / 播放态
    pub(crate) num_x: f32,
    pub(crate) cover_l: f32,
    pub(crate) title_l: f32,
    pub(crate) artist_l: f32,
    pub(crate) album_l: f32,
    pub(crate) dur_r: f32,
    pub(crate) heart_x: f32,
}

impl Columns {
    pub(crate) fn for_width(width: f32) -> Self {
        let title_l = 100.0;
        let artist_l = (title_l + (width - title_l) * 0.42).max(title_l + 120.0);
        let album_l = (title_l + (width - title_l) * 0.66).max(artist_l + 70.0);
        Self {
            num_x: 22.0,
            cover_l: 42.0,
            title_l,
            artist_l,
            album_l,
            dur_r: width - 18.0,
            heart_x: width - 76.0,
        }
    }
}

/// 把搜索框输入拆成多个关键词（支持「周杰伦 晴天」这类多词组合，全部命中才显示）。
pub(crate) fn search_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|term| term.to_lowercase())
        .collect()
}

/// 歌手 / 专辑分类页的筛选类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DetailKind {
    Artist,
    Album,
}

impl DetailKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Artist => "歌手",
            Self::Album => "专辑",
        }
    }

    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::Artist => Icon::MusicNote,
            Self::Album => Icon::Tag,
        }
    }
}

/// 当前打开的歌手 / 专辑分类页：按名称筛选曲库。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TrackDetail {
    pub(crate) kind: DetailKind,
    pub(crate) name: String,
}

/// 猜你喜欢接力流的游标状态：候选池按推荐算法排序，分批追加进播放队列。
#[derive(Clone, Debug)]
pub(crate) struct GuessFlow {
    /// 算法候选（曲库索引），已按猜你喜欢权重排序
    pub(crate) candidates: Vec<usize>,
    /// 下一个待消费的候选位置
    pub(crate) cursor: usize,
    /// 已经进入过队列的曲目，避免接力重复
    pub(crate) used: std::collections::HashSet<usize>,
}

/// 曲目信息编辑对话框缓冲。
pub(crate) struct MetaEdit {
    pub(crate) index: usize,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
}

/// 在线匹配任务类型。单曲自动匹配入口已取消，整库匹配统一为完整匹配。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MatchTask {
    All,
}

impl MatchTask {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "封面 / 歌词 / 信息",
        }
    }
}

/// 单曲后台匹配结果（后台线程 → 界面）
pub(crate) struct MatchDone {
    pub(crate) path: PathBuf,
    pub(crate) task: MatchTask,
    pub(crate) outcome: online::Outcome,
}

/// 后台任务事件：单曲结果 / 批量结束（含提前停止原因）
pub(crate) enum OnlineEvent {
    Done(MatchDone),
    BatchEnded(String),
}

/// 批量匹配进度
pub(crate) struct BatchState {
    pub(crate) total: usize,
    pub(crate) done: usize,
    pub(crate) ok: usize,
    pub(crate) fail: usize,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) label: String,
}

/// 曲目右键 / 更多按钮菜单选中的动作（列表行、首页大家都在听、独立搜索页共用）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrackMenuAction {
    Play,
    PlayNext,
    ToggleFav,
    ViewArtist,
    ViewAlbum,
    EditMeta,
    AddTo(usize),
    NewPlaylist,
    Match,
    ClearLyrics,
    Remove,
}

/// 需要进行破坏性确认的操作
// Delete* 前缀表达「破坏性操作」这一共同语义，保留比缩写更直观。
#[allow(clippy::enum_variant_names)]
#[derive(Clone, Debug)]
pub(crate) enum Confirm {
    DeleteTracks {
        indices: Vec<usize>,
        from_playlist: Option<usize>,
    },
    DeletePlaylist(usize),
    DeletePlaylists(Vec<usize>),
}

pub(crate) struct OnlineState {
    pub(crate) rx: Receiver<OnlineEvent>,
    pub(crate) batch: Option<BatchState>,
}

/// 在线匹配窗口：一个候选（曲目信息 / 歌词二选一）
#[derive(Clone, Debug)]
pub(crate) struct MatchItem {
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    pub(crate) source: online::Source,
    pub(crate) cover_url: String,
    /// 歌词正文（歌词候选时非空）
    pub(crate) text: String,
    /// 歌词是否带逐字时间轴（KRC / QRC 转换结果为 true）。
    pub(crate) word_lyric: bool,
    /// 预览用封面字节（异步下载后填入）
    pub(crate) cover: Option<Vec<u8>>,
    /// 匹配百分比（内核多维评分）
    pub(crate) score: u8,
}

impl MatchItem {
    pub(crate) fn from_info(info: online::TrackInfo) -> Self {
        Self {
            title: info.title,
            artist: info.artist,
            album: info.album,
            source: info.source,
            cover_url: info.cover_url,
            text: String::new(),
            word_lyric: false,
            cover: None,
            score: info.score,
        }
    }

    pub(crate) fn from_lyric(choice: online::LyricChoice) -> Self {
        let word_lyric = crate::lyrics::has_word_timeline(&choice.text);
        Self {
            title: choice.title,
            artist: choice.artist,
            album: choice.album,
            source: choice.source,
            cover_url: String::new(),
            text: choice.text,
            word_lyric,
            cover: None,
            score: choice.score,
        }
    }

    /// 歌词类型标签：用于候选列表与预览，明确区分普通 / 逐字歌词。
    pub(crate) fn lyric_kind_label(&self) -> &'static str {
        if self.text.trim().is_empty() {
            "无歌词"
        } else if self.word_lyric {
            "逐字 LRC"
        } else {
            "普通 LRC"
        }
    }

    /// 候选列表副标题：`艺人 · 来源 · 匹配度 · 歌词类型`
    pub(crate) fn subtitle(&self) -> String {
        let mut out = format!("{} · {}", self.artist, self.source.label());
        if !self.text.is_empty() {
            out.push_str(" · ");
            out.push_str(self.lyric_kind_label());
        }
        if self.score > 0 {
            out.push_str(&format!(" · {}%", self.score));
        }
        out
    }
}

/// 单个源按需搜索完成的结果
pub(crate) struct MatchFetchDone {
    pub(crate) tab: u8,
    pub(crate) source: usize,
    pub(crate) result: Result<Vec<MatchItem>, String>,
}

/// 匹配窗口后台事件：来源搜索完成 / 选中候选的封面下载完成。
pub(crate) enum MatchEvent {
    Fetched(MatchFetchDone),
    Cover {
        url: String,
        result: Result<Vec<u8>, String>,
    },
}

/// 应用匹配信息时，非首条候选的封面改为后台下载，避免慢网络卡住界面。
pub(crate) struct CoverApplyDone {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<Vec<u8>, String>,
}

/// 匹配确认 / 整库匹配后的内嵌写入移到后台：MP3 写 ID3v2 会整文件重写，
/// 留在 UI 线程会让界面卡住。结果只需回报日志，外置 sidecar 已同步写好。
pub(crate) struct EmbedApplyDone {
    pub(crate) path: PathBuf,
    pub(crate) result: Result<crate::embed::EmbedReport, String>,
}

/// 在线匹配独立窗口状态。
/// 按需搜索：打开窗口不发起请求，用户点到某个源才搜索该源并缓存；
/// 切回已搜索过的源只读缓存，不再请求。
pub(crate) struct MatchPicker {
    /// 目标曲目在 tracks 中的下标
    pub(crate) index: usize,
    /// 当前标签：0 = 曲目信息 / 封面，1 = 歌词
    pub(crate) tab: u8,
    /// 当前源下标（索引对应标签的源列表）
    pub(crate) source: usize,
    /// 每个标签各自记住上次选择的源，切换标签时回到该源但不自动请求
    pub(crate) tab_sources: [usize; 2],
    /// 各源缓存：(tab, source) -> 候选列表。搜索成功后写入，切源直接读取。
    pub(crate) cache: HashMap<(u8, usize), Vec<MatchItem>>,
    /// 仍在搜索中的源集合（用于状态提示，切到未完成的源显示"搜索中"）
    pub(crate) pending: BTreeSet<(u8, usize)>,
    /// 该来源是否有过结果（含空结果）。false 表示从未搜索过，需要按需拉取。
    pub(crate) searched: BTreeSet<(u8, usize)>,
    /// 当前展示的候选与选中项（从缓存派生）
    pub(crate) items: Vec<MatchItem>,
    pub(crate) selected: usize,
    pub(crate) status: String,
    /// 取消标志：窗口关闭时置位，后台线程检测到后停止后续搜索
    pub(crate) cancel: Arc<AtomicBool>,
    /// 按需搜索的后台结果队列（发送端随窗口状态走，无需额外挂在 App 上）
    pub(crate) tx: Sender<MatchEvent>,
    pub(crate) rx: Receiver<MatchEvent>,
    /// 正在后台下载的候选封面 URL（避免同一张图重复请求）
    pub(crate) cover_pending: BTreeSet<String>,
    /// 尝试失败的封面 URL（避免每帧反复重试同一张图）
    pub(crate) cover_failed: BTreeSet<String>,
    pub(crate) rect: Option<Rect>,
    pub(crate) open: bool,
    /// 打开淡入进度（0→1）
    pub(crate) anim: f32,
}

impl MatchPicker {
    /// 切换标签：只换视图并恢复该标签上次选择的来源，**不发起任何请求**。
    pub(crate) fn select_tab(&mut self, tab: u8) {
        if tab >= 2 || self.tab == tab {
            return;
        }
        let source = self.tab_sources[tab as usize];
        let key = (tab, source);
        self.tab = tab;
        self.source = source;
        self.selected = 0;
        self.items = self.cache.get(&key).cloned().unwrap_or_default();
        self.status = if self.pending.contains(&key) {
            "该来源搜索中…".to_string()
        } else if let Some(items) = self.cache.get(&key) {
            if items.is_empty() {
                "该来源没有匹配结果".to_string()
            } else {
                format!("找到 {} 条候选", items.len())
            }
        } else {
            "点击来源开始搜索".to_string()
        };
    }

    pub(crate) fn new(index: usize) -> Self {
        let (tx, rx) = channel();
        Self {
            index,
            tab: 0,
            source: 0,
            tab_sources: [0, 0],
            cache: HashMap::new(),
            pending: BTreeSet::new(),
            searched: BTreeSet::new(),
            items: Vec::new(),
            selected: 0,
            status: String::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            cover_pending: BTreeSet::new(),
            cover_failed: BTreeSet::new(),
            rect: None,
            open: true,
            anim: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_tab_switch_never_triggers_search() {
        let mut picker = MatchPicker::new(0);
        picker.status = "选择来源后开始搜索".to_string();
        picker.select_tab(1);
        assert_eq!(picker.tab, 1);
        assert!(picker.pending.is_empty(), "切标签不应发起请求");
        assert!(picker.searched.is_empty(), "切标签不应把来源标记为已搜索");
        assert!(picker.items.is_empty());
        assert_eq!(picker.status, "点击来源开始搜索");
        // 记住每个标签各自的来源，但同样不自动请求
        picker.tab_sources[1] = 3;
        picker.select_tab(0);
        picker.select_tab(1);
        assert_eq!(picker.source, 3);
        assert!(picker.pending.is_empty());
    }

    #[test]
    fn loop_mode_parse_key_round_trip() {
        for mode in [
            LoopMode::List,
            LoopMode::One,
            LoopMode::Sequential,
            LoopMode::Shuffle,
        ] {
            assert_eq!(LoopMode::parse(mode.key()), mode);
        }
        // 未知值回退到列表循环；旧配置不认识 sequential 也不会崩。
        assert_eq!(LoopMode::parse("unknown"), LoopMode::List);
    }

    #[test]
    fn loop_mode_cycles_through_all_four() {
        let mut mode = LoopMode::List;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(mode);
            mode = mode.next();
        }
        assert_eq!(
            seen,
            vec![
                LoopMode::List,
                LoopMode::One,
                LoopMode::Sequential,
                LoopMode::Shuffle,
            ]
        );
        assert_eq!(mode, LoopMode::List, "四次循环应回到起点");
    }

    #[test]
    fn only_sequential_stops_at_end() {
        assert!(!LoopMode::List.stops_at_end());
        assert!(!LoopMode::One.stops_at_end());
        assert!(LoopMode::Sequential.stops_at_end());
        assert!(!LoopMode::Shuffle.stops_at_end());
    }

    #[test]
    fn only_catalog_activates_single_track() {
        // 乐库（含全局搜索）禁止整库入队，只注入单曲；
        // 最近 / 喜欢 / 自建歌单整份物化当前可见列表。
        assert!(Collection::All.activates_single_track());
        assert!(!Collection::Recent.activates_single_track());
        assert!(!Collection::Liked.activates_single_track());
        assert!(!Collection::Playlist(0).activates_single_track());
        assert!(!Collection::Playlist(42).activates_single_track());
    }

    #[test]
    fn search_supports_multiple_terms_across_fields() {
        let terms = search_terms("周杰伦  晴天");
        assert_eq!(terms.len(), 2);
        let hit = |t: &str, a: &str, al: &str, q: &str| {
            crate::search::matches_search_plain(t, a, al, &search_terms(q))
        };
        assert!(hit("晴天", "周杰伦", "叶惠美", "周杰伦  晴天"));
        assert!(!hit("晴天", "孙燕姿", "叶惠美", "周杰伦  晴天"));
        assert!(hit("Anything", "Artist", "Album", "  "));
        assert!(hit("七里香", "周杰伦", "七里香", "七里"));
        // 拼音首字母同样命中（批次4 新能力）
        assert!(hit("晴天", "周杰伦", "叶惠美", "qt zjl"));
    }

    #[test]
    fn artist_search_does_not_leak_into_unrelated_tracks() {
        // 搜索只按歌名 / 歌手 / 专辑匹配；歌词不参与结果筛选。
        // 搜「邓川」必须只命中歌手为邓川的曲目，歌词里恰好出现的同音片段不算。
        let hit = |title: &str, artist: &str, album: &str| {
            crate::search::matches_search_plain(title, artist, album, &search_terms("邓川"))
        };
        assert!(hit("山河", "邓川", "山河正式版"));
        assert!(!hit("为时已晚", "励志豪", "为时已晚（粤语版）"));
        assert!(!hit("故事还长", "鱼蛋", "故事还长（粤语版）"));
        assert!(!hit("蒲公英的约定", "周杰伦", "叶惠美"));
    }
}
