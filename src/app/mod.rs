//! 主界面骨架：自绘标题栏 + 左侧导航 + 内容卡片 + 浮动播放条 + 全屏播放页。
//!
//! 布局约定（见 REQ-001 4.7）：
//! - 窗口去掉系统标题栏，标题栏自绘（含最小化/最大化/关闭与边缘缩放热区）。
//! - 只有「一张内容卡片 + 一条浮动播放条」，不用 1px 硬分隔线划分区域。
//! - 播放页占满整个窗口，导航与播放条都不再显示，播放控件移入页面底部。
//! - 列表表头与行共用 `Columns` 计算出的列坐标，保证永远对齐。
//! - 所有文本绘制都走 `theme::text_*`，垂直居中按行盒统一计算，字号混用也不会错位。

mod detail_view;
mod helpers;
mod home_view;
mod library_view;
mod lyric_settings_view;
mod match_view;
mod matching;
mod nav;
mod player_bar;
mod playing_view;
mod queue;
mod recommend_view;
mod search_view;
mod settings_view;
mod state;
mod stats_view;
mod titlebar;

pub(crate) use helpers::*;
pub(crate) use state::*;

/// 显示在主窗口标题栏与「关于」页的版本号。
pub const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
/// 应用名称。
pub const APP_TITLE: &str = "韵律Music";
/// 随机跳转每播多少首重算一次权重表（避免每首都 O(n) 扫描曲库）。
const JUMP_RECALC: usize = 10;

use crate::audio::AudioEngine;
use crate::config::Config;
use crate::cover::{CoverCache, DominantColors, ThemeColors};
use crate::effects::{DspMode, EqSettings, FxPreset, Preset};
use crate::icons::{self, Icon};
use crate::keymap;
use crate::library::{self, ImportMode, Track};
use crate::lyrics;
use crate::online;
use crate::paths;
use crate::recommend;
use crate::search;
use crate::shuffle;
use crate::smtc;
use crate::sort::{Sort, SortKey};
use crate::store::Store;
use crate::theme::{self, AccentTheme, Palette, ThemeMode};
use crate::widgets;
use eframe::egui::{
    self, Align, Color32, CursorIcon, FontId, Id, Layout, Pos2, Rect, Sense, Vec2, pos2, vec2,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 曲库重扫后按「曲目路径」把下标型状态映射到新曲库。
///
/// 下标会因为新增 / 删除 / 排序变化而位移，直接用旧下标会跳错歌。
/// 映射不到的曲目（被移出曲库）直接丢弃；返回的游标指向当前曲目在新队列里的位置。
/// 纯函数，单独测试，避免依赖完整 `MusicApp`。
fn remap_indices_by_path(
    old_paths: &[PathBuf],
    new_paths: &[PathBuf],
    current_path: Option<&PathBuf>,
    play_queue: &[usize],
    queue_source: &[usize],
    queue_removed: &HashSet<usize>,
) -> (Option<usize>, Vec<usize>, Vec<usize>, HashSet<usize>, usize) {
    let new_index: HashMap<&std::path::Path, usize> = new_paths
        .iter()
        .enumerate()
        .map(|(index, path)| (path.as_path(), index))
        .collect();
    let translate = |old: usize| -> Option<usize> {
        old_paths
            .get(old)
            .and_then(|path| new_index.get(path.as_path()).copied())
    };
    let current = current_path.and_then(|path| new_index.get(path.as_path()).copied());
    let queue: Vec<usize> = play_queue
        .iter()
        .filter_map(|&old| translate(old))
        .collect();
    let source: Vec<usize> = queue_source
        .iter()
        .filter_map(|&old| translate(old))
        .collect();
    let removed: HashSet<usize> = queue_removed
        .iter()
        .filter_map(|&old| translate(old))
        .collect();
    let cursor = current
        .and_then(|index| queue.iter().position(|&item| item == index))
        .unwrap_or(0);
    (current, queue, source, removed, cursor)
}

/// 当前曲目的收听会话：累计真实播放秒数（暂停不计、seek 不影响），
/// 切歌 / 停止时交给 Store 按听满规则结算为有效播放。
#[derive(Clone, Debug)]
struct ListenSession {
    key: String,
    track_secs: f32,
    listened: f32,
}

/// 检索索引签名：曲目数或任一曲目的 标题/歌手/专辑 变化都会改变签名，
/// 供 `ensure_search_index` 判断是否需要重建预计算索引。纯函数、可单测。
fn search_signature(tracks: &[Track]) -> u64 {
    let mut sig: u64 = 0xcbf2_9ce4_8422_2325;
    for track in tracks {
        for field in [&track.title, &track.artist, &track.album] {
            for byte in field.as_bytes() {
                sig ^= *byte as u64;
                sig = sig.wrapping_mul(0x100_0000_01b3);
            }
            sig ^= 0xff;
            sig = sig.wrapping_mul(0x100_0000_01b3);
        }
    }
    sig
}

/// 单曲注入：把目标曲移到「当前曲之后」的下一首位，返回新队列与插入位置。
///
/// 已在队列中先摘除再插入 —— 是剪切（move-to-next）而非复制；
/// 纯函数，单独测试，避免依赖完整 `MusicApp`（需要 eframe 上下文）。
fn inject_next_in_queue(
    queue: &[usize],
    current: Option<usize>,
    index: usize,
) -> (Vec<usize>, usize) {
    let mut next: Vec<usize> = queue
        .iter()
        .copied()
        .filter(|&item| item != index)
        .collect();
    let position = next
        .iter()
        .position(|&item| Some(item) == current)
        .map(|position| position + 1)
        .unwrap_or(0)
        .min(next.len());
    next.insert(position, index);
    (next, position)
}

/// 整份列表入队时，定位起始曲目在队列里的游标；万一不在列表里兜底为 0。
/// 纯函数，单独测试，便于锁定「点第 N 首就从第 N 首开始播」的语义。
fn queue_cursor_for(order: &[usize], start: usize) -> usize {
    order.iter().position(|&item| item == start).unwrap_or(0)
}

/// 后台曲库任务的结果（扫描 / 导入 + 扫描），在 UI 线程统一应用。
enum BgLibraryResult {
    /// 冷启动首扫：曲库为空，带回首次扫描结果，由 UI 线程完成续播恢复。
    Startup { tracks: Vec<Track> },
    /// 单纯重扫：带回新曲库与当前曲目路径，由 UI 线程重映射队列。
    Rescan {
        tracks: Vec<Track>,
        current_path: Option<PathBuf>,
    },
    /// 导入 + 随后重扫：带回导入统计、要补登记的链接路径与新曲库。
    Import {
        report: library::ImportReport,
        mode: library::ImportMode,
        tracks: Vec<Track>,
        current_path: Option<PathBuf>,
    },
}

/// 曲库后台任务的状态。
struct BgLibraryJob {
    label: String,
    rx: Receiver<BgLibraryResult>,
}

/// 歌词滚动补间：非弹簧缓动曲线的一次滚动动画状态。
#[derive(Clone, Copy)]
struct LyricScrollTween {
    from: f32,
    to: f32,
    started: Instant,
    delay_ms: f32,
    duration_ms: f32,
    easing: crate::core::lyric_effect::ScrollEasing,
}

pub struct MusicApp {
    tracks: Vec<Track>,
    /// 冷启动首扫进行中：曲库区域显示骨架 / 「扫描中」，完成后自动落库。
    startup_scanning: bool,
    /// 扫描 / 导入后台任务；UI 每帧轮询，期间显示进度且不重复发起。
    bg_library: Option<BgLibraryJob>,
    visible: Vec<usize>,
    grid: Vec<AlbumGroup>,
    /// 预计算的检索索引（标题/歌手/专辑 → 全拼/首字母/英文 token），曲目变更时惰性重建。
    search_docs: Vec<search::SearchDocument>,
    search_docs_sig: u64,
    /// 当前搜索下命中歌词的曲目 → 命中位置，用于结果条目显示命中句。
    lyric_hit_map: HashMap<usize, search::LyricHit>,
    search: String,
    selected: Option<usize>,
    /// 批量勾选
    selection: BTreeSet<usize>,
    select_mode: bool,
    current: Option<usize>,
    audio: Option<AudioEngine>,
    volume: f32,
    volume_before_mute: f32,
    mode: LoopMode,
    config: Config,
    store: Store,
    /// 当前曲目的收听会话，切歌 / 停止时结算为有效播放
    listen_session: Option<ListenSession>,
    toast: Option<Toast>,
    was_empty: bool,
    seek_secs: f32,
    /// 正在拖动进度条：dragging 期间 tick 不用播放位置覆盖显示值，也不 seek。
    seek_dragging: bool,
    pending_seek: Option<Duration>,
    /// seek 后的本地稳定期（秒）：coarse seek 的音频线程会把 position 回填到关键帧落点，
    /// 直接读它会让扫色先跳到目标再被拉回，出现「声音比扫色快」。锁定期内改用本地时钟推进。
    seek_settle: f32,
    /// 配置待落盘时间：音量 / EQ / 歌词偏移等滑杆高频变动时只记时间，
    /// 停手 500ms 后才真正写盘，避免拖一次滑杆写几十次。
    config_dirty_at: Option<Instant>,
    /// 连续解码失败次数：全坏文件时避免每帧自动跳曲 + 弹 toast 刷屏。
    load_failures: usize,
    /// 上一次手动切曲时间：快速连点上一曲 / 下一曲时去抖，避免连续重载多次。
    last_manual_skip: Option<Instant>,
    /// 启动时恢复的播放进度，首次播放该曲目时生效
    resume_pos: Option<Duration>,
    view: View,
    /// 退出播放页后回到的视图
    previous_view: View,
    /// 全局页面导航历史：标题栏前进 / 后退按钮使用（不含播放页开合）
    nav_back: Vec<View>,
    nav_forward: Vec<View>,
    /// 前进 / 后退刚切到的目标 body，下一帧据此跳过历史记录，避免自记录
    nav_suppress: Option<View>,
    view_mode: ViewMode,
    collection: Collection,
    covers: CoverCache,
    accent: AccentTheme,
    /// 上次写入 egui 全局样式的键；仅在强调色或调色板变化时重建样式
    style_key: Option<(AccentTheme, Palette)>,
    theme_mode: ThemeMode,
    /// 明暗插值进度（0 = 白天，1 = 夜晚）
    theme_blend: f32,
    /// 歌手 / 专辑分类页筛选；None 表示普通集合
    detail: Option<TrackDetail>,
    /// 本帧收集、下一帧统一处理的分类页跳转请求。
    /// 绘制过程中直接改 detail / visible 会让正在遍历的行下标失效并闪退。
    pending_detail: Option<TrackDetail>,
    /// 打开分类页前所在的集合，返回时恢复
    detail_from: Collection,
    /// 曲目信息编辑对话框
    edit_meta: Option<MetaEdit>,
    /// 歌单重命名对话框：(歌单下标, 缓冲名称)
    playlist_rename: Option<(usize, String)>,
    /// 主视图切换淡入进度
    view_fade: f32,
    /// 是否已播放过首次淡入（后续切页不再重播，避免切回来闪一下）
    view_fade_started: bool,
    last_body_view: View,
    /// 播放 / 暂停淡入淡出增益（0~1）
    fade_gain: f32,
    fade_target: f32,
    /// 淡出完成后真正暂停
    pause_pending: bool,
    /// 界面动画累计秒数（极光、均衡器）
    clock: f32,
    /// 极光强度（播放时渐亮、暂停时渐灭）
    aurora: f32,
    /// 切歌极光过渡进度：0 = 刚开始，1 = 新配色已完全落位
    aurora_progress: f32,
    /// 切歌前 / 后的极光配色（过渡的两个端点）
    aurora_from: [Color32; 3],
    aurora_to: [Color32; 3],
    /// 本次切歌方向：1 下一曲、-1 上一曲
    aurora_dir: i8,
    /// 下一次载入曲目时使用的方向，由 advance 写入、start_track 消费
    aurora_dir_hint: i8,
    /// 切歌过渡期间的旧封面曲目索引（无过渡为 None）
    cover_switch_from: Option<usize>,
    /// 切歌过渡进度：0 = 刚开始，1 = 新封面完全落位
    cover_switch_t: f32,
    /// 鼠标视差平滑后的归一化倾斜量（-1..1）
    cover_tilt: egui::Vec2,
    /// 播放页进入/退出动画进度
    zoom: f32,
    zoom_target: f32,
    zoom_from: Rect,
    /// 播放条上一次布局位置（作为缩放入场起点）
    player_rect: Rect,
    /// 歌词滚动位置（小数行号，用于平滑过渡）
    lyric_pos: f32,
    /// 歌词滚动速度：弹簧动画用，切歌时必须清零
    lyric_velocity: f32,
    lyric_ready: bool,
    /// 歌词拖拽预览：按住拖动查看前后歌词，停手片刻自动回到播放行。
    lyric_drag_active: bool,
    lyric_drag_moved: bool,
    lyric_drag_last_y: f32,
    /// 竖排拖拽用：记录按下点的 X（横排仍用 lyric_drag_last_y）。
    lyric_drag_last_x: f32,
    lyric_drag_idle_at: Option<Instant>,
    lyric_previewing: bool,
    /// 歌词拖拽回弹期：停手待机结束后用柔和的指数缓动回到正在播放的行，落位后清除。
    lyric_rebounding: bool,
    /// 当前行每个字的缩放倍率与速度（长音节缩放只作用于正在拖音的字，临界阻尼平滑过渡）
    lyric_glyph_scale: Vec<f32>,
    /// 缩放向量对应的真实歌词行下标；切换行时重置
    lyric_scale_line: usize,
    /// 3D 歌词跟随鼠标的平滑倾斜输入（-1..1）
    lyric_d3_mouse: egui::Vec2,
    /// 歌词动效时钟：只在播放时前进，暂停后呼吸 / 浮动 / 3D / 间奏点冻结在当前位置，
    /// 既避免暂停时持续重绘，也避免恢复绘制时相位突跳。
    lyric_anim_time: f32,
    /// 非弹簧滚动缓动的补间状态
    lyric_scroll_tween: Option<LyricScrollTween>,
    /// 上次滚动目标行（用于检测目标变化并启动新的补间 / 延迟）
    lyric_scroll_target: f32,
    /// 光圈音频驱动脉冲的 UI 层慢速平滑值（避免 RMS/FFT 的逐帧闪动）。
    glow_smooth: f32,
    /// 上一帧时间与步长
    last_frame: Instant,
    dt: f32,
    /// 播放条左侧歌词跑马灯累计偏移
    bar_scroll: f32,
    /// 当前曲目的封面取色
    bar_colors: Option<DominantColors>,
    bar_colors_key: Option<PathBuf>,
    /// 曲库目录编辑缓冲
    dir_edit: String,
    /// 导入面板
    import_open: bool,
    import_path: String,
    /// 新建歌单输入
    playlist_open: bool,
    playlist_name: String,
    /// 搜索框请求聚焦（Ctrl+F）
    focus_search: bool,
    /// 在线匹配
    online: Option<OnlineState>,
    online_status: Option<String>,
    /// 在线匹配独立窗口（右键歌词 / 曲目打开）
    match_picker: Option<MatchPicker>,
    /// 应用匹配信息后的后台封面下载
    cover_apply: Option<std::sync::mpsc::Receiver<CoverApplyDone>>,
    /// Windows 系统媒体控制：媒体键事件通道 + 元数据更新句柄。
    smtc_button_rx: Receiver<smtc::SmtcButton>,
    smtc: Option<smtc::SmtcHandle>,
    /// 上次推送给 SMTC 的状态键，避免每帧重复更新元数据。
    smtc_state_key: Option<(PathBuf, bool, u64, u64)>,
    /// 缓存已缩放到 256px 的封面字节：进度每秒变化都会触发 SMTC 更新，
    /// 同一首歌封面不变，不该每秒在 UI 线程重新解码+缩放+编码大图。
    smtc_cover_scaled: Option<(PathBuf, u64, Vec<u8>)>,
    /// 歌词样式设置窗口是否打开
    lyric_settings_open: bool,
    /// 播放页/歌词设置窗口当前选中的子卡片（0 专辑封面 / 1 歌词样式 / 2 歌词效果 / 3 叠层 / 4 视觉风格）
    lyric_settings_tab: u8,
    /// 歌词设置窗口实际矩形（点击外部关闭用）
    lyric_settings_rect: Option<Rect>,
    /// 刚打开歌词设置时跳过一次外部点击判定，避免被打开动作自身误关
    lyric_settings_guard: bool,
    /// 歌词右键弹出菜单：Some(弹出位置的屏幕坐标) 表示打开
    lyric_ctx_menu: Option<Pos2>,
    /// 歌词右键菜单实际矩形（点击外部关闭用）
    lyric_ctx_menu_rect: Option<Rect>,
    /// 歌词偏移小窗（从播放页右键菜单打开）
    lyric_offset_open: bool,
    lyric_offset_rect: Option<Rect>,
    lyric_offset_guard: bool,
    /// 定期保存播放进度
    last_save: Instant,
    /// 滚轮平滑动画的续帧截止时间
    wheel_until: Instant,
    /// 当前集合的排序（None = 保持集合天然顺序）
    sort: Option<Sort>,
    /// 每个集合各自记住用户点过的表头排序；没点过则用天然顺序。
    /// 喜欢 / 歌单的天然顺序就是添加时间倒序（新加入在最顶）。
    sorts: HashMap<String, Sort>,
    /// 唯一播放队列：无论哪种播放模式，实际顺序都在这里（QQ 音乐式固定队列）
    play_queue: Vec<usize>,
    play_cursor: usize,
    play_seed: u64,
    /// 推荐列表二级页当前种类
    recommend_kind: RecommendKind,
    /// 猜你喜欢接力：算法候选池（按序消费）与已入队曲目，剩余 ≤5 首时再补 5 首。
    guess_flow: Option<GuessFlow>,
    /// 随机跳转的权重缓存（与 play_queue 对齐）；每播 JUMP_RECALC 首才重算，省算力。
    jump_weights: Vec<f32>,
    /// 距离上次重算权重已经跳过的曲数。
    jump_since_recalc: usize,
    /// 右键「下一首播放」指定的曲目：下一次切曲强制播它，随机模式也覆盖跳转。
    play_next_override: Option<usize>,
    /// 建立队列时所在集合与列表自然顺序，用于判断跨列表点播及模式切换
    queue_scope: Option<Collection>,
    queue_source: Vec<usize>,
    /// 队列浮层
    queue_open: bool,
    queue_select: bool,
    /// 上一帧浮层的实际矩形，用于判断点击是否发生在浮层外
    queue_rect: Option<Rect>,
    /// 本帧队列图标刚刚切换过状态，跳过一次「点击外部关闭」判定
    queue_toggle_guard: bool,
    /// 播放页均衡器浮层
    eq_open: bool,
    eq_rect: Option<Rect>,
    eq_toggle_guard: bool,
    /// 队列浮层里的勾选
    queue_selection: BTreeSet<usize>,
    /// 批量「加入歌单」浮层
    batch_playlist_picker: bool,
    /// 整库匹配：一键匹配前的「选择匹配源」弹窗
    match_source_picker: bool,
    match_source_rect: Option<Rect>,
    match_source_guard: bool,
    /// 队列里被手动移除的曲目（仅本次队列有效）
    queue_removed: HashSet<usize>,
    /// 侧栏列表拖动排序
    playlist_drag: Option<usize>,
    /// 歌单批量管理（多选列表后批量删除）
    playlist_batch: bool,
    playlist_selection: BTreeSet<usize>,
    /// 设置页当前分类（音乐库 / 外观 / 播放 / 音效 / 歌词 / 在线 / 关于）
    settings_tab: usize,
    /// 分页模式下的当前页（切换集合 / 搜索时归零）
    page_index: usize,
    /// 统计页当前维度（概览 / 歌曲 / 歌手 / 专辑 / 歌单）
    stats_tab: usize,
    /// 缓存治理：待二次确认的清理分类
    cache_confirm: Option<crate::cache::CacheKind>,
    /// 缓存治理：一键清空二次确认
    cache_clear_all_confirm: bool,
    /// 缓存治理：缓存目录输入缓冲（应用后写回 config.cache_dir）
    cache_dir_edit: String,
    /// 缓存治理：容量上限输入缓冲（MB）
    cache_limit_edit: String,
    /// 缓存治理：超限 LRU 清理二次确认
    cache_lru_confirm: bool,
    /// 缓存明细快照：进入缓存页时计算一次并落盘，停留期间只读内存（避免每帧扫盘卡顿）；离开页面时销毁。
    cache_detail: Option<crate::cache::CacheDetailSnapshot>,
    /// 已提交的全局搜索词（驱动结果与 Search 页；仅回车 / 点放大镜时更新）
    home_search: String,
    /// 搜索框输入草稿（实时文本，与已提交查询分离，避免边输入边跳页）
    home_search_draft: String,
    /// 首页搜索命中曲目索引（与 home_search 同步重算）
    home_results: Vec<usize>,
    /// 全局搜索结果页当前 Tab：0=歌曲 1=专辑 2=歌手 3=歌单
    search_tab: usize,
    /// 首页搜索输入是否需要请求聚焦（Ctrl+F / 点搜索框）
    home_focus_search: bool,
    /// 歌手/专辑详情页排序：false=最新（按添加顺序），true=最热（按收听次数，UI-122）
    detail_sort_hot: bool,
    /// 音量浮层：Some(触发屏幕坐标) 表示打开（UI-123）
    volume_popup: Option<egui::Pos2>,
    /// 音量浮层实际矩形（点外部关闭用）
    volume_popup_rect: Option<Rect>,
    /// 框选：批量模式下 Alt+拖拽的起点与当前屏幕位置（UI-123）
    marquee: Option<(egui::Pos2, egui::Pos2)>,
    /// 自定义背景图纹理缓存（路径变化时才重载，UI-124）
    background_tex: Option<(String, egui::TextureHandle)>,
    /// 设置页背景图路径输入缓冲（UI-124）
    bg_path_edit: String,
    /// 改键：Some(action) 表示正在等待用户按下新组合键（UI-125）
    rebinding: Option<crate::keymap::Action>,
    /// 曲目「更多」浮层菜单：Some((曲目索引, 触发屏幕坐标)) 表示打开（首页/搜索页共用）
    track_more_menu: Option<(usize, Pos2)>,
    track_more_menu_rect: Option<Rect>,
    /// 均衡器 / 音效参数
    eq: EqSettings,
    /// 音效面板当前 Tab：false=音效预设，true=均衡器
    eq_tab_eq: bool,
    /// 待确认的破坏性操作
    confirm: Option<Confirm>,
}

pub fn setup_fonts(ctx: &egui::Context) {
    crate::fonts::setup(ctx);
}

impl MusicApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let mut config = Config::load();
        // 派生缓存根随配置走：改目录后新缓存落新位置，历史 data 不迁移。
        crate::cache::set_root(&config.cache_root());
        if let Err(reason) = std::fs::create_dir_all(crate::cache::root()) {
            tracing::warn!(error = %reason, "创建派生缓存目录失败");
        }
        // 首次启动：在应用根目录创建 music/，并把默认曲库指过去
        let default_dir = paths::default_music_dir();
        paths::ensure_music_dir(&default_dir);
        // 旧版本误把上级目录的 music 当成默认曲库，迁回应用根目录
        let stale = paths::app_root()
            .parent()
            .map(|parent| parent.join("music"));
        if stale.as_deref() == Some(config.music_dir.as_path()) {
            tracing::info!(dir = %config.music_dir.display(), "迁移旧版默认音乐目录");
            config.music_dir = default_dir.clone();
        }
        if config.music_dir.as_os_str().is_empty() || !config.music_dir.exists() {
            if !config.music_dir.as_os_str().is_empty() {
                tracing::warn!(dir = %config.music_dir.display(), "配置的音乐目录不存在，回退到应用内 music 目录");
            }
            config.music_dir = default_dir;
        }
        paths::ensure_music_dir(&config.music_dir);
        crate::artifacts::set_library_root(&config.music_dir);
        config.save();

        let store = Store::load();
        let bg_path_edit = config.background_image.clone();
        let initial_cache_dir = config.cache_dir.clone();
        let initial_cache_limit = config.cache_limit_mb.to_string();
        // 冷启动首扫放到后台：先用空曲库把骨架 UI 立起来，扫描完成再落库并恢复续播。
        // 这样冷启动不再被逐首解析封面 / 标签的 IO 卡住，窗口第一帧就能显示。
        let scan_dir = config.music_dir.clone();
        let scan_linked = store.linked.clone();
        let scan_overrides = store.overrides.clone();
        let (startup_tx, startup_rx) = channel();
        std::thread::spawn(move || {
            let mut tracks = library::scan(&scan_dir, &scan_linked);
            library::apply_overrides(&mut tracks, &scan_overrides);
            tracing::info!(dir = %scan_dir.display(), count = tracks.len(), "冷启动曲库扫描完成");
            let _ = startup_tx.send(BgLibraryResult::Startup { tracks });
        });
        let volume = config.volume.clamp(0.0, 1.0);
        let mode = LoopMode::parse(&config.mode);
        let accent = AccentTheme::parse(&config.accent);
        let theme_mode = ThemeMode::parse(&config.theme);
        let view_mode = ViewMode::parse(&config.view_mode);
        let mut toast = None;
        let mut eq = EqSettings {
            enabled: config.eq_enabled,
            preset: Preset::parse(&config.eq_preset),
            gains: {
                let mut gains = [0.0f32; 10];
                for (slot, value) in gains.iter_mut().zip(config.eq_gains.iter()) {
                    *slot = *value;
                }
                gains
            },
            preamp: config.eq_preamp,
            bass_boost: config.bass_boost,
            reverb: config.reverb_mix,
            stereo_width: config.stereo_width,
            dsp_mode: DspMode::parse(&config.dsp_mode),
            fx: FxPreset::parse(&config.fx_preset),
            auto_gain: config.auto_gain,
            apo_filters: config.eq_apo.clone(),
            apo_active: config.eq_apo_active && !config.eq_apo.is_empty(),
            version: 2,
        };
        eq.version += 1;
        let audio = match AudioEngine::new() {
            Ok(mut engine) => {
                engine.set_volume(volume);
                engine.set_eq(&eq);
                engine.set_glow_driver(crate::media::analysis::GlowDriver::parse(
                    &config.glow_driver,
                ));
                Some(engine)
            }
            Err(reason) => {
                tracing::error!(error = %reason, "音频设备初始化失败");
                toast = Some(Toast::new(format!("音频设备初始化失败：{reason}")));
                None
            }
        };

        // 续播恢复依赖扫描出的曲目下标，首扫已后台化，改在 finish_startup 里完成。
        // 这里只保留与曲库无关的排序 / 范围配置。所有集合的排序从 config.sorts 恢复。
        let mut sorts: HashMap<String, Sort> = HashMap::new();
        for (key, encoded) in &config.sorts {
            if let Some(parsed) = Sort::decode(encoded) {
                sorts.insert(key.clone(), parsed);
            }
        }
        // 兼容旧配置：config.sorts 为空时回退到旧的单一 config.sort（音乐库）。
        if sorts.is_empty()
            && let Some(all_sort) = Sort::decode(&config.sort)
        {
            sorts.insert(Collection::All.key(), all_sort);
        }
        let sort = sorts.get(&Collection::All.key()).copied();
        let (smtc_button_tx, smtc_button_rx) = channel();
        let smtc = smtc::SmtcHandle::start(smtc_button_tx);
        if smtc.is_none() {
            tracing::info!("SMTC 不可用（非 Windows 或 WinRT 初始化失败），跳过系统媒体控制");
        }
        let mut app = Self {
            tracks: Vec::new(),
            startup_scanning: true,
            bg_library: Some(BgLibraryJob {
                label: "正在扫描曲库".to_string(),
                rx: startup_rx,
            }),
            visible: Vec::new(),
            grid: Vec::new(),
            search_docs: Vec::new(),
            search_docs_sig: 0,
            lyric_hit_map: HashMap::new(),
            search: String::new(),
            selected: None,
            selection: BTreeSet::new(),
            select_mode: false,
            current: None,
            audio,
            volume,
            volume_before_mute: if volume > 0.0 { volume } else { 0.7 },
            mode,
            config,
            store,
            listen_session: None,
            toast,
            was_empty: true,
            seek_secs: 0.0,
            seek_dragging: false,
            pending_seek: None,
            seek_settle: 0.0,
            config_dirty_at: None,
            load_failures: 0,
            last_manual_skip: None,
            resume_pos: None,
            view: View::Home,
            previous_view: View::Home,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            nav_suppress: None,
            view_mode,
            collection: Collection::All,
            covers: CoverCache::new(),
            accent,
            style_key: None,
            theme_mode,
            theme_blend: if theme::resolve_dark(theme_mode) {
                1.0
            } else {
                0.0
            },
            detail: None,
            pending_detail: None,
            detail_from: Collection::All,
            edit_meta: None,
            playlist_rename: None,
            view_fade: 1.0,
            view_fade_started: false,
            last_body_view: View::Home,
            fade_gain: 1.0,
            fade_target: 1.0,
            pause_pending: false,
            clock: 0.0,
            aurora: 0.0,
            aurora_progress: 1.0,
            aurora_from: [accent.accent(); 3],
            aurora_to: [accent.accent(); 3],
            aurora_dir: 1,
            aurora_dir_hint: 1,
            cover_switch_from: None,
            cover_switch_t: 1.0,
            cover_tilt: egui::Vec2::ZERO,
            zoom: 0.0,
            zoom_target: 0.0,
            zoom_from: Rect::NOTHING,
            player_rect: Rect::NOTHING,
            lyric_pos: 0.0,
            lyric_velocity: 0.0,
            lyric_ready: false,
            lyric_drag_active: false,
            lyric_drag_moved: false,
            lyric_drag_last_y: 0.0,
            lyric_drag_last_x: 0.0,
            lyric_drag_idle_at: None,
            lyric_previewing: false,
            lyric_rebounding: false,
            lyric_glyph_scale: Vec::new(),
            lyric_scale_line: usize::MAX,
            lyric_d3_mouse: egui::Vec2::ZERO,
            lyric_anim_time: 0.0,
            lyric_scroll_tween: None,
            lyric_scroll_target: 0.0,
            glow_smooth: 0.0,
            last_frame: Instant::now(),
            dt: 0.0,
            bar_scroll: 0.0,
            bar_colors: None,
            bar_colors_key: None,
            dir_edit: String::new(),
            import_open: false,
            import_path: String::new(),
            playlist_open: false,
            playlist_name: String::new(),
            focus_search: false,
            online: None,
            online_status: None,
            match_picker: None,
            cover_apply: None,
            smtc_button_rx,
            smtc,
            smtc_state_key: None,
            smtc_cover_scaled: None,
            lyric_settings_open: false,
            lyric_settings_tab: 1,
            lyric_settings_rect: None,
            lyric_settings_guard: false,
            lyric_ctx_menu: None,
            lyric_ctx_menu_rect: None,
            track_more_menu: None,
            track_more_menu_rect: None,
            lyric_offset_open: false,
            lyric_offset_rect: None,
            lyric_offset_guard: false,
            last_save: Instant::now(),
            wheel_until: Instant::now(),
            sort,
            sorts,
            play_queue: Vec::new(),
            play_cursor: 0,
            play_seed: 0x1234_5678,
            recommend_kind: RecommendKind::Daily,
            guess_flow: None,
            jump_weights: Vec::new(),
            jump_since_recalc: 0,
            play_next_override: None,
            queue_scope: None,
            queue_source: Vec::new(),
            queue_open: false,
            queue_select: false,
            queue_rect: None,
            queue_toggle_guard: false,
            eq_open: false,
            eq_rect: None,
            eq_toggle_guard: false,
            queue_selection: BTreeSet::new(),
            batch_playlist_picker: false,
            match_source_picker: false,
            match_source_rect: None,
            match_source_guard: false,
            queue_removed: HashSet::new(),
            playlist_drag: None,
            playlist_batch: false,
            playlist_selection: BTreeSet::new(),
            settings_tab: 0,
            page_index: 0,
            stats_tab: 0,
            cache_confirm: None,
            cache_clear_all_confirm: false,
            cache_dir_edit: initial_cache_dir,
            cache_limit_edit: initial_cache_limit,
            cache_lru_confirm: false,
            cache_detail: None,
            home_search: String::new(),
            home_search_draft: String::new(),
            home_results: Vec::new(),
            search_tab: 0,
            home_focus_search: false,
            detail_sort_hot: false,
            volume_popup: None,
            volume_popup_rect: None,
            marquee: None,
            background_tex: None,
            bg_path_edit,
            rebinding: None,
            eq_tab_eq: eq.dsp_mode == DspMode::Eq,
            eq,
            confirm: None,
        };
        app.dir_edit = app.config.music_dir.to_string_lossy().into_owned();
        app.rebuild_visible();
        app
    }

    // ------------------------------------------------------------ 基础状态

    /// 底层主页真正应该显示的视图。播放页展开/收起期间 `view` 仍是 Playing，
    /// 主页必须继续画进入播放页前的视图，否则收起时会先露出一块空卡片。
    fn body_view(&self) -> View {
        Self::body_view_for(self.view, self.previous_view)
    }

    fn body_view_for(view: View, previous: View) -> View {
        if view == View::Playing {
            previous
        } else {
            view
        }
    }

    /// 标题栏全局后退：回到上一个访问过的视图。播放页开合不算一次导航。
    fn nav_go_back(&mut self) {
        let Some(target) = self.nav_back.pop() else {
            return;
        };
        let current = self.body_view();
        self.nav_forward.push(current);
        self.nav_suppress = Some(target);
        self.apply_nav_target(target);
    }

    /// 标题栏全局前进：重新进入后退前的视图。
    fn nav_go_forward(&mut self) {
        let Some(target) = self.nav_forward.pop() else {
            return;
        };
        let current = self.body_view();
        self.nav_back.push(current);
        self.nav_suppress = Some(target);
        self.apply_nav_target(target);
    }

    /// 应用导航目标视图；详情页已经被关闭时退回音乐库，避免空页。
    fn apply_nav_target(&mut self, target: View) {
        let target = if target == View::Detail && self.detail.is_none() {
            View::Library
        } else if target == View::Search && self.home_search.trim().is_empty() {
            View::Home
        } else {
            target
        };
        // 离开设置页时销毁缓存明细快照（内存 + 临时落盘文件）。
        if self.view == View::Settings && target != View::Settings {
            self.drop_cache_detail();
        }
        self.view = target;
        self.zoom_target = 0.0;
        self.nav_suppress = Some(target);
    }

    fn p(&self) -> Palette {
        if self.theme_blend >= 0.999 {
            Palette::dark()
        } else if self.theme_blend <= 0.001 {
            Palette::light()
        } else {
            Palette::lerp(Palette::light(), Palette::dark(), self.theme_blend)
        }
    }

    fn accent(&self) -> Color32 {
        self.accent.accent()
    }

    /// 极光模式：normal / reduced / off。旧配置的 reduce_aurora 合并进来。
    fn aurora_mode(&self) -> &'static str {
        match self.config.aurora_mode.as_str() {
            "off" => "off",
            "reduced" => "reduced",
            // 兼容：旧版只开过「减弱流光」开关的用户切到 reduced。
            _ if self.config.reduce_aurora => "reduced",
            _ => "normal",
        }
    }

    /// 极光强度：完全关闭时返回 0（绘制层不画极光），减弱时降半。
    fn aurora_intensity(&self) -> f32 {
        match self.aurora_mode() {
            "off" => 0.0,
            "reduced" => self.aurora * 0.42,
            _ => self.aurora,
        }
    }

    /// 光圈是否整圈关闭（Off 时封面背后一点光晕都不画）。
    fn glow_disabled(&self) -> bool {
        use crate::media::analysis::GlowDriver;
        GlowDriver::parse(&self.config.glow_driver) == GlowDriver::Off
    }

    /// 当前呼吸光圈的驱动强度：Normal 返回 None（绘制层用时间正弦），
    /// RMS/FFT 返回分析脉冲，Off 返回 None 但绘制层会整体跳过。
    fn glow_pulse(&self) -> Option<f32> {
        use crate::media::analysis::GlowDriver;
        match GlowDriver::parse(&self.config.glow_driver) {
            GlowDriver::Rms | GlowDriver::Fft => Some(self.glow_smooth),
            _ => None,
        }
    }

    /// 更新光圈脉冲的慢速平滑：上升稍快、回落更慢，形成优雅的大幅呼吸而非频闪。
    fn update_glow_smooth(&mut self, dt: f32) {
        use crate::media::analysis::GlowDriver;
        let mode = GlowDriver::parse(&self.config.glow_driver);
        let target = match mode {
            GlowDriver::Rms | GlowDriver::Fft => self
                .audio
                .as_ref()
                .map(|engine| engine.analysis().pulse())
                .unwrap_or(0.0),
            _ => 0.0,
        };
        let rate = if target > self.glow_smooth { 2.6 } else { 1.5 };
        self.glow_smooth += (target - self.glow_smooth) * (1.0 - (-dt * rate).exp());
    }

    /// 切换呼吸光圈驱动并立即生效、落盘。
    fn set_glow_driver(&mut self, driver: crate::media::analysis::GlowDriver) {
        self.config.glow_driver = driver.key().to_string();
        if let Some(engine) = self.audio.as_mut() {
            engine.set_glow_driver(driver);
        }
        self.request_config_save();
    }

    fn dark(&self) -> bool {
        self.theme_blend > 0.5
    }

    /// 压在封面 / 极光上的前景色：浅色主题下画面偏亮，需要用深色文字与图标。
    fn on_media(&self) -> Color32 {
        if self.dark() {
            self.p().text
        } else {
            Color32::from_rgb(26, 28, 36)
        }
    }

    /// 压在封面 / 极光上的次要前景色。
    fn on_media_muted(&self) -> Color32 {
        if self.dark() {
            self.p().text_muted
        } else {
            Color32::from_rgb(84, 90, 106)
        }
    }

    fn playing(&self) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|engine| !engine.is_paused() && !engine.empty())
    }

    fn nav_width(&self) -> f32 {
        if self.config.nav_collapsed {
            NAV_W_COLLAPSED
        } else {
            NAV_W
        }
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast::new(text));
    }

    /// 清除指定曲目的歌词（内嵌 + 外置），用于修复早期误嵌入的错误歌词。
    fn clear_track_lyrics(&mut self, index: usize) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let path = track.path.clone();
        if let Err(reason) = crate::artifacts::clear_lyrics(&path) {
            self.notify(format!("清除歌词失败：{reason}"));
            return;
        }
        if let Some(track) = self.tracks.get_mut(index) {
            track.lyrics.clear();
        }
        self.lyric_ready = false;
        self.notify("歌词已清除，可重新匹配或重新导入正确歌词");
    }

    fn track_title(&self, index: usize) -> String {
        self.tracks
            .get(index)
            .map(|track| {
                if track.title.trim().is_empty() {
                    track
                        .path
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    track.title.clone()
                }
            })
            .unwrap_or_default()
    }

    fn track_artist(&self, index: usize) -> String {
        self.tracks
            .get(index)
            .map(|track| {
                if track.artist.trim().is_empty() {
                    "未知艺术家".to_string()
                } else {
                    track.artist.clone()
                }
            })
            .unwrap_or_default()
    }

    /// 确保三张推荐卡是「今天」的：同一自然日直接复用，跨天（含 23:59→00:00）自动重算一次。
    /// 只负责 daily / guess_like / new_songs；大家都在听由独立刷新链路管理。
    fn ensure_recommendations(&mut self) {
        self.recompute_recommendations();
    }

    /// 装配曲目标签 + 近 30 天统计，构造一次推荐上下文。
    fn recommendation_context(&self) -> (Vec<crate::heat::TrackFact>, recommend::RankContext) {
        let now = Store::now_secs();
        let stats = self.store.stats_within_window(now);
        let labels: Vec<recommend::TrackLabel> = self
            .tracks
            .iter()
            .map(|track| recommend::TrackLabel {
                key: track.path.to_string_lossy().into_owned(),
                artist: if track.artist.trim().is_empty() {
                    "未知艺术家".to_string()
                } else {
                    track.artist.clone()
                },
                album: if track.album.trim().is_empty() {
                    "未知专辑".to_string()
                } else {
                    track.album.clone()
                },
            })
            .collect();
        let facts = recommend::assemble_facts(&labels, &stats);
        // 口味画像与全局排序一语义一文件；当日 + 曲库指纹命中即复用。
        let today = crate::store::today_key();
        let keys: Vec<String> = labels.iter().map(|label| label.key.clone()).collect();
        let fingerprint = crate::cache::library_fingerprint(&keys);
        let root = crate::cache::root();
        let taste_path = crate::cache_layout::ranking_path(&root, "taste");
        let ranked_path = crate::cache_layout::ranking_path(&root, "ranked");
        let cached = crate::cache::read_dated::<crate::heat::TasteProfile>(
            &taste_path,
            &today,
            &fingerprint,
        )
        .zip(crate::cache::read_dated::<crate::heat::Ranked>(
            &ranked_path,
            &today,
            &fingerprint,
        ));
        let (profile, ranked) = if let Some((profile, ranked)) = cached {
            (profile, ranked)
        } else {
            let profile = crate::heat::build_taste(&facts);
            let ranked = crate::heat::rank(&facts, &profile, now);
            crate::cache::write_dated(&taste_path, &today, &fingerprint, &profile);
            crate::cache::write_dated(&ranked_path, &today, &fingerprint, &ranked);
            (profile, ranked)
        };
        // 每首歌的派生因子按曲目落盘，过期只重算单曲。
        let max_count = facts.iter().map(|fact| fact.stats.count).max().unwrap_or(0);
        let max_listened = facts
            .iter()
            .map(|fact| fact.stats.listened)
            .fold(0.0_f32, f32::max);
        for fact in &facts {
            let affinity = crate::heat::affinity_of(&profile, fact);
            let recency = crate::heat::recency_of(fact.stats.last_play, now);
            let heat_score =
                crate::heat::heat_score(&fact.stats, max_count, max_listened, affinity, recency);
            let path = std::path::Path::new(&fact.key);
            let id = crate::cache_layout::identity(
                &fact.artist,
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&fact.key),
                0,
                &crate::artifacts::key(path),
            );
            let factor = crate::cache::FactorSnapshot {
                computed_day: today.clone(),
                library_fingerprint: fingerprint.clone(),
                count: fact.stats.count,
                listened: fact.stats.listened,
                affinity,
                recency,
                heat_score,
            };
            crate::cache::write_dated(
                &crate::cache_layout::factors_path(&root, &id),
                &today,
                &fingerprint,
                &factor,
            );
        }
        (facts, recommend::RankContext { ranked })
    }

    /// 把当前推荐缓存同步到派生快照：一卡一文件，互不牵连。
    fn save_recommend_snapshot(&self) {
        use crate::cache_layout as layout;
        let root = crate::cache::root();
        let cache = &self.store.recommend_cache;
        let day = &cache.day;
        crate::cache::write_card(
            &layout::recom_path(&root, layout::RECOM_CARDS[0]),
            day,
            &cache.daily,
        );
        crate::cache::write_card(
            &layout::recom_path(&root, layout::RECOM_CARDS[1]),
            day,
            &cache.guess_like,
        );
        crate::cache::write_card(
            &layout::recom_path(&root, layout::RECOM_CARDS[3]),
            day,
            &cache.new_songs,
        );
        let also = crate::cache::AlsoListenCard {
            tracks: cache.also_listen.clone(),
            day: cache.most_played_day.clone(),
            seed: cache.most_played_seed,
        };
        crate::cache::write_card(
            &layout::recom_path(&root, layout::RECOM_CARDS[2]),
            day,
            &also,
        );
    }

    /// 重算三张推荐卡（跨天自动触发）。保留「大家都在听」的当前结果不被本次重算覆盖。
    fn recompute_recommendations(&mut self) {
        let today = crate::store::today_key();
        if self.store.recommend_cache.day == today || self.tracks.is_empty() {
            return;
        }
        // 先查功能快照：四张卡各自独立命中，同一天直接复用，避免全库排序。
        let root = crate::cache::root();
        let daily = crate::cache_store::get_recommend_card::<Vec<String>>("daily", &today);
        let guess = crate::cache_store::get_recommend_card::<Vec<String>>("guess-like", &today);
        let new = crate::cache_store::get_recommend_card::<Vec<String>>("new-songs", &today);
        let also = crate::cache_store::get_recommend_card::<crate::cache::AlsoListenCard>(
            "also-listen",
            &today,
        );
        if let (Some(daily), Some(guess), Some(new), Some(also)) = (daily, guess, new, also) {
            self.store.recommend_cache = crate::store::RecommendCache {
                day: today.clone(),
                daily,
                guess_like: guess,
                also_listen: also.tracks.clone(),
                new_songs: new,
                most_played: also.tracks,
                most_played_day: also.day,
                most_played_seed: also.seed,
            };
            self.store.save();
            tracing::info!(
                daily = self.store.recommend_cache.daily.len(),
                "命中推荐功能快照"
            );
            return;
        }
        // 旧五合一快照只读兼容：老布局尚存时仍可恢复，不重新落盘。
        if let Some(snapshot) = crate::cache::read_snapshot::<crate::cache::RecommendSnapshot>(
            &crate::cache::recommend_path(&root),
        ) && snapshot.day == today
            && snapshot.recipe_version == crate::cache::RECOMMEND_RECIPE_VERSION
        {
            self.store.recommend_cache = snapshot.cache;
            self.store.save();
            self.save_recommend_snapshot();
            tracing::info!("由旧推荐快照迁移到一卡一文件");
            return;
        }
        let now = Store::now_secs();
        let (facts, ctx) = self.recommendation_context();
        // 首次启动 / 旧缓存无常听榜时按统计生成一次；之后保留用户点过刷新的结果。
        let (kept_most_played, kept_day, kept_seed) =
            if self.store.recommend_cache.most_played.is_empty() {
                (
                    recommend::most_played(&ctx),
                    today.clone(),
                    self.store.recommend_cache.most_played_seed,
                )
            } else {
                (
                    self.store.recommend_cache.most_played.clone(),
                    self.store.recommend_cache.most_played_day.clone(),
                    self.store.recommend_cache.most_played_seed,
                )
            };
        self.store.recommend_cache = crate::store::RecommendCache {
            day: today.clone(),
            daily: recommend::daily(&ctx),
            guess_like: recommend::guess_like(&ctx, recommend::DAILY_COUNT),
            also_listen: recommend::also_listen(&ctx, recommend::DAILY_COUNT),
            new_songs: recommend::new_songs(&facts, &ctx, recommend::DAILY_COUNT, now),
            most_played: kept_most_played,
            most_played_day: kept_day,
            most_played_seed: kept_seed,
        };
        self.store.save();
        self.save_recommend_snapshot();
        tracing::info!(
            daily = self.store.recommend_cache.daily.len(),
            tracks = facts.len(),
            top = ctx.ranked.first().map(|(_, s)| *s).unwrap_or(0.0),
            "刷新每日推荐缓存"
        );
    }

    /// 只刷新「大家都在听」：按当前统计做加权随机，保证达标曲目里出满 9 首（不足则有多少给多少）。
    /// 不碰三张推荐卡，也不改它们的自然日缓存。
    fn refresh_most_played(&mut self) {
        let (_, ctx) = self.recommendation_context();
        let seed = Store::now_secs() as u64
            ^ (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(0));
        let list = recommend::refresh_most_played(&ctx, seed);
        self.store.recommend_cache.most_played = list;
        self.store.recommend_cache.most_played_day = crate::store::today_key();
        self.store.recommend_cache.most_played_seed = seed;
        self.store.save();
        self.save_recommend_snapshot();
        tracing::info!(
            count = self.store.recommend_cache.most_played.len(),
            "刷新大家都在听"
        );
    }

    /// 当前集合名称（内容区标题）
    fn collection_title(&self) -> String {
        if let Some(detail) = &self.detail {
            return format!("{} · {}", detail.kind.label(), detail.name);
        }
        match self.collection {
            Collection::All => "音乐库".to_string(),
            Collection::Recent => "最近播放".to_string(),
            Collection::Liked => "我的喜欢".to_string(),
            Collection::Playlist(index) => self
                .store
                .playlists
                .get(index)
                .map(|list| list.name.clone())
                .unwrap_or_else(|| "歌单".to_string()),
        }
    }

    fn collection_icon(&self) -> Icon {
        if let Some(detail) = &self.detail {
            return detail.kind.icon();
        }
        match self.collection {
            Collection::All => Icon::Library,
            Collection::Recent => Icon::Clock,
            Collection::Liked => Icon::Heart,
            Collection::Playlist(_) => Icon::List,
        }
    }

    /// 从绘制回调里安全请求跳转：只记录意图，等本帧绘制结束后再真正切换集合。
    ///
    /// 直接在 `draw_track_row` / `draw_album_card` 中调用 `open_detail` 会立刻重建
    /// `visible` / `grid`，而外层的 `show_rows` / 网格循环还在用旧下标遍历，
    /// 下一行就会越界 panic（表现为点艺术家 / 专辑闪退）。
    fn queue_detail(&mut self, kind: DetailKind, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == "未知专辑" || name == "未知艺术家" {
            self.notify("这首曲目没有可用的歌手或专辑信息");
            return;
        }
        self.pending_detail = Some(TrackDetail {
            kind,
            name: name.to_string(),
        });
    }

    /// 帧首统一消费跳转请求，此时没有任何视图正在按下标遍历。
    fn flush_pending_detail(&mut self) {
        if let Some(detail) = self.pending_detail.take() {
            self.open_detail(detail.kind, &detail.name);
        }
    }

    /// 打开歌手 / 专辑分类页：在整库范围展示该歌手或该专辑的曲目。
    fn open_detail(&mut self, kind: DetailKind, name: &str) {
        let name = name.trim();
        if name.is_empty() || name == "未知专辑" || name == "未知艺术家" {
            self.notify("这首曲目没有可用的歌手或专辑信息");
            return;
        }
        if self.detail.is_none() {
            self.detail_from = self.collection;
        }
        self.detail = Some(TrackDetail {
            kind,
            name: name.to_string(),
        });
        self.collection = Collection::All;
        self.sort = self.sorts.get(&self.collection.key()).copied();
        self.search.clear();
        self.view = View::Detail;
        // 从播放页点歌手 / 专辑进入分类页时，播放页要沿原动画收起，
        // 否则全屏播放页还盖在上面，用户看不到刚打开的分类页。
        self.zoom_target = 0.0;
        self.select_mode = false;
        self.selection.clear();
        self.selected = None;
        self.rebuild_visible();
        tracing::info!(kind = kind.label(), name, "打开分类页");
    }

    /// 详情页切换「最新 / 最热」后重排可见列表（排序规则在 rebuild_visible 内）。
    fn apply_detail_sort(&mut self) {
        self.page_index = 0;
        self.rebuild_visible();
    }

    /// 从分类页返回打开前的集合。
    fn close_detail(&mut self) {
        if self.detail.take().is_none() {
            return;
        }
        self.collection = self.detail_from;
        self.sort = self.sorts.get(&self.collection.key()).copied();
        self.search.clear();
        self.view = View::Library;
        self.select_mode = false;
        self.selection.clear();
        self.selected = None;
        self.rebuild_visible();
    }

    /// 打开推荐列表二级页：把推荐曲目直接作为 visible 展示，复用乐库曲目表。
    fn open_recommend(&mut self, kind: RecommendKind) {
        self.ensure_recommendations();
        let keys = match kind {
            RecommendKind::GuessLike => &self.store.recommend_cache.guess_like,
            RecommendKind::Daily => &self.store.recommend_cache.daily,
            RecommendKind::NewSongs => &self.store.recommend_cache.new_songs,
        };
        let indices = self.keys_to_indices(keys);
        if indices.is_empty() {
            self.notify("这个推荐列表还没有曲目，先多听几首吧");
            return;
        }
        self.recommend_kind = kind;
        self.visible = indices;
        self.detail = None;
        self.sort = None;
        self.search.clear();
        self.view = View::Recommend;
        self.zoom_target = 0.0;
        self.select_mode = false;
        self.selection.clear();
        self.selected = None;
    }

    /// 推荐页「播放全部」：直接把当前推荐列表加入队列并播放。
    fn play_recommend_all(&mut self) {
        if self.visible.is_empty() {
            return;
        }
        let source = self.visible.clone();
        let first = source[0];
        self.play_queue = source.clone();
        self.queue_source = source;
        self.queue_scope = None;
        self.queue_removed.clear();
        self.play_cursor = 0;
        self.play_next_override = None;
        self.guess_flow = None;
        self.recalc_jump_weights();
        self.start_track(first);
    }

    /// 打开曲目信息编辑（应用内 meta.toml 覆盖，下次扫描仍保留）。
    fn open_meta_edit(&mut self, index: usize) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        self.edit_meta = Some(MetaEdit {
            index,
            title: self.track_title(index),
            artist: self.track_artist(index),
            album: track.album.clone(),
        });
    }

    fn save_meta_edit(&mut self) {
        let Some(edit) = self.edit_meta.take() else {
            return;
        };
        let Some(track) = self.tracks.get(edit.index) else {
            return;
        };
        let title = edit.title.trim().to_string();
        if title.is_empty() {
            self.notify("歌曲标题不能为空");
            self.edit_meta = Some(edit);
            return;
        }
        let path = track.path.clone();
        let meta = crate::artifacts::Meta {
            title: title.clone(),
            artist: edit.artist.trim().to_string(),
            album: edit.album.trim().to_string(),
            source: "manual".to_string(),
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0),
        };
        let duration_ms = self
            .tracks
            .get(edit.index)
            .map(|track| track.duration.as_secs().saturating_mul(1000) as u32)
            .unwrap_or(0);
        crate::cache_store::put_info(
            &path,
            &meta.artist,
            &meta.title,
            &meta.album,
            duration_ms,
            &meta,
        );
        if let Some(track) = self.tracks.get_mut(edit.index) {
            track.title = meta.title;
            track.artist = meta.artist;
            track.album = meta.album;
        }
        self.rebuild_visible();
        self.notify("歌曲信息已更新");
    }

    // ------------------------------------------------------------ 曲库集合

    /// 重建当前集合的可见曲目（集合过滤 + 搜索 + 排序）
    /// 集合的天然顺序（不含搜索与排序），也用于恢复队列的原始来源顺序。
    fn scope_indices(&self, collection: Collection) -> Vec<usize> {
        match collection {
            Collection::All => (0..self.tracks.len()).collect(),
            Collection::Recent => paths_to_indices(&self.tracks, &self.store.recent),
            Collection::Liked => paths_to_indices(&self.tracks, &self.store.likes),
            Collection::Playlist(index) => self
                .store
                .playlists
                .get(index)
                .map(|list| paths_to_indices(&self.tracks, &list.tracks))
                .unwrap_or_default(),
        }
    }

    /// 惰性重建检索索引：曲目数或任一曲目的 标题/歌手/专辑 变化时重算。
    /// `rebuild_visible` 只在搜索变化 / 集合切换 / 排序 / 曲目变更时调用，签名计算非每帧热路径。
    fn ensure_search_index(&mut self) {
        let sig = search_signature(&self.tracks);
        if sig == self.search_docs_sig {
            return;
        }
        self.search_docs = self
            .tracks
            .iter()
            .map(|track| search::SearchDocument::new(&track.title, &track.artist, &track.album))
            .collect();
        self.search_docs_sig = sig;
    }

    fn rebuild_visible(&mut self) {
        let terms = search_terms(&self.search);
        self.ensure_search_index();
        let detail = self.detail.clone();
        let order: Vec<usize> = self.scope_indices(self.collection);
        let mut visible: Vec<usize> = order
            .into_iter()
            .filter(|&index| {
                let track = &self.tracks[index];
                if let Some(detail) = &detail {
                    let matched = match detail.kind {
                        DetailKind::Artist => self.track_artist(index) == detail.name,
                        DetailKind::Album => {
                            let album = if track.album.is_empty() {
                                "未知专辑"
                            } else {
                                track.album.as_str()
                            };
                            album == detail.name
                        }
                    };
                    if !matched {
                        return false;
                    }
                }
                if self.search.trim().is_empty() {
                    return true;
                }
                // 主检索只匹配歌名 / 歌手 / 专辑。歌词不做结果筛选：歌词全文检索
                // 很容易把「歌词里恰好出现同音片段」的无关曲目带进结果，且没有相关性排序。
                self.search_docs
                    .get(index)
                    .map(|doc| doc.matches(&terms))
                    .unwrap_or(false)
            })
            .collect();
        // 最近播放固定按 store.recent 的真实播放时间倒序；其它集合沿用表头排序规则。
        apply_list_order(&self.tracks, &mut visible, self.collection, self.sort);
        // 歌手/专辑详情页「最热」：按累计播放次数降序覆盖排序（UI-122）。
        if detail.is_some() && self.detail_sort_hot {
            let plays = &self.store.plays;
            visible.sort_by(|&a, &b| {
                let key_a = self.tracks[a].path.to_string_lossy();
                let key_b = self.tracks[b].path.to_string_lossy();
                plays
                    .get(key_b.as_ref())
                    .cmp(&plays.get(key_a.as_ref()))
                    .then_with(|| a.cmp(&b))
            });
        }
        // 计算歌词命中位置（仅可见项、仅搜索态），供结果条目显示命中句。
        self.lyric_hit_map.clear();
        if !self.search.trim().is_empty() {
            for &index in &visible {
                if let Some(hit) = search::lyric_match(&self.tracks[index].lyrics, &terms) {
                    self.lyric_hit_map.insert(index, hit);
                }
            }
        }
        self.visible = visible;
        self.selection.retain(|index| self.visible.contains(index));
        self.rebuild_grid();
        // 注意：切换集合 / 搜索 / 排序都不动播放队列，用户只是换一个地方浏览而已。
        // 队列只在用户真的点播、切换播放模式或重扫曲库时才重建。
    }

    /// 把推荐缓存里的曲目 key（路径）映射为曲库索引，过滤掉已不存在的曲目。
    fn keys_to_indices(&self, keys: &[String]) -> Vec<usize> {
        keys.iter()
            .filter_map(|key| {
                self.tracks
                    .iter()
                    .position(|track| track.path.to_string_lossy() == key.as_str())
            })
            .collect()
    }

    /// 首页全局大搜索：只按歌名 / 歌手 / 专辑匹配，结果按标题排序。
    /// 歌词不参与结果筛选（避免同音歌词片段带出无关曲目），只在结果行做摘要展示。
    fn rebuild_home_results(&mut self) {
        let terms = search_terms(&self.home_search);
        self.ensure_search_index();
        let mut results: Vec<usize> = (0..self.tracks.len())
            .filter(|&index| {
                self.search_docs
                    .get(index)
                    .map(|doc| doc.matches(&terms))
                    .unwrap_or(false)
            })
            .collect();
        results.sort_by_key(|&index| self.track_title(index).to_lowercase());
        results.truncate(60);
        self.home_results = results;
    }

    /// 提交全局搜索：把输入草稿提升为已提交查询，重算结果并进入 Search 页。
    /// 只有回车 / 点放大镜 / 快捷键触发；单纯输入不切页。
    fn commit_search(&mut self) {
        let query = self.home_search_draft.trim().to_string();
        if query.is_empty() {
            self.clear_search();
            return;
        }
        self.home_search = query;
        self.search_tab = 0;
        self.rebuild_home_results();
        self.view = View::Search;
        self.zoom_target = 0.0;
    }

    /// 清空搜索：草稿、已提交词、结果一并清掉，并退回首页。
    fn clear_search(&mut self) {
        self.home_search.clear();
        self.home_search_draft.clear();
        self.home_results.clear();
        self.search_tab = 0;
        if self.view == View::Search {
            self.view = View::Home;
        }
    }

    /// 按专辑聚合当前可见曲目（网格视图）
    fn rebuild_grid(&mut self) {
        self.grid.clear();
        for &index in &self.visible {
            let track = &self.tracks[index];
            let album = if track.album.is_empty() {
                "未知专辑".to_string()
            } else {
                track.album.clone()
            };
            match self
                .grid
                .iter_mut()
                .find(|group| group.album == album && group.artist == track.artist)
            {
                Some(group) => group.tracks.push(index),
                None => self.grid.push(AlbumGroup {
                    album,
                    artist: track.artist.clone(),
                    cover: index,
                    tracks: vec![index],
                }),
            }
        }
    }

    /// 当前曲目是否属于正在浏览的集合。播放态只在发起播放的那个列表里显示，
    /// 同一首歌出现在别的列表时不再高亮，也不会被误判成「正在播放」。
    /// 启动恢复的曲目还没建立队列，按整曲库归属处理。
    fn is_current_in_scope(&self, index: usize) -> bool {
        if self.current != Some(index) {
            return false;
        }
        match self.queue_scope {
            Some(scope) => scope == self.collection,
            None => self.collection == Collection::All,
        }
    }

    fn set_collection(&mut self, collection: Collection) {
        if self.collection == collection && self.view == View::Library && self.detail.is_none() {
            return;
        }
        self.detail = None;
        self.collection = collection;
        // 切到该集合时恢复用户上次在这个集合点过的表头排序；
        // 没点过就是 None → 保持天然顺序（喜欢/歌单按添加时间倒序）。
        self.sort = self.sorts.get(&collection.key()).copied();
        self.search.clear();
        self.view = View::Library;
        self.select_mode = false;
        self.selection.clear();
        self.selected = None;
        self.page_index = 0;
        self.rebuild_visible();
    }

    /// 启动后台重扫：扫描 / lofty 解析 / 封面解码都在工作线程做，UI 不冻结。
    /// 已有后台任务在跑时忽略本次请求，避免相互覆盖。
    fn rescan(&mut self) {
        if self.bg_library.is_some() {
            tracing::debug!("已有曲库后台任务，忽略本次重扫");
            return;
        }
        let current_path = self
            .current
            .and_then(|index| self.tracks.get(index))
            .map(|track| track.path.clone());
        let dir = self.config.music_dir.clone();
        let linked = self.store.linked.clone();
        let overrides = self.store.overrides.clone();
        let (tx, rx) = channel();
        self.bg_library = Some(BgLibraryJob {
            label: "正在刷新曲库".to_string(),
            rx,
        });
        std::thread::spawn(move || {
            crate::artifacts::set_library_root(&dir);
            let mut tracks = library::scan(&dir, &linked);
            library::apply_overrides(&mut tracks, &overrides);
            tracing::info!(count = tracks.len(), "后台重扫曲库完成");
            let _ = tx.send(BgLibraryResult::Rescan {
                tracks,
                current_path,
            });
        });
    }

    /// 冷启动首扫完成：落库并恢复上次的曲目 / 进度 / 队列。
    ///
    /// 这段逻辑原本在 `new()` 同步执行，首扫后台化后挪到这里，在 UI 线程一次性完成。
    fn finish_startup(&mut self, tracks: Vec<Track>) {
        self.tracks = tracks;
        self.startup_scanning = false;
        // 顺手清掉链接曲目里已经不存在的死链，避免每次扫描都白查一遍。
        if self.store.prune_dead_links() > 0 {
            self.store.save();
        }

        // 恢复上次播放（只恢复曲目与进度，不自动播放）。
        let mut restore_index = None;
        let mut resume_pos = None;
        if self.config.resume
            && !self.config.last_track.is_empty()
            && let Some(index) = self
                .tracks
                .iter()
                .position(|track| track.path.to_string_lossy() == self.config.last_track)
        {
            restore_index = Some(index);
            if self.config.last_position > 0.5 {
                resume_pos = Some(Duration::from_secs_f32(self.config.last_position));
            }
        }
        self.current = restore_index;
        self.resume_pos = resume_pos;
        self.seek_secs = resume_pos.map(|d| d.as_secs_f32()).unwrap_or(0.0);

        // 按路径恢复上次的播放队列。
        let restored_scope = Collection::parse(&self.config.last_scope);
        let restored_queue: Vec<usize> = self
            .config
            .last_queue
            .iter()
            .filter_map(|path| {
                self.tracks
                    .iter()
                    .position(|track| track.path.to_string_lossy() == path.as_str())
            })
            .collect();
        let has_restored_queue = !restored_queue.is_empty();
        let restored_cursor = restore_index
            .and_then(|index| restored_queue.iter().position(|&item| item == index))
            .unwrap_or(0);
        let restored_source: Vec<usize> = match restored_scope {
            Collection::All => (0..self.tracks.len()).collect(),
            Collection::Recent => paths_to_indices(&self.tracks, &self.store.recent),
            Collection::Liked => paths_to_indices(&self.tracks, &self.store.likes),
            Collection::Playlist(index) => self
                .store
                .playlists
                .get(index)
                .map(|list| paths_to_indices(&self.tracks, &list.tracks))
                .unwrap_or_default(),
        };
        self.play_queue = restored_queue;
        self.play_cursor = restored_cursor;
        self.queue_source = restored_source;
        self.queue_scope = if restore_index.is_some() || has_restored_queue {
            Some(restored_scope)
        } else {
            None
        };

        self.rebuild_visible();
        self.ensure_recommendations();
        let count = self.tracks.len();
        tracing::info!(count, "冷启动曲库已就绪");
    }

    /// 在 UI 线程应用新曲库：按路径重映射队列 / 当前曲目，重建视图。
    fn apply_scanned_tracks(&mut self, tracks: Vec<Track>, current_path: Option<PathBuf>) {
        // 匹配窗口正开着的曲目：先记住路径，重扫后按路径重新定位，避免下标错位。
        let picker_path = self
            .match_picker
            .as_ref()
            .and_then(|picker| self.tracks.get(picker.index))
            .map(|track| track.path.clone());
        let old_paths: Vec<PathBuf> = std::mem::replace(&mut self.tracks, tracks)
            .into_iter()
            .map(|track| track.path)
            .collect();
        let new_paths: Vec<PathBuf> = self.tracks.iter().map(|track| track.path.clone()).collect();
        let (current, queue, source, removed, cursor) = remap_indices_by_path(
            &old_paths,
            &new_paths,
            current_path.as_ref(),
            &self.play_queue,
            &self.queue_source,
            &self.queue_removed,
        );
        self.current = current;
        self.play_queue = queue;
        self.queue_source = source;
        self.queue_removed = removed;
        self.play_cursor = cursor;
        if self.play_queue.is_empty()
            && let Some(current) = self.current
        {
            self.play_queue = vec![current];
            self.queue_source = vec![current];
            self.play_cursor = 0;
        }
        if self.play_queue.is_empty() {
            self.queue_scope = None;
        }
        // 不把当前曲目设成「选中」：它可能在多个列表里都出现，
        // 播放高亮由 is_current_in_scope 负责，选中态只跟随用户点击。
        self.selected = None;
        if self.current.is_none() {
            self.seek_secs = 0.0;
            self.was_empty = true;
            self.lyric_ready = false;
            if let Some(engine) = self.audio.as_mut() {
                engine.stop();
            }
        }
        // 顺手清理已不存在的链接死链。
        if self.store.prune_dead_links() > 0 {
            self.store.save();
        }
        // 匹配窗口的目标曲目：映射到新下标；曲目已被移出曲库则关窗，避免误应用到别的歌。
        if let Some(path) = picker_path
            && let Some(picker) = self.match_picker.as_mut()
        {
            match new_paths.iter().position(|candidate| candidate == &path) {
                Some(index) => picker.index = index,
                None => {
                    self.match_picker = None;
                    self.cover_apply = None;
                }
            }
        }
        self.rebuild_visible();
        // 曲库内容变了：即使还在同一自然日也强制重算推荐，避免指向已移除的曲目。
        self.store.recommend_cache.day.clear();
        self.ensure_recommendations();
    }

    /// 每帧轮询后台曲库任务，完成后在 UI 线程统一应用，期间显示进度。
    fn poll_bg_library(&mut self) {
        let done = self
            .bg_library
            .as_ref()
            .and_then(|job| job.rx.try_recv().ok());
        match done {
            Some(BgLibraryResult::Startup { tracks }) => {
                self.finish_startup(tracks);
                self.bg_library = None;
            }
            Some(BgLibraryResult::Rescan {
                tracks,
                current_path,
            }) => {
                self.apply_scanned_tracks(tracks, current_path);
                let count = self.tracks.len();
                self.bg_library = None;
                self.notify(format!("已刷新曲库，共 {count} 首"));
            }
            Some(BgLibraryResult::Import {
                report,
                mode,
                tracks,
                current_path,
            }) => {
                self.finish_import(report, mode, tracks, current_path);
                self.bg_library = None;
            }
            None => {}
        }
    }

    // ------------------------------------------------------------ 播放队列
    //
    // 参照 QQ 音乐：只有一条播放队列。从哪个列表点播，就以那个列表为本轮范围；
    // 一轮内每首只出现一次，上一首/下一首都沿这条队列走；切换模式只重排这条队列。

    /// 曲库内容真的变了，才清空队列。
    fn invalidate_queue(&mut self) {
        self.play_queue.clear();
        self.play_cursor = 0;
        self.queue_scope = None;
        self.queue_source.clear();
        self.queue_removed.clear();
    }

    fn next_seed(&mut self) -> u64 {
        self.play_seed = self
            .play_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as u64)
            .unwrap_or(0);
        self.play_seed ^ nanos.rotate_left(17)
    }

    /// 集合型重建队列的来源列表。乐库例外：绝不整库物化，只保留当前曲或首曲
    /// 作为最小队列，避免数千首曲目进入队列带来无谓开销。
    fn current_scope(&self) -> Vec<usize> {
        if self.collection.activates_single_track() {
            return self
                .current
                .or_else(|| (0..self.tracks.len()).next())
                .into_iter()
                .collect();
        }
        if self.visible.is_empty() {
            self.scope_indices(self.collection)
        } else {
            self.visible.clone()
        }
    }

    /// 猜你喜欢接力：按算法候选建立 5 首初始队列并开始播放。
    /// 候选池按推荐序保存，剩余不足 5 首时自动再补 5 首（滚动接力）。
    fn start_guess_flow(&mut self) {
        self.ensure_recommendations();
        let keys = self.store.recommend_cache.guess_like.clone();
        let candidates: Vec<usize> = self.keys_to_indices(&keys);
        if candidates.is_empty() {
            self.notify("还没有足够的听歌数据，先多听几首吧");
            return;
        }
        let first_batch: Vec<usize> = candidates.iter().copied().take(5).collect();
        let batch_len = first_batch.len().min(5);
        let used: HashSet<usize> = first_batch.iter().copied().collect();
        let first = first_batch[0];
        self.play_queue = first_batch;
        self.queue_source = candidates.clone();
        self.queue_scope = None;
        self.queue_removed.clear();
        self.play_cursor = 0;
        self.play_next_override = None;
        self.guess_flow = Some(GuessFlow {
            candidates,
            cursor: batch_len,
            used,
        });
        self.recalc_jump_weights();
        self.start_track(first);
        self.notify("猜你喜欢已开始 · 播完会自动续上");
    }

    /// 猜你喜欢滚动补位：开局先播 5 首，播到只剩最后 1 首时再取 5 首追加。
    /// 已入队的曲目不会重复；候选耗尽则结束接力。
    fn refill_guess_flow(&mut self) {
        let Some(flow) = self.guess_flow.as_mut() else {
            return;
        };
        let position = self
            .current
            .and_then(|index| self.play_queue.iter().position(|&item| item == index))
            .unwrap_or(self.play_cursor);
        let remaining = self.play_queue.len().saturating_sub(position + 1);
        if !crate::app::helpers::guess_refill_needed(remaining) {
            return;
        }
        let mut added = 0usize;
        while added < 5 && flow.cursor < flow.candidates.len() {
            let candidate = flow.candidates[flow.cursor];
            flow.cursor += 1;
            if flow.used.insert(candidate) {
                self.play_queue.push(candidate);
                added += 1;
            }
        }
        if added > 0 {
            tracing::info!(added, "猜你喜欢滚动补位");
        }
        if flow.cursor >= flow.candidates.len() {
            // 候选耗尽：保留已追加的队列，但停止接力
            self.guess_flow = None;
        }
    }

    /// 集合型数据源点播：把当前可见列表整份刷新进队列，保持其自然顺序（不洗牌）。
    ///
    /// 点播第 N 首，队列里它仍在第 N 位，并从它开始按自然顺序往后播。
    /// 乐库不走这里（`activates_single_track`），只注入单曲，避免整库物化。
    /// 随机模式也沿用这条自然队列，切曲时用 `pick_jump` 加权跳转。
    fn build_queue(&mut self, anchor: Option<usize>) {
        self.guess_flow = None;
        let source = self.current_scope();
        let queue = source.clone();
        self.queue_source = source;
        self.play_queue = queue;
        self.play_cursor = anchor
            .and_then(|anchor| self.play_queue.iter().position(|&index| index == anchor))
            .unwrap_or(0);
        self.queue_scope = Some(self.collection);
        self.queue_removed.clear();
        self.play_next_override = None;
        self.recalc_jump_weights();
        tracing::info!(
            count = self.play_queue.len(),
            cursor = self.play_cursor,
            "刷新播放队列"
        );
    }

    /// 重新计算随机跳转权重表并清零计数。
    /// 先查派生缓存快照（队列 key 序列一致才可用），命中则免于全队列扫描。
    fn recalc_jump_weights(&mut self) {
        let keys: Vec<String> = self
            .play_queue
            .iter()
            .filter_map(|&index| self.tracks.get(index))
            .map(|track| track.path.to_string_lossy().into_owned())
            .collect();
        let snapshot_path = crate::cache::shuffle_path(&crate::cache::root());
        let cached = crate::cache::read_snapshot::<crate::cache::ShuffleSnapshot>(&snapshot_path);
        if let Some(snapshot) = cached
            && snapshot.matches(&keys)
        {
            self.jump_weights = snapshot.weights;
        } else {
            self.jump_weights =
                shuffle::jump_weights(&self.play_queue, &self.tracks, &self.store.plays);
            crate::cache::write_snapshot(
                &snapshot_path,
                &crate::cache::ShuffleSnapshot {
                    keys,
                    weights: self.jump_weights.clone(),
                },
            );
        }
        self.jump_since_recalc = 0;
    }

    /// 随机模式下挑下一首：优先消费「下一首播放」覆盖项，否则按缓存权重跳转，
    /// 避开当前曲与已移除项；每 JUMP_RECALC 首重算一次权重表。返回队列内位置。
    fn pick_jump(&mut self, delta: isize) -> Option<usize> {
        if self.play_queue.is_empty() {
            return None;
        }
        // 只处理向前切曲；向后（上一首）仍沿自然队列倒退，符合直觉。
        if delta <= 0 {
            return None;
        }
        if self.jump_weights.len() != self.play_queue.len() || self.jump_since_recalc >= JUMP_RECALC
        {
            self.recalc_jump_weights();
        }
        let seed = self.next_seed();
        let pick = shuffle::weighted_jump(
            &self.play_queue,
            &self.jump_weights,
            self.current,
            &self.queue_removed,
            seed,
        );
        self.jump_since_recalc += 1;
        pick
    }

    /// 切换播放模式时不换列表、也不洗牌：队列始终沿用自然顺序，
    /// 随机模式的差异只体现在切曲时的加权跳转上。游标仍指向当前曲。
    fn reorder_queue_for_mode(&mut self) {
        if self.play_queue.is_empty() {
            return;
        }
        if self.mode == LoopMode::One {
            return;
        }
        let current = self.current;
        self.play_cursor = current
            .and_then(|index| self.play_queue.iter().position(|&item| item == index))
            .unwrap_or(self.play_cursor);
        self.play_next_override = None;
        self.recalc_jump_weights();
    }

    /// 唯一的实际播放顺序。
    fn playback_order(&self) -> Vec<usize> {
        self.play_queue
            .iter()
            .copied()
            .filter(|&index| index < self.tracks.len())
            .collect()
    }

    // ------------------------------------------------------------ 播放控制

    fn play_index(&mut self, index: usize) {
        self.play_index_with(index, false);
    }

    /// 用户点播按数据源分派语义：
    /// - 乐库：只把这一首注入下一首位并立即播放，绝不整库入队；
    /// - 最近 / 喜欢 / 自建歌单：用当前可见列表（含域内搜索结果）整份重建队列。
    /// 非用户调用（续播 / 上下曲）只对齐游标，不动队列结构。
    fn play_index_with(&mut self, index: usize, user_initiated: bool) {
        if index >= self.tracks.len() {
            return;
        }
        if !user_initiated {
            self.align_cursor(index);
            self.start_track(index);
            return;
        }
        if self.collection.activates_single_track() {
            self.play_single_immediate(index);
        } else {
            self.build_queue(Some(index));
            self.start_track(index);
        }
    }

    /// 乐库 / 全局大搜索的点播语义：把目标曲移到「下一首」位（已在队列则
    /// 先摘除再插入，剪切不复制），随后立即切过去播放。
    ///
    /// 与 `play_next` 的区别：这里是「注入 + 立即转场」，用于双击播放；
    /// `play_next` 只排队、不打断当前播放，用于右键菜单 / 搜索框的入队动作。
    /// 把给定的曲目索引整份作为队列播放（搜索结果「播放全部」用），不改写曲库集合。
    fn play_indices_all(&mut self, order: &[usize]) {
        if order.is_empty() {
            self.notify("没有可播放的曲目");
            return;
        }
        let first = order[0];
        self.play_queue_from(order, first);
    }

    /// 用给定曲目列表整体替换播放队列，并从 `start` 开始播放。
    /// 首页「大家都在听」点任意一首即拿当前 9 首整份入队，而不是插播单曲。
    fn play_queue_from(&mut self, order: &[usize], start: usize) {
        if order.is_empty() || start >= self.tracks.len() {
            return;
        }
        let cursor = queue_cursor_for(order, start);
        self.play_queue = order.to_vec();
        self.queue_source = order.to_vec();
        self.queue_scope = None;
        self.queue_removed.clear();
        self.play_cursor = cursor;
        self.play_next_override = None;
        self.guess_flow = None;
        self.recalc_jump_weights();
        self.start_track(start);
    }

    pub(crate) fn play_single_immediate(&mut self, index: usize) {
        if index >= self.tracks.len() {
            return;
        }
        self.guess_flow = None;
        if self.play_queue.is_empty() {
            // 冷启动无队列：退化为仅此一曲的最小队列，不物化整个乐库。
            self.queue_source = vec![index];
            self.play_queue = vec![index];
            self.queue_scope = Some(self.collection);
            self.queue_removed.clear();
            self.play_cursor = 0;
        } else {
            self.queue_removed.remove(&index);
            let (queue, position) = inject_next_in_queue(&self.play_queue, self.current, index);
            self.play_queue = queue;
            self.play_cursor = position;
        }
        // 立即转场，不需要延迟覆盖项（那是「只排队不打断」才用的）。
        self.play_next_override = None;
        self.recalc_jump_weights();
        self.start_track(index);
    }

    /// 队列里双击播放：只定位游标并出声，绝不重新随机 / 插播 / 重建队列。
    fn play_index_in_queue(&mut self, index: usize) {
        if index >= self.tracks.len() {
            return;
        }
        self.align_cursor(index);
        self.start_track(index);
    }

    fn align_cursor(&mut self, index: usize) {
        if let Some(position) = self.play_queue.iter().position(|&item| item == index) {
            self.play_cursor = position;
        }
    }

    /// 开始一首曲目的收听会话（在 `start_track` 播放成功后调用）。
    fn begin_listen(&mut self, index: usize) {
        let key = self.tracks[index].path.to_string_lossy().into_owned();
        let track_secs = self.tracks[index].duration.as_secs_f32();
        self.listen_session = Some(ListenSession {
            key,
            track_secs,
            listened: 0.0,
        });
    }

    /// 结算当前收听会话：把累计的真实播放秒数交给 Store 按听满规则判定。
    /// 切歌 / 停止 / 退出前都会调用，避免试听前奏被误计为一次播放。
    fn settle_listen(&mut self) {
        if let Some(session) = self.listen_session.take()
            && self.store.settle_listen(
                &session.key,
                session.track_secs,
                session.listened,
                Store::now_secs(),
            )
        {
            self.store.save();
        }
    }

    /// 播放中累计真实收听秒数（暂停 / 缓冲时不计），由 tick 调用。
    fn accrue_listen(&mut self, dt: f32) {
        if self.playing()
            && let Some(session) = self.listen_session.as_mut()
        {
            session.listened += dt;
        }
    }

    /// 真正载入并开始播放一首曲目（不涉及队列顺序）。
    fn start_track(&mut self, index: usize) {
        // 切歌极光：在 current 改写前留下旧配色，方向由 advance 指定（上一曲为 -1）。
        // 首次载入（启动恢复、曲库第一次点播）没有旧曲目可滑出，不算切歌。
        let first_load = self.was_empty;
        let previous_index = self.current;
        let previous_colors = self.theme_colors().map(|colors| colors.aurora);
        let direction = std::mem::replace(&mut self.aurora_dir_hint, 1);
        let mut switched = false;
        if self.audio.is_none() {
            match AudioEngine::new() {
                Ok(mut engine) => {
                    engine.set_volume(self.volume * self.fade_gain);
                    engine.set_eq(&self.eq);
                    self.audio = Some(engine);
                }
                Err(reason) => {
                    tracing::error!(error = %reason, "播放前重建音频设备失败");
                    self.notify(format!("音频设备初始化失败：{reason}"));
                    return;
                }
            }
        }
        // 切歌前先结算上一首的收听会话（试听前奏不计次），再开新会话。
        self.settle_listen();
        let path = self.tracks[index].path.clone();
        tracing::info!(index, path = %path.display(), "播放曲目");
        let mut abort_after_failures = false;
        if let Some(engine) = self.audio.as_mut() {
            match engine.play(&path) {
                Ok(()) => {
                    switched = true;
                    self.fade_gain = if self.config.fade_playback { 0.0 } else { 1.0 };
                    self.fade_target = 1.0;
                    self.pause_pending = false;
                    self.current = Some(index);
                    self.selected = Some(index);
                    self.load_failures = 0;
                    self.seek_secs = 0.0;
                    self.seek_dragging = false;
                    self.pending_seek = None;
                    self.resume_pos = None;
                    self.was_empty = false;
                    self.lyric_ready = false;
                    self.lyric_velocity = 0.0;
                    self.lyric_drag_active = false;
                    self.lyric_drag_moved = false;
                    self.lyric_drag_idle_at = None;
                    self.lyric_previewing = false;
                    self.lyric_rebounding = false;
                    self.lyric_glyph_scale.clear();
                    self.lyric_scale_line = usize::MAX;
                    self.lyric_d3_mouse = egui::Vec2::ZERO;
                    self.lyric_scroll_tween = None;
                    self.lyric_scroll_target = 0.0;
                    self.bar_scroll = 0.0;
                    let key = path.to_string_lossy().into_owned();
                    // 最近播放即时置顶；有效次数 / 时长等会话结束再按听满规则结算。
                    self.store.record_play(&key);
                    self.store.save();
                    self.begin_listen(index);
                    // 最近播放按真实播放时间即时置顶：正在浏览该集合时立即重排，
                    // 不改动播放队列，也不影响其它集合的排序偏好。
                    if self.collection == Collection::Recent {
                        self.rebuild_visible();
                    }
                    self.config.last_track = key;
                    self.config.last_position = 0.0;
                    self.config.last_scope = self.queue_scope.unwrap_or(self.collection).key();
                }
                Err(reason) => {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.load_failures = self.load_failures.saturating_add(1);
                    tracing::error!(
                        path = %path.display(),
                        error = %reason,
                        failures = self.load_failures,
                        "播放失败"
                    );
                    // 连续失败数达到队列长度，说明剩下的全是坏文件：停止自动跳曲，
                    // 只提示一次，避免每帧 advance + toast 刷屏。
                    if self.load_failures >= self.play_queue.len().max(1) {
                        abort_after_failures = true;
                    } else {
                        self.notify(format!("无法播放 {name}：{reason}"));
                    }
                }
            }
        }
        if abort_after_failures {
            let total = self.load_failures;
            self.stop_playback();
            self.notify(format!("连续 {total} 首无法播放，已停止自动跳曲"));
            return;
        }
        if switched {
            self.apply_output_gain();
            let fallback = self
                .theme_colors()
                .map(|colors| colors.aurora)
                .unwrap_or([self.accent(); 3]);
            let next = self
                .tracks
                .get(index)
                .and_then(|track| {
                    self.covers
                        .colors_for(&track.path, track.cover_bytes.as_deref())
                })
                .map(|colors| colors.for_theme(self.dark()).aurora)
                .unwrap_or(fallback);
            // 首次播放直接落位到新配色，不启动滑入/汇聚过渡；
            // 只有已经有一首歌在放、真正换歌时才走切歌动画。
            self.aurora_from = previous_colors.unwrap_or(fallback);
            self.aurora_to = next;
            self.aurora_dir = direction;
            self.aurora_progress = Self::aurora_progress_after_load(first_load);
            // 封面切歌过渡：只有真正换曲（非首次载入）且曲目变了才启动。
            let cover_changed = !first_load && previous_index != Some(index);
            self.cover_switch_from = if cover_changed { previous_index } else { None };
            self.cover_switch_t = if cover_changed { 0.0 } else { 1.0 };
        }
    }

    /// 右键「下一首播放」/ 全局搜索「添加到下一首」：把这首歌移到当前曲之后
    /// （已在队列则先移除再插，不复制），并记录覆盖项——随机模式下下一首也
    /// 强制是它。只排到下一首，不打断当前播放。
    pub(crate) fn play_next(&mut self, index: usize) {
        if index >= self.tracks.len() {
            return;
        }
        self.queue_removed.remove(&index);
        self.play_queue.retain(|&item| item != index);
        let position = self
            .play_queue
            .iter()
            .position(|&item| Some(item) == self.current)
            .map(|position| position + 1)
            .unwrap_or(0)
            .min(self.play_queue.len());
        self.play_queue.insert(position, index);
        self.play_next_override = Some(index);
        // 队列结构变了，权重表需按新队列重算。
        self.recalc_jump_weights();
        let name = self.tracks[index].title.clone();
        self.notify(format!("下一首播放：{name}"));
    }

    /// 用户手动切曲：250ms 内的连点只认第一次，避免快速连点反复重载 / 闪屏。
    /// 曲目自然结束的自动切曲不走这里，不受去抖影响。
    pub(crate) fn request_skip(&mut self, delta: isize) {
        let now = Instant::now();
        if self
            .last_manual_skip
            .is_some_and(|at| now.duration_since(at) < Duration::from_millis(250))
        {
            return;
        }
        self.last_manual_skip = Some(now);
        self.advance(delta);
    }

    fn advance(&mut self, delta: isize) {
        if self.tracks.is_empty() {
            return;
        }
        // 下一曲旧极光左移、新极光右进；上一曲相反。
        self.aurora_dir_hint = if delta < 0 { -1 } else { 1 };
        // 单曲循环只约束「播完自动续播」；手动上一曲 / 下一曲仍按队列切换，
        // 因此这里不再拦截 LoopMode::One。
        if self.play_queue.is_empty() {
            self.build_queue(None);
            if let Some(&first) = self.play_queue.first() {
                self.play_index(first);
            }
            return;
        }
        // 右键「下一首播放」/ 全局搜索「添加到下一首」的覆盖项：任何模式下
        // 下一次向前切曲都强制播它（随机模式也覆盖加权跳转）。向后切曲不受影响。
        if delta > 0
            && let Some(target) = self.play_next_override
            && let Some(position) = self.play_queue.iter().position(|&item| item == target)
        {
            self.play_next_override = None;
            self.play_cursor = position;
            self.play_index(target);
            return;
        }

        let len = self.play_queue.len() as isize;
        let position = self
            .current
            .and_then(|index| self.play_queue.iter().position(|&item| item == index))
            .map(|position| position as isize)
            .unwrap_or(if delta > 0 { -1 } else { 0 });

        // 随机模式向前切曲：按缓存权重跳转，不沿队列按顺序走。
        if self.mode == LoopMode::Shuffle
            && delta > 0
            && let Some(next) = self.pick_jump(delta)
        {
            self.play_cursor = next;
            self.play_index(self.play_queue[next]);
            return;
        }

        // 顺序播放：走到队尾（且没有覆盖项）就停住，不回卷。
        if self.mode.stops_at_end() && delta > 0 && position >= len - 1 {
            if let Some(engine) = self.audio.as_mut() {
                engine.stop();
            }
            self.pause_pending = false;
            self.notify("已播放到队列末尾");
            return;
        }

        // 列表循环 / 顺序播放的手动切曲：沿自然队列走；列表循环回卷，顺序播放不回卷。
        let mut next = if self.mode.stops_at_end() && delta > 0 {
            position + delta
        } else {
            ((position + delta) % len + len) % len
        };
        let mut guard = 0;
        while guard < len && next >= 0 && next < len {
            let candidate = self.play_queue[next as usize];
            if !self.queue_removed.contains(&candidate) {
                self.play_cursor = next as usize;
                self.play_index(candidate);
                return;
            }
            next = ((next + delta) % len + len) % len;
            guard += 1;
        }
        // 顺序播放到最后且后面全被移除：停在末尾。
        if self.mode.stops_at_end() && delta > 0 {
            if let Some(engine) = self.audio.as_mut() {
                engine.stop();
            }
            self.pause_pending = false;
        }
    }

    /// 记录当前曲目与进度，供下次启动从同一位置继续。
    fn persist_position(&mut self) {
        // 进度快照本身就是一次完整落盘，顺手清掉滑杆的脏标记。
        self.config_dirty_at = None;
        if let Some(index) = self.current {
            self.config.last_track = self.tracks[index].path.to_string_lossy().into_owned();
            self.config.last_position = self.seek_secs.max(0.0);
        }
        // 队列与归属列表即使当前没有播放也要保存，重启后队列才不会变空
        self.config.last_scope = self.queue_scope.unwrap_or(self.collection).key();
        self.config.last_queue = self
            .play_queue
            .iter()
            .filter_map(|&index| self.tracks.get(index))
            .map(|track| track.path.to_string_lossy().into_owned())
            .collect();
        self.config.save();
    }

    /// 真正停止播放：清空当前曲目与播放态。
    /// 「清空队列」「移除正在播放的曲目」都走这里，不再出现音频还在响、
    /// 界面却显示没有队列的错位状态。
    fn stop_playback(&mut self) {
        self.settle_listen();
        if let Some(engine) = self.audio.as_mut() {
            engine.stop();
        }
        self.current = None;
        self.selected = None;
        self.was_empty = true;
        self.load_failures = 0;
        self.seek_secs = 0.0;
        self.seek_dragging = false;
        self.pending_seek = None;
        self.resume_pos = None;
        self.lyric_ready = false;
        self.lyric_velocity = 0.0;
        self.lyric_drag_active = false;
        self.lyric_drag_moved = false;
        self.lyric_drag_idle_at = None;
        self.lyric_previewing = false;
        self.lyric_rebounding = false;
        self.lyric_glyph_scale.clear();
        self.lyric_scale_line = usize::MAX;
        self.lyric_d3_mouse = egui::Vec2::ZERO;
        self.lyric_scroll_tween = None;
        self.lyric_scroll_target = 0.0;
        self.bar_scroll = 0.0;
        self.pause_pending = false;
        self.fade_gain = 1.0;
        self.fade_target = 1.0;
        self.config.last_track.clear();
        self.config.last_position = 0.0;
        self.config.save();
    }

    fn toggle_play(&mut self) {
        let loaded = self
            .audio
            .as_ref()
            .map(|engine| !engine.empty())
            .unwrap_or(false);
        if let Some(index) = self.current {
            if !loaded {
                // 恢复了上次的曲目但还没真正载入音频：先取出恢复点，
                // 再载入曲目（start_track 会清空 resume_pos），随后跳到该位置。
                let resume = self.resume_pos.take();
                self.play_index(index);
                if let Some(position) = resume {
                    self.pending_seek = Some(position);
                    self.seek_secs = position.as_secs_f32();
                    self.config.last_position = position.as_secs_f32();
                }
                return;
            }
            let fade = self.config.fade_playback;
            let pausing = self
                .audio
                .as_ref()
                .is_some_and(|engine| !engine.is_paused());
            if pausing && fade {
                // 淡出：等 tick 把增益降到 0 再真正暂停，避免突兀截断。
                self.pause_pending = true;
                self.fade_target = 0.0;
            } else if pausing {
                if let Some(engine) = self.audio.as_mut() {
                    engine.pause();
                }
                self.lyric_ready = false;
                // 暂停瞬间落盘，避免紧接着退出时丢掉最后几秒进度
                self.persist_position();
            } else {
                if let Some(engine) = self.audio.as_mut() {
                    engine.play_resume();
                }
                self.pause_pending = false;
                self.fade_gain = if fade { 0.0 } else { 1.0 };
                self.fade_target = 1.0;
                self.apply_output_gain();
                self.lyric_ready = false;
            }
        } else {
            self.build_queue(None);
            if let Some(&first) = self.play_queue.first() {
                self.play_index(first);
            } else {
                self.advance(1);
            }
        }
    }

    fn current_duration(&self) -> Duration {
        self.current
            .map(|index| self.tracks[index].duration)
            .unwrap_or(Duration::ZERO)
    }

    fn is_favorite(&self, index: usize) -> bool {
        self.tracks
            .get(index)
            .map(|track| self.store.is_liked(&track.path.to_string_lossy()))
            .unwrap_or(false)
    }

    fn toggle_favorite(&mut self, index: usize) {
        let Some(path) = self.tracks.get(index).map(|t| t.path.clone()) else {
            return;
        };
        let liked = self.store.toggle_like(&path.to_string_lossy());
        tracing::info!(path = %path.display(), liked, "切换喜欢");
        self.store.save();
        if self.collection == Collection::Liked {
            self.rebuild_visible();
        }
        self.notify(if liked {
            "已加入我的喜欢"
        } else {
            "已从我的喜欢移除"
        });
    }

    /// 把曲目加入歌单
    fn add_to_playlist(&mut self, index: usize, playlist: usize) {
        let Some(path) = self
            .tracks
            .get(index)
            .map(|t| t.path.to_string_lossy().into_owned())
        else {
            return;
        };
        let Some(list) = self.store.playlists.get_mut(playlist) else {
            return;
        };
        if list.tracks.iter().any(|entry| entry == &path) {
            self.notify("这首已经在歌单里了");
            return;
        }
        // 新加入的曲目置顶（与「我的喜欢」一致：默认按添加时间倒序）
        list.tracks.insert(0, path);
        let name = list.name.clone();
        self.store.save();
        if self.collection == Collection::Playlist(playlist) {
            self.rebuild_visible();
        }
        self.notify(format!("已加入「{name}」"));
    }

    fn is_muted(&self) -> bool {
        self.volume <= 0.001
    }

    fn toggle_mute(&mut self) {
        if self.is_muted() {
            self.set_volume(self.volume_before_mute.max(0.1));
        } else {
            self.volume_before_mute = self.volume;
            self.set_volume(0.0);
        }
    }

    /// 高频改动（滑杆 / 键盘）只登记脏标记，停手 500ms 后统一落盘。
    fn request_config_save(&mut self) {
        self.config_dirty_at = Some(Instant::now());
    }

    fn set_volume(&mut self, value: f32) {
        self.volume = value.clamp(0.0, 1.0);
        if !self.is_muted() {
            self.volume_before_mute = self.volume;
        }
        self.apply_output_gain();
        self.config.volume = self.volume;
        self.request_config_save();
    }

    fn cycle_mode(&mut self) {
        self.mode = self.mode.next();
        tracing::info!(mode = self.mode.key(), "切换播放模式");
        self.config.mode = self.mode.key().to_string();
        self.config.save();
        self.reorder_queue_for_mode();
        self.notify(format!("播放模式：{}", self.mode.label()));
    }

    fn set_mode(&mut self, mode: LoopMode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.config.mode = mode.key().to_string();
        self.config.save();
        self.reorder_queue_for_mode();
        self.notify(format!("播放模式：{}", mode.label()));
    }

    fn set_sort(&mut self, sort: Option<Sort>) {
        self.sort = sort;
        let key = self.collection.key();
        if let Some(sort) = sort {
            self.sorts.insert(key.clone(), sort);
            self.config.sorts.insert(key, sort.encode());
        } else {
            self.sorts.remove(&key);
            self.config.sorts.remove(&key);
        }
        // 兼容旧字段：音乐库排序仍同步写 config.sort；全部集合排序落盘到 config.sorts。
        if self.collection == Collection::All {
            self.config.sort = sort.map(|s| s.encode()).unwrap_or_default();
        }
        self.config.save();
        self.rebuild_visible();
    }

    fn apply_sort_key(&mut self, key: SortKey) {
        // 三态排序（UI-123）：升序 → 降序 → 自然序（None）→ 升序。
        let sort = Sort::cycle_three_state(self.sort, key);
        self.set_sort(sort);
    }

    fn set_accent(&mut self, accent: AccentTheme) {
        self.accent = accent;
        self.config.accent = accent.key().to_string();
        self.config.save();
        tracing::info!(accent = accent.key(), "切换强调色");
    }

    fn set_theme(&mut self, mode: ThemeMode) {
        if self.theme_mode == mode {
            return;
        }
        self.theme_mode = mode;
        self.config.theme = mode.key().to_string();
        self.config.save();
        tracing::info!(theme = mode.key(), "切换主题");
    }

    fn set_view_mode(&mut self, mode: ViewMode) {
        if self.view_mode == mode {
            return;
        }
        self.view_mode = mode;
        self.config.view_mode = mode.key().to_string();
        self.config.save();
    }

    fn toggle_nav(&mut self) {
        self.config.nav_collapsed = !self.config.nav_collapsed;
        self.config.save();
    }

    fn import_mode(&self) -> ImportMode {
        ImportMode::parse(&self.config.import_mode)
    }

    fn set_import_mode(&mut self, mode: ImportMode) {
        self.config.import_mode = mode.key().to_string();
        self.config.save();
        self.notify(format!("导入方式：{}", mode.label()));
    }

    // ------------------------------------------------------------ 均衡器

    fn push_eq(&mut self) {
        self.config.eq_enabled = self.eq.enabled;
        self.config.eq_preset = self.eq.preset.key().to_string();
        self.config.eq_gains = self.eq.gains.to_vec();
        self.config.eq_preamp = self.eq.preamp;
        self.config.bass_boost = self.eq.bass_boost;
        self.config.reverb_mix = self.eq.reverb;
        self.config.stereo_width = self.eq.stereo_width;
        self.config.dsp_mode = self.eq.dsp_mode.key().to_string();
        self.config.fx_preset = self.eq.fx.key.to_string();
        self.config.auto_gain = self.eq.auto_gain;
        self.config.eq_apo = self.eq.apo_filters.clone();
        self.config.eq_apo_active = self.eq.apo_active;
        self.request_config_save();
        if let Some(engine) = self.audio.as_mut() {
            engine.set_eq(&self.eq);
        }
    }

    fn set_eq_preset(&mut self, preset: Preset) {
        self.eq.apply_preset(preset);
        if preset != Preset::Flat {
            self.eq.switch_to_eq();
        }
        self.push_eq();
    }

    /// 切换音效面板 Tab。只切换面板，不自动启动任何一侧：
    /// 均衡器与音效默认都是关闭的，只有用户点了具体预设 / 打开「启用均衡器」开关才生效。
    fn set_eq_tab(&mut self, to_eq: bool) {
        if self.eq_tab_eq == to_eq {
            return;
        }
        self.eq_tab_eq = to_eq;
        // 切到另一侧时若原来那侧正在生效，则关闭它（互斥），但不启动目标侧。
        match self.eq.dsp_mode {
            DspMode::Fx if to_eq => {
                self.eq.switch_off();
                self.notify("已关闭音效；均衡器默认关闭，点预设或开启开关后生效");
            }
            DspMode::Eq if !to_eq => {
                self.eq.switch_off();
                self.notify("已关闭均衡器；音效默认关闭，点预设后生效");
            }
            _ => {}
        }
        self.push_eq();
    }

    /// 选择一个音效预设（FX 模式）。点「关闭」回到原声直通。
    fn set_fx_preset(&mut self, preset: FxPreset) {
        if preset == FxPreset::OFF {
            self.eq.switch_off();
            self.notify("音效已关闭，恢复原声");
        } else {
            self.eq.switch_to_fx(preset);
            self.notify(format!("音效：{}", preset.label));
        }
        self.push_eq();
    }

    // ------------------------------------------------------------ 播放页动画

    /// 从播放条位置放大进入播放页。
    fn open_playing(&mut self) {
        if self.view == View::Playing {
            return;
        }
        self.previous_view = self.view;
        self.zoom_from = if self.player_rect.is_positive() {
            self.player_rect
        } else {
            Rect::from_center_size(pos2(640.0, 700.0), vec2(600.0, PLAYER_H))
        };
        self.zoom = 0.0;
        self.zoom_target = 1.0;
        self.view = View::Playing;
        self.lyric_ready = false;
    }

    /// 收起播放页（向播放条位置缩回）。
    fn close_playing(&mut self) {
        if self.view != View::Playing {
            return;
        }
        self.zoom_target = 0.0;
    }

    /// 播放页缩放到 0 后应落在哪个视图。
    /// 只有播放页本身还开着才回到进入前的视图；动画期间已经跳到歌手 / 专辑等
    /// 二级页时保持新视图，避免「跳过去又闪回首页」。
    fn view_after_zoom_close(view: View, previous: View) -> View {
        if view == View::Playing {
            previous
        } else {
            view
        }
    }

    // ------------------------------------------------------------ 每帧推进

    /// 切歌极光的固定时长（秒）。只保留横向滑行一套过渡。
    fn aurora_duration() -> f32 {
        3.0
    }

    /// 首次载入没有旧曲目可滑出，直接落位；真实切歌才从 0 开始过渡。
    fn aurora_progress_after_load(first_load: bool) -> f32 {
        if first_load { 1.0 } else { 0.0 }
    }

    /// 播放页展开/收起的固定时长（秒）。到点即切换，不留指数拖尾。
    fn zoom_duration() -> f32 {
        0.72
    }

    /// 固定步长推进，避免慢帧时出现逼近拖尾。
    fn zoom_step(current: f32, target: f32, dt: f32) -> f32 {
        let step = dt / Self::zoom_duration();
        if current < target {
            (current + step).min(target)
        } else {
            (current - step).max(target)
        }
    }

    /// 把主音量与淡入淡出增益一起写入播放器。
    fn apply_output_gain(&mut self) {
        let gain = self.volume * self.fade_gain;
        if let Some(engine) = self.audio.as_mut() {
            engine.set_volume(gain);
        }
    }

    /// 播放 / 暂停短淡入淡出（约 0.16~0.22 秒）。
    fn update_fade(&mut self, dt: f32) {
        if !self.config.fade_playback {
            self.fade_gain = 1.0;
            self.fade_target = 1.0;
            if self.pause_pending {
                self.pause_pending = false;
                if let Some(engine) = self.audio.as_mut() {
                    engine.pause();
                }
                self.lyric_ready = false;
                self.persist_position();
            }
            return;
        }
        if (self.fade_gain - self.fade_target).abs() > 0.0005 {
            let duration = if self.fade_target > self.fade_gain {
                0.22
            } else {
                0.16
            };
            let step = dt / duration;
            if self.fade_gain < self.fade_target {
                self.fade_gain = (self.fade_gain + step).min(self.fade_target);
            } else {
                self.fade_gain = (self.fade_gain - step).max(self.fade_target);
            }
            self.apply_output_gain();
        }
        if self.pause_pending && self.fade_gain <= 0.001 {
            self.pause_pending = false;
            if let Some(engine) = self.audio.as_mut() {
                engine.pause();
            }
            self.lyric_ready = false;
            self.persist_position();
        }
    }

    /// 收取系统媒体键事件，在 UI 线程执行对应操作。
    fn poll_smtc_buttons(&mut self) {
        while let Ok(button) = self.smtc_button_rx.try_recv() {
            match button {
                smtc::SmtcButton::Play => {
                    if !self.playing() {
                        self.toggle_play();
                    }
                }
                smtc::SmtcButton::Pause => {
                    if self.playing() {
                        self.toggle_play();
                    }
                }
                smtc::SmtcButton::Next => self.request_skip(1),
                smtc::SmtcButton::Previous => self.request_skip(-1),
                smtc::SmtcButton::Stop => self.stop_playback(),
                smtc::SmtcButton::Seek(position) => {
                    self.pending_seek = Some(position);
                    self.seek_secs = position.as_secs_f32();
                    self.lyric_ready = false;
                }
            }
        }
    }

    /// 把当前曲目与播放状态推送到系统媒体浮层。状态键未变时不重复发送，
    /// 封面只取一次并压缩到 256px，避免每帧编码大图。
    fn sync_smtc(&mut self) {
        let Some(smtc) = self.smtc.as_ref() else {
            return;
        };
        let Some(index) = self.current else {
            if self.smtc_state_key.take().is_some() {
                smtc.update(smtc::SmtcUpdate {
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    playing: false,
                    position: Duration::ZERO,
                    duration: Duration::ZERO,
                    cover: Some(Vec::new()),
                });
            }
            return;
        };
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let playing = self.playing();
        let position = Duration::from_secs_f32(self.seek_secs.max(0.0));
        // 封面字节长度参与键，换封面（匹配后写入）时自动刷新系统缩略图；
        // 进度按整秒参与键，既不每帧刷系统 UI，也能让系统卡片进度条前进。
        let cover_len = track.cover_bytes.as_ref().map(Vec::len).unwrap_or(0) as u64;
        let key = (track.path.clone(), playing, cover_len, position.as_secs());
        if self.smtc_state_key.as_ref() == Some(&key) {
            return;
        }
        self.smtc_state_key = Some(key);
        // 封面缩放只在切歌/换封面时做一次，之后每秒的进度更新直接复用缓存。
        let cover = track.cover_bytes.as_ref().map(|bytes| {
            let cache_hit = self
                .smtc_cover_scaled
                .as_ref()
                .is_some_and(|(path, len, _)| path == &track.path && *len == cover_len);
            if cache_hit {
                self.smtc_cover_scaled.as_ref().unwrap().2.clone()
            } else {
                let scaled = crate::cover::downscale_bytes(bytes.clone(), 256);
                self.smtc_cover_scaled = Some((track.path.clone(), cover_len, scaled.clone()));
                scaled
            }
        });
        smtc.update(smtc::SmtcUpdate {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            playing,
            position,
            duration: track.duration,
            cover,
        });
    }

    fn tick(&mut self, dt: f32) {
        self.poll_smtc_buttons();
        self.dt = dt;
        // 歌词动效时钟：只在播放时推进，暂停时冻结，避免后台持续请求重绘。
        if self.playing() {
            self.lyric_anim_time += dt;
        }
        // 跨零点（23:59 → 00:00）自动刷新三张推荐卡；同一自然日只比较日期，不重算。
        // 冷启动后台扫描未完成时先不算：否则会用空曲库写入当天缓存，
        // 等曲库就绪后又因「已是今天」短路，首页一直空着。
        if !self.startup_scanning && self.store.recommend_cache.day != crate::store::today_key() {
            self.ensure_recommendations();
        }
        // 曲库后台任务完成后在 UI 线程统一应用，避免工作线程碰 egui / 播放状态。
        self.poll_bg_library();
        let motion = if self.config.reduce_aurora { 0.45 } else { 1.0 };
        self.clock += dt * motion * if self.playing() { 1.0 } else { 0.35 };
        self.update_fade(dt);
        // 主视图切换淡入（曲库 ↔ 设置 / 进入播放页前）
        let body = self.body_view();
        if body != self.last_body_view {
            // 全局前进 / 后退历史：播放页开合不改变 body，不会被记录进来。
            // 自己触发的跳转用 nav_suppress 标记跳过，避免来回自记录。
            if self.nav_suppress == Some(body) {
                self.nav_suppress = None;
            } else {
                self.nav_back.push(self.last_body_view);
                if self.nav_back.len() > 64 {
                    self.nav_back.remove(0);
                }
                self.nav_forward.clear();
            }
            self.last_body_view = body;
            // 只在首次启动时淡入一次。之后切页保持不透明：
            // 若每次切页都把 view_fade 归零，整块内容（含猜你想听大卡）会从
            // 透明淡入，肉眼看就是「切回来闪一下」。推荐数据已落盘，无需靠
            // 淡入掩盖重算，内容应当稳定直出。
            if !self.view_fade_started {
                self.view_fade = 0.0;
                self.view_fade_started = true;
            }
        } else if self.view_fade < 1.0 {
            self.view_fade = (self.view_fade + dt / 0.16).min(1.0);
        }
        if let Some(picker) = self.match_picker.as_mut()
            && picker.anim < 1.0
        {
            picker.anim = (picker.anim + dt / 0.18).min(1.0);
        }

        // 明暗过渡：auto 模式每帧都重新读本地时间，跨过昼夜边界会实时切换
        let target = if theme::resolve_dark(self.theme_mode) {
            1.0
        } else {
            0.0
        };
        let step = (dt / 0.28).clamp(0.0, 1.0);
        if (self.theme_blend - target).abs() < 0.002 {
            self.theme_blend = target;
        } else if self.theme_blend < target {
            self.theme_blend = (self.theme_blend + step).min(target);
        } else {
            self.theme_blend = (self.theme_blend - step).max(target);
        }

        // 极光：播放渐亮，暂停渐暗（暗得更慢，符合「缓慢熄灭」）
        let aurora_target = if self.playing() { 1.0 } else { 0.0 };
        let rate = if aurora_target > self.aurora {
            2.4
        } else {
            0.55
        };
        self.aurora += (aurora_target - self.aurora) * (1.0 - (-dt * rate).exp());
        self.update_glow_smooth(dt);

        // 切歌极光过渡：横向滑行约 3 秒、四面汇聚约 3.4 秒。
        // 用固定时长推进线性进度，缓动交给绘制端；这样不会像指数逼近那样
        // 起步过猛、看起来像光团被一下子甩出去。
        if self.aurora_progress < 1.0 {
            let duration = Self::aurora_duration();
            self.aurora_progress = (self.aurora_progress + dt / duration).min(1.0);
        }
        // 封面切歌过渡约 0.45 秒；到点清掉旧封面状态。
        if self.cover_switch_t < 1.0 {
            self.cover_switch_t = (self.cover_switch_t + dt / 0.45).min(1.0);
            if self.cover_switch_t >= 1.0 {
                self.cover_switch_from = None;
            }
        }

        // 播放页展开/收起固定时长推进，到点立即落位并切回主页视图。
        // 旧的指数逼近在最后 4% 会拖很久，出现「页面已收好、还要等一拍刷新」。
        if self.zoom != self.zoom_target {
            self.zoom = Self::zoom_step(self.zoom, self.zoom_target, dt);
            if self.zoom == self.zoom_target && self.zoom_target <= 0.0 {
                // 动画期间若已跳到歌手 / 专辑 / 推荐等二级页，不能被收起动画覆盖回首页。
                self.view = Self::view_after_zoom_close(self.view, self.previous_view);
                self.zoom_from = Rect::NOTHING;
            }
        }

        // 进度与跳转
        if let Some(position) = self.pending_seek.take() {
            if let Some(engine) = self.audio.as_mut()
                && let Err(reason) = engine.seek(position)
            {
                tracing::warn!(seconds = position.as_secs_f32(), error = %reason, "进度跳转失败");
                self.notify(format!("跳转失败：{reason}"));
            }
            self.seek_secs = position.as_secs_f32();
            self.lyric_ready = false;
            // 给音频线程一点时间真正落位。coarse seek 期间 get_pos() 会短暂回填到
            // 关键帧落点，若这期间继续读它会让扫色先跳到目标再被拉回、追不上声音。
            self.seek_settle = 0.45;
        } else if self.seek_settle > 0.0 {
            // 稳定期内用本地时钟推进：跳到目标位置后，扫色与声音都从这里同步起跑。
            // 播放中才推进；暂停时停在目标帧。
            self.seek_settle = (self.seek_settle - dt).max(0.0);
            if self.playing() {
                self.seek_secs += dt;
            }
        } else if self.current.is_some() && !self.seek_dragging {
            // 播放期用本地单调时钟推进，而非 rodio get_pos()：后者读的是送入
            // 解码缓冲的采样位置，领先实际听感一个缓冲期且会随缓冲回填跳变，
            // 正是「扫色整体偏快 + 个别字刷一下全上色」的根因。本地时钟与音频
            // 同为实时速率，seek / 切歌 / 续播时会校准起点，长期漂移可忽略。
            let engine_loaded = self.audio.as_ref().is_some_and(|engine| !engine.empty());
            if engine_loaded {
                self.seek_secs = advance_play_clock(self.seek_secs, dt, self.playing());
            }
        }

        // 猜你喜欢滚动接力：剩余不足 5 首时按算法再补 5 首，避免播完断档。
        if self.guess_flow.is_some() && self.playing() {
            self.refill_guess_flow();
        }

        // 累计真实收听秒数：暂停 / 缓冲期间不增长，seek 不影响（按听歌时长计次）。
        self.accrue_listen(dt);

        let empty = self
            .audio
            .as_ref()
            .map(|engine| engine.empty())
            .unwrap_or(true);
        if empty && !self.was_empty && self.current.is_some() {
            match self.mode {
                LoopMode::One => {
                    if let Some(index) = self.current {
                        tracing::info!(index, "单曲循环：曲目结束重播当前曲");
                        self.play_index(index);
                    }
                }
                LoopMode::Sequential => {
                    // 顺序播放：走到队列最后一首就停在末尾，不回卷、不循环。
                    let at_end = self
                        .current
                        .and_then(|index| self.play_queue.iter().position(|&item| item == index))
                        .is_some_and(|position| position + 1 >= self.play_queue.len());
                    if at_end {
                        tracing::info!("顺序播放：队列已播完，停止");
                        self.settle_listen();
                        self.pause_pending = false;
                        if let Some(engine) = self.audio.as_mut() {
                            engine.stop();
                        }
                        self.notify("已播放到队列末尾");
                    } else {
                        self.advance(1);
                    }
                }
                LoopMode::List | LoopMode::Shuffle => {
                    tracing::info!("曲目播放结束，按播放模式切换下一曲");
                    self.advance(1);
                }
            }
        }
        self.was_empty = empty;

        self.advance_lyrics(dt);
        // 进度在前面刚更新，SMTC 放在这里才能把最新位置推给系统卡片。
        self.sync_smtc();
        self.poll_online();
        self.poll_match_fetch();
        self.ensure_match_cover();
        self.poll_cover_apply();

        // 滑杆停手 500ms 后落盘；仍在连续拖动则不断顺延，拖一次只写一次。
        if self
            .config_dirty_at
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(500))
        {
            self.config.save();
            self.config_dirty_at = None;
        }
        // 每 5 秒记录一次播放进度，异常退出也能大致恢复
        if self.playing() && self.last_save.elapsed() > Duration::from_secs(5) {
            self.last_save = Instant::now();
            self.persist_position();
        }
    }

    /// 歌词滚动位置平滑跟随当前行（UI-010）
    fn advance_lyrics(&mut self, dt: f32) {
        let Some(index) = self.current else {
            return;
        };
        let lines = &self.tracks[index].lyrics;
        if lines.is_empty() {
            self.lyric_pos = 0.0;
            self.lyric_velocity = 0.0;
            self.lyric_previewing = false;
            self.lyric_rebounding = false;
            self.lyric_glyph_scale.clear();
            self.lyric_scale_line = usize::MAX;
            self.lyric_scroll_tween = None;
            self.lyric_scroll_target = 0.0;
            return;
        }
        // 拖拽预览期间冻结自动跟随；停手 750ms 后进入柔和回弹，缓缓回到播放行。
        if self.lyric_previewing {
            let cooling = self
                .lyric_drag_idle_at
                .is_some_and(|at| at.elapsed() < Duration::from_millis(750));
            if self.lyric_drag_active || cooling {
                return;
            }
            self.lyric_previewing = false;
            self.lyric_drag_idle_at = None;
            self.lyric_velocity = 0.0;
            self.lyric_scroll_tween = None;
            self.lyric_rebounding = true;
        }
        let offset = self.active_lyric_offset();
        let position = Duration::from_secs_f32(self.seek_secs.max(0.0));
        let adjusted = if offset >= 0.0 {
            position + Duration::from_secs_f32(offset)
        } else {
            position.saturating_sub(Duration::from_secs_f32(-offset))
        };
        use crate::core::lyric_effect::ScrollEasing;
        let fx = self.config.lyric_effect.clone();
        let track_duration = Some(self.tracks[index].duration).filter(|d| !d.is_zero());
        // 显示行包含独立的间奏呼吸点行：滚动目标与夹取都按显示行计算。
        let rows = lyrics::build_display_rows(
            lines,
            fx.gap_dots_enabled,
            fx.gap_dots_min_ms as u64,
            track_duration,
        );
        let last_row = rows.len().saturating_sub(1) as f32;
        let target = lyrics::active_display_index(&rows, adjusted) as f32;
        let target = target.clamp(0.0, last_row);
        if self.lyric_rebounding {
            // 柔和回弹：指数缓动（约 0.8s 落位），越接近目标越慢，没有弹簧的过冲。
            self.lyric_scroll_tween = None;
            let rate = 1.0 - (-dt * 4.2).exp();
            self.lyric_pos += (target - self.lyric_pos) * rate;
            self.lyric_velocity = 0.0;
            if (target - self.lyric_pos).abs() < 0.015 {
                self.lyric_pos = target;
                self.lyric_rebounding = false;
                self.lyric_ready = true;
                self.lyric_scroll_target = target;
            }
        } else if !self.lyric_ready || (target - self.lyric_pos).abs() > 5.0 {
            self.lyric_pos = target;
            self.lyric_velocity = 0.0;
            self.lyric_scroll_tween = None;
            self.lyric_scroll_target = target;
            self.lyric_ready = true;
        } else {
            if fx.scroll_easing == ScrollEasing::Spring {
                // 切回弹簧时丢弃未完成的缓动补间，避免两套运动叠加。
                if self.lyric_scroll_tween.take().is_some() {
                    self.lyric_velocity = 0.0;
                }
                let (position, velocity) =
                    lyrics::view::spring_step(self.lyric_pos, self.lyric_velocity, target, dt);
                self.lyric_pos = position;
                self.lyric_velocity = velocity;
                self.lyric_scroll_target = target;
            } else {
                let changed = (self.lyric_scroll_target - target).abs() > 0.001
                    || (self.lyric_scroll_tween.is_none()
                        && (target - self.lyric_pos).abs() > 0.001);
                if changed {
                    let last_target = last_row;
                    let to_top = target <= 0.5 && self.lyric_pos > 0.5;
                    let to_bottom =
                        target >= (last_target - 0.5).max(0.5) && self.lyric_pos < target - 0.5;
                    let (duration_ms, delay_ms) = if to_top {
                        (
                            fx.scroll_top_duration_ms as f32,
                            fx.scroll_top_delay_ms as f32,
                        )
                    } else if to_bottom {
                        (
                            fx.scroll_bottom_duration_ms as f32,
                            fx.scroll_bottom_delay_ms as f32,
                        )
                    } else {
                        (fx.scroll_duration_ms as f32, 0.0)
                    };
                    if duration_ms <= 0.0 {
                        self.lyric_pos = target;
                        self.lyric_velocity = 0.0;
                        self.lyric_scroll_tween = None;
                    } else {
                        self.lyric_scroll_tween = Some(LyricScrollTween {
                            from: self.lyric_pos,
                            to: target,
                            started: Instant::now(),
                            delay_ms: delay_ms.max(0.0),
                            duration_ms,
                            easing: fx.scroll_easing,
                        });
                    }
                    self.lyric_scroll_target = target;
                }
                if let Some(tw) = self.lyric_scroll_tween {
                    let elapsed = tw.started.elapsed().as_secs_f32() * 1000.0;
                    if elapsed < tw.delay_ms {
                        self.lyric_velocity = 0.0;
                        self.lyric_pos = tw.from;
                    } else {
                        let t = ((elapsed - tw.delay_ms) / tw.duration_ms.max(1.0)).clamp(0.0, 1.0);
                        let eased = crate::core::lyric_effect::scroll_ease(tw.easing, t);
                        let prev = self.lyric_pos;
                        // Overshoot 曲线末段会略微过冲，限制在显示行范围内避免越界。
                        self.lyric_pos = (tw.from + (tw.to - tw.from) * eased).clamp(0.0, last_row);
                        self.lyric_velocity = (self.lyric_pos - prev) / dt.max(0.001);
                        if t >= 1.0 {
                            self.lyric_pos = tw.to;
                            self.lyric_velocity = 0.0;
                            self.lyric_scroll_tween = None;
                        }
                    }
                } else {
                    self.lyric_pos = target;
                    self.lyric_velocity = 0.0;
                    self.lyric_scroll_target = target;
                }
            }
        }
    }

    /// 歌词扫色（唱到的字）：播放条与播放页共用同一解析，保证两处完全同步。
    /// 配置为空或 auto 时按当前封面极光主色派生醒目颜色。
    fn sing_color(&self) -> Color32 {
        let fallback = Color32::from_rgb(246, 44, 78);
        let raw = self.config.lyric_sing_color.trim();
        if raw.is_empty() || raw.eq_ignore_ascii_case("auto") {
            let seed = self
                .theme_colors()
                .map(|c| c.aurora[0])
                .unwrap_or_else(|| self.accent());
            theme::auto_sing_color(seed, self.dark())
        } else {
            theme::parse_hex(raw).unwrap_or(fallback)
        }
    }

    /// 当前歌词行与行内进度（0~1），供播放条卡拉 OK 与播放页高亮使用。
    fn current_lyric(&self) -> Option<(String, f32)> {
        let index = self.current?;
        let lines = &self.tracks.get(index)?.lyrics;
        if lines.is_empty() {
            return None;
        }
        let position = Duration::from_secs_f32(self.seek_secs.max(0.0));
        let offset = self.active_lyric_offset();
        let adjusted = if offset >= 0.0 {
            position + Duration::from_secs_f32(offset)
        } else {
            position.saturating_sub(Duration::from_secs_f32(-offset))
        };
        let active = lyrics::active_index(lines, adjusted)?;
        let line = &lines[active];
        let end = lines
            .get(active + 1)
            .map(|next| next.time)
            .unwrap_or_else(|| line.time + Duration::from_secs(4));
        // 播放栏与播放页复用同一套进度解析：有逐字轴走 KTV 逐字进度，
        // 没有则退化为整行扫光。这样两处扫字完全一致，也少维护一套逻辑。
        let progress = lyrics::word_progress(line, adjusted, end).unwrap_or_else(|| {
            let span = end.saturating_sub(line.time).as_secs_f32().max(0.4);
            ((adjusted.saturating_sub(line.time).as_secs_f32()) / span).clamp(0.0, 1.0)
        });
        Some((line.text.clone(), progress))
    }

    /// 当前曲目实际使用的歌词偏移：单曲设置优先，未设置时沿用全局默认值。
    fn lyric_offset_for(&self, index: usize) -> f32 {
        self.tracks
            .get(index)
            .map(|track| {
                self.store
                    .lyric_offset(&track.path, self.config.lyric_offset)
            })
            .unwrap_or(self.config.lyric_offset)
    }

    fn active_lyric_offset(&self) -> f32 {
        self.current
            .map(|index| self.lyric_offset_for(index))
            .unwrap_or(self.config.lyric_offset)
    }

    /// 设置当前曲目的歌词偏移；没有选中曲目时改全局默认值。
    fn set_active_lyric_offset(&mut self, value: f32) {
        if let Some(index) = self.current
            && let Some(track) = self.tracks.get(index)
        {
            self.store.set_lyric_offset(&track.path, value);
            self.store.save();
        } else {
            self.config.lyric_offset = value;
            self.request_config_save();
        }
        self.lyric_ready = false;
    }

    /// 重置所有曲目的歌词偏移（含全局默认值），设置页的「全局重置」入口。
    fn reset_all_lyric_offsets(&mut self) {
        self.store.clear_all_lyric_offsets();
        self.store.save();
        self.config.lyric_offset = 0.0;
        self.request_config_save();
        self.lyric_ready = false;
    }

    /// 键盘快捷键（UI-012 / UI-125）：动作由 keymap 驱动，可应用内改键。
    /// 输入框聚焦时不拦截文本输入；快进/快退的 Shift 作为速度修饰，不算进绑定。
    fn handle_keys(&mut self, ctx: &egui::Context) {
        use keymap::Action;
        // 可参与改键的候选键；改键 UI 也只能从这张表里选，保证主按键名稳定。
        const KEYS: [(egui::Key, &str); 20] = [
            (egui::Key::F, "F"),
            (egui::Key::A, "A"),
            (egui::Key::N, "N"),
            (egui::Key::P, "P"),
            (egui::Key::Q, "Q"),
            (egui::Key::Space, "Space"),
            (egui::Key::Escape, "Escape"),
            (egui::Key::ArrowRight, "ArrowRight"),
            (egui::Key::ArrowLeft, "ArrowLeft"),
            (egui::Key::ArrowUp, "ArrowUp"),
            (egui::Key::ArrowDown, "ArrowDown"),
            (egui::Key::H, "H"),
            (egui::Key::J, "J"),
            (egui::Key::K, "K"),
            (egui::Key::L, "L"),
            (egui::Key::B, "B"),
            (egui::Key::M, "M"),
            (egui::Key::S, "S"),
            (egui::Key::E, "E"),
            (egui::Key::R, "R"),
        ];
        let (pressed, ctrl, shift, alt) = ctx.input(|i| {
            let pressed = KEYS
                .iter()
                .find(|(k, _)| i.key_pressed(*k))
                .map(|(_, n)| *n);
            (
                pressed,
                i.modifiers.ctrl,
                i.modifiers.shift,
                i.modifiers.alt,
            )
        });
        // 全局页面前进 / 后退：Alt+←/→，独立于可改键表（浏览器式页面导航，不与播放切曲混用）。
        if alt
            && !ctrl
            && !shift
            && self.rebinding.is_none()
            && !ctx.memory(|m| m.focused().is_some())
        {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.nav_go_back();
                return;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.nav_go_forward();
                return;
            }
        }
        // 改键捕获（UI-125）：等待新按键时，Esc 取消，其它键写成该动作的新绑定。
        if let Some(action) = self.rebinding {
            if let Some(name) = pressed {
                if name == "Escape" && !ctrl && !shift && !alt {
                    self.rebinding = None;
                    self.notify("已取消改键");
                } else {
                    let binding = keymap::Binding::new(ctrl, shift, alt, name);
                    if binding.is_valid() {
                        let display = binding.display();
                        self.config.keymap.insert(action.key().to_string(), binding);
                        self.config.save();
                        self.notify(format!("「{}」已改为 {}", action.label(), display));
                    } else {
                        self.notify("组合键无效，请换一个按键");
                    }
                    self.rebinding = None;
                }
            }
            return;
        }
        // 预计算全部命中结果，闭包结束即释放对 self.config 的借用，后面才能改 self。
        let hit = {
            let matches = |action: Action| {
                let Some(name) = pressed else {
                    return false;
                };
                let binding = keymap::binding_for(&self.config.keymap, action);
                if binding.key != name || binding.ctrl != ctrl || binding.alt != alt {
                    return false;
                }
                if matches!(action, Action::SeekForward | Action::SeekBackward) {
                    true // Shift 只调速度，不影响绑定匹配
                } else {
                    binding.shift == shift
                }
            };
            (
                matches(Action::FocusSearch),
                matches(Action::SelectAll),
                matches(Action::Cancel),
                matches(Action::TogglePlay),
                matches(Action::SeekForward),
                matches(Action::SeekBackward),
                matches(Action::VolumeUp),
                matches(Action::VolumeDown),
                matches(Action::NextTrack),
                matches(Action::PrevTrack),
                matches(Action::ToggleQueue),
            )
        };
        let (
            h_focus,
            h_select_all,
            h_cancel,
            h_play,
            h_forward,
            h_backward,
            h_vol_up,
            h_vol_down,
            h_next,
            h_prev,
            h_queue,
        ) = hit;
        let focused_text = ctx.memory(|m| m.focused().is_some());

        if h_focus {
            if self.view == View::Home {
                self.home_focus_search = true;
            } else {
                self.focus_search = true;
                self.view = View::Library;
            }
        }
        if h_select_all && self.select_mode {
            self.selection = self.visible.iter().copied().collect();
        }
        if h_cancel {
            self.toast = None;
            if self.edit_meta.is_some() {
                self.edit_meta = None;
                return;
            }
            if self.playlist_rename.is_some() {
                self.playlist_rename = None;
                return;
            }
            self.playlist_open = false;
            self.import_open = false;
            self.queue_open = false;
            self.eq_open = false;
            self.volume_popup = None;
            self.select_mode = false;
            self.selection.clear();
            self.batch_playlist_picker = false;
            self.confirm = None;
            if self.view == View::Playing {
                self.close_playing();
            } else if self.view == View::Settings || self.view == View::Stats {
                self.view = View::Library;
            }
        }
        if focused_text {
            return;
        }
        if h_play {
            self.toggle_play();
        }
        if h_forward {
            let step = if shift { 15.0 } else { 5.0 };
            self.pending_seek = Some(Duration::from_secs_f32((self.seek_secs + step).max(0.0)));
        }
        if h_backward {
            let step = if shift { 15.0 } else { 5.0 };
            self.pending_seek = Some(Duration::from_secs_f32((self.seek_secs - step).max(0.0)));
        }
        if h_vol_up {
            self.set_volume(self.volume + 0.05);
        }
        if h_vol_down {
            self.set_volume(self.volume - 0.05);
        }
        if h_next {
            self.request_skip(1);
        }
        if h_prev {
            self.request_skip(-1);
        }
        if h_queue {
            self.queue_open = !self.queue_open;
            self.queue_toggle_guard = true;
        }
    }

    // ------------------------------------------------------------ 导入 / 删除

    /// 导入文件或目录：复制进曲库（按专辑分文件夹）或登记为链接。
    /// 启动后台导入：复制 / MD5 / 嵌入 / 重扫全部在工作线程做，UI 只显示进度。
    /// 导入 Equalizer APO 预设：原生参数滤波链直接渲染（保真 Fc/Gain/Q），
    /// 十段滑块显示整条链在各段中心频率的真实响应近似；拖动滑块即退出原生渲染。
    fn apply_apo_file(&mut self, path: &std::path::Path) {
        let text = match crate::text::read_file(path) {
            Some(text) => text,
            None => {
                self.notify("无法读取 APO 预设文件");
                return;
            }
        };
        let Some(preset) = crate::apo::parse(&text) else {
            self.notify("APO 预设里没有可识别的滤波配置");
            return;
        };
        self.eq.gains = preset.gains;
        self.eq.preamp = preset.preamp.clamp(-12.0, 12.0);
        self.eq.apo_filters = preset.filters;
        self.eq.apo_active = true;
        self.eq.preset = Preset::Flat;
        self.eq.switch_to_eq();
        self.eq_tab_eq = true;
        self.push_eq();
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("APO");
        self.notify(format!("已导入 APO 预设：{name}"));
    }

    fn import_paths(&mut self, paths: &[PathBuf]) {
        // APO 音效预设文件（.apo，或能解析出滤波配置的 .txt）走音效导入，不入库。
        let mut music_paths = Vec::new();
        for path in paths {
            let ext = path
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "apo" {
                self.apply_apo_file(path);
            } else if ext == "txt"
                && crate::text::read_file(path)
                    .and_then(|text| crate::apo::parse(&text))
                    .is_some()
            {
                self.apply_apo_file(path);
            } else {
                music_paths.push(path.clone());
            }
        }
        if music_paths.is_empty() {
            return;
        }
        let paths = music_paths;
        if self.bg_library.is_some() {
            self.notify("正在处理上一批曲库任务，请稍候");
            return;
        }
        let dest = self.config.music_dir.clone();
        let mode = self.import_mode();
        let mut linked = self.store.linked.clone();
        let overrides = self.store.overrides.clone();
        let current_path = self
            .current
            .and_then(|index| self.tracks.get(index))
            .map(|track| track.path.clone());
        let paths = paths.to_vec();
        let (tx, rx) = channel();
        self.bg_library = Some(BgLibraryJob {
            label: "正在导入音乐".to_string(),
            rx,
        });
        std::thread::spawn(move || {
            let report = library::import(&paths, &dest, mode);
            tracing::info!(
                copied = report.copied,
                linked = report.linked,
                skipped = report.skipped,
                mode = mode.key(),
                "后台导入音乐"
            );
            // 链接模式：新链接先登记，扫描时才会把它们纳入曲库。
            if mode == ImportMode::Link {
                for path in &report.linked_paths {
                    if !linked.contains(path) {
                        linked.push(path.clone());
                    }
                }
            }
            crate::artifacts::set_library_root(&dest);
            let mut tracks = library::scan(&dest, &linked);
            library::apply_overrides(&mut tracks, &overrides);
            let _ = tx.send(BgLibraryResult::Import {
                report,
                mode,
                tracks,
                current_path,
            });
        });
    }

    /// 在 UI 线程落地导入结果（写 store、重映射曲库、提示用户）。
    fn finish_import(
        &mut self,
        report: library::ImportReport,
        mode: library::ImportMode,
        tracks: Vec<Track>,
        current_path: Option<PathBuf>,
    ) {
        if mode == ImportMode::Link {
            for path in &report.linked_paths {
                self.store.add_link(path);
            }
            if !report.linked_paths.is_empty() {
                self.store.save();
            }
        }
        self.apply_scanned_tracks(tracks, current_path);
        if mode == ImportMode::Link {
            if report.linked > 0 {
                let suffix = if report.skipped > 0 {
                    format!("，跳过 {} 个", report.skipped)
                } else {
                    String::new()
                };
                self.notify(format!(
                    "已链接 {} 首（不复制文件，封面与歌词存到应用内）{suffix}",
                    report.linked
                ));
            } else {
                self.notify("没有找到可导入的音频文件");
            }
            return;
        }
        if report.copied > 0 {
            let suffix = if report.skipped > 0 {
                format!("，跳过 {} 个", report.skipped)
            } else {
                String::new()
            };
            let embed_note = if report.embedded > 0 {
                format!("，其中 {} 首已嵌入歌词/封面", report.embedded)
            } else {
                String::new()
            };
            self.notify(format!(
                "已导入 {} 首（歌曲名-歌手，平铺到曲库）{embed_note}{suffix}",
                report.copied
            ));
        } else if report.skipped > 0 {
            self.notify(format!(
                "没有新文件（{} 个已存在或无法读取）",
                report.skipped
            ));
        } else {
            self.notify("没有找到可导入的音频文件");
        }
    }

    /// 打开音乐文件夹（资源管理器）
    fn open_music_folder(&mut self) {
        let dir = self.config.music_dir.clone();
        paths::ensure_music_dir(&dir);
        self.open_folder(&dir);
    }

    /// 用系统文件管理器打开任意目录（UI-125：关于页目录项动作按钮）。
    fn open_folder(&mut self, path: &std::path::Path) {
        if !path.exists() {
            self.notify("目录不存在");
            return;
        }
        match std::process::Command::new("explorer").arg(path).spawn() {
            Ok(_) => tracing::info!(dir = %path.display(), "打开文件夹"),
            Err(reason) => {
                tracing::warn!(error = %reason, "打开文件夹失败");
                self.notify(format!("无法打开文件夹：{reason}"));
            }
        }
    }

    /// 请求删除曲目（弹出确认）。
    fn request_delete(&mut self, indices: Vec<usize>) {
        if indices.is_empty() {
            return;
        }
        let from_playlist = match self.collection {
            Collection::Playlist(index) => Some(index),
            _ => None,
        };
        self.confirm = Some(Confirm::DeleteTracks {
            indices,
            from_playlist,
        });
    }

    /// 执行删除：列表内只从列表移除；曲库内直接永久删除音频文件，链接曲目只取消链接。
    fn perform_delete(&mut self, indices: Vec<usize>, from_playlist: Option<usize>) {
        let mut removed_paths: Vec<String> = Vec::new();
        let mut deleted = 0usize;
        let mut unlinked = 0usize;
        for index in indices {
            let Some(track) = self.tracks.get(index).cloned() else {
                continue;
            };
            let path = track.path.clone();
            let key = path.to_string_lossy().into_owned();
            removed_paths.push(key.clone());
            if from_playlist.is_some() {
                continue;
            }
            if track.linked {
                self.store.remove_link(&key);
                unlinked += 1;
            } else if path.is_file() {
                // 用户确认后直接删除源文件，不再移入 data/trash
                match std::fs::remove_file(&path) {
                    Ok(()) => deleted += 1,
                    Err(reason) => {
                        tracing::warn!(path = %path.display(), error = %reason, "删除音频文件失败");
                        continue;
                    }
                }
                // 歌词 / 封面资产一起清掉，避免残留（新布局 + 历史资产目录）
                let _ = std::fs::remove_file(path.with_extension("lrc"));
                crate::cache_store::remove_track(&path);
                let _ = std::fs::remove_dir_all(crate::artifacts::dir(&path));
            }
        }
        if let Some(list) = from_playlist {
            self.store.remove_from_playlist(list, &removed_paths);
        }
        self.store.save();
        self.selection.clear();
        self.select_mode = false;
        self.invalidate_queue();
        if let Some(current) = self.current
            && self
                .tracks
                .get(current)
                .map(|track| removed_paths.contains(&track.path.to_string_lossy().into_owned()))
                .unwrap_or(false)
        {
            if let Some(engine) = self.audio.as_mut() {
                engine.stop();
            }
            self.current = None;
            self.was_empty = true;
        }
        self.rescan();
        let mut note = String::new();
        if deleted > 0 {
            note.push_str(&format!("已永久删除 {deleted} 首"));
        }
        if unlinked > 0 {
            note.push_str(&format!("已取消链接 {unlinked} 首"));
        }
        if from_playlist.is_some() {
            note.push_str(&format!("已从歌单移除 {} 首", removed_paths.len()));
        }
        if note.is_empty() {
            note.push_str("已处理");
        }
        self.notify(note);
    }

    /// 批量删除歌单（按下标降序删，避免索引塌陷）。
    fn delete_playlists(&mut self, indices: &[usize]) {
        if indices.is_empty() {
            return;
        }
        let mut sorted = indices.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let current = match self.collection {
            Collection::Playlist(index) => Some(index),
            _ => None,
        };
        for &index in sorted.iter().rev() {
            let _ = self.store.delete_playlist(index);
        }
        self.store.save();
        if let Some(index) = current {
            if sorted.contains(&index) {
                self.collection = Collection::All;
            } else {
                let shift = sorted.iter().filter(|&&removed| removed < index).count();
                self.collection = Collection::Playlist(index - shift);
            }
        }
        self.rebuild_visible();
        self.notify(format!("已删除 {} 个歌单", sorted.len()));
    }

    fn delete_playlist(&mut self, index: usize) {
        if let Some(removed) = self.store.delete_playlist(index) {
            self.store.save();
            tracing::info!(name = %removed.name, "删除收藏歌单");
            if self.collection == Collection::Playlist(index) {
                self.set_collection(Collection::All);
            } else if let Collection::Playlist(current) = self.collection
                && current > index
            {
                self.collection = Collection::Playlist(current - 1);
            }
            self.notify(format!("已删除歌单「{}」", removed.name));
        }
    }

    // ------------------------------------------------------------ 歌词样式设置

    fn open_lyric_settings(&mut self) {
        self.lyric_settings_open = true;
        self.lyric_settings_guard = true;
    }

    /// 右键位置是否落在已打开的浮层内；浮层自身右键菜单优先于歌词菜单。
    fn pointer_in_overlay(&self, pos: Pos2) -> bool {
        in_overlay_rects(
            pos,
            [
                self.queue_rect,
                self.eq_rect,
                self.lyric_settings_rect,
                self.lyric_ctx_menu_rect,
                self.lyric_offset_rect,
                self.match_source_rect,
                self.match_picker.as_ref().and_then(|picker| picker.rect),
            ],
        )
    }

    /// 整库匹配「选择匹配源」弹窗：列出可选来源，点一个即开始整库匹配。
    fn draw_match_source_picker(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 320.0_f32.min(screen.width() - 48.0).max(280.0);
        let mut close = false;
        let mut chosen: Option<online::Source> = None;
        let initial = screen.center() - vec2(width / 2.0, 150.0);

        let area = egui::Area::new(Id::unique("match_source_picker"))
            .order(egui::Order::Foreground)
            .default_pos(initial)
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 12],
                        blur: 28,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::heading("选择匹配源", 17.0, p.text));
                            ui.add_space(ui.available_width().max(0.0) - 28.0);
                            let close_rect = Rect::from_center_size(
                                ui.cursor().min + vec2(14.0, 13.0),
                                Vec2::splat(26.0),
                            );
                            let response = ui
                                .interact(close_rect, Id::unique("match_src_close"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("关闭");
                            if response.hovered() {
                                ui.painter().rect_filled(
                                    close_rect,
                                    theme::RADIUS_SM,
                                    p.hover_wash(),
                                );
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(close_rect.center(), Vec2::splat(13.0)),
                                Icon::Close,
                                if response.hovered() {
                                    p.text
                                } else {
                                    p.text_muted
                                },
                            );
                            if response.clicked() {
                                close = true;
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(theme::rich(
                            "整库匹配会跳过已配好封面与歌词的曲目",
                            10.8,
                            p.text_dim,
                        ));
                        ui.add_space(10.0);
                        for source in [
                            online::Source::QQMusic,
                            online::Source::Netease,
                            online::Source::Kugou,
                            online::Source::ITunes,
                            online::Source::Kuwo,
                            online::Source::Lrclib,
                        ] {
                            let (rect, response) = ui.allocate_exact_size(
                                vec2(ui.available_width().max(180.0), 32.0),
                                Sense::click(),
                            );
                            let bg = if response.hovered() {
                                p.card_hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, theme::RADIUS_SM, bg);
                            theme::text_in(
                                ui.painter(),
                                ui,
                                rect,
                                source.label(),
                                12.0,
                                if response.hovered() { accent } else { p.text },
                            );
                            if response.clicked() {
                                chosen = Some(source);
                            }
                        }
                    });
            });
        self.match_source_rect = Some(area.response.rect);
        let _ = area;
        if let Some(source) = chosen {
            self.match_source_picker = false;
            self.match_source_rect = None;
            self.start_library_match(source);
        } else if close {
            self.match_source_picker = false;
            self.match_source_rect = None;
        }
    }

    /// 歌词偏移小窗：从播放页右键菜单打开，可拖动，实时写入配置。
    /// 与设置页原来的滑块完全一致（含归零），点窗体外由上层统一关闭。
    fn draw_lyric_offset(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 360.0_f32.min(screen.width() - 48.0).max(300.0);
        let mut close = false;
        let initial = screen.center() - vec2(width / 2.0, 66.0);

        let area = egui::Area::new(Id::unique("lyric_offset"))
            .order(egui::Order::Foreground)
            .default_pos(initial)
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 12],
                        blur: 28,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(width - 32.0);
                        // 标题栏（整块可拖动）+ 关闭按钮
                        ui.horizontal(|ui| {
                            ui.label(theme::heading("歌词偏移", 17.0, p.text));
                            ui.add_space(ui.available_width().max(0.0) - 28.0);
                            let close_rect = Rect::from_center_size(
                                ui.cursor().min + vec2(14.0, 13.0),
                                Vec2::splat(26.0),
                            );
                            let response = ui
                                .interact(
                                    close_rect,
                                    Id::unique("lyric_offset_close"),
                                    Sense::click(),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("关闭");
                            if response.hovered() {
                                ui.painter().rect_filled(
                                    close_rect,
                                    theme::RADIUS_SM,
                                    p.hover_wash(),
                                );
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(close_rect.center(), Vec2::splat(13.0)),
                                Icon::Close,
                                if response.hovered() {
                                    p.text
                                } else {
                                    p.text_muted
                                },
                            );
                            if response.clicked() {
                                close = true;
                            }
                        });
                        ui.add_space(2.0);
                        ui.label(theme::rich(
                            "这里的偏移只作用于当前曲目，改完立即保存，不影响其它歌曲",
                            10.8,
                            p.text_dim,
                        ));
                        ui.add_space(10.0);
                        let mut offset = self.active_lyric_offset();
                        let slider_w = (ui.available_width() - 118.0).clamp(120.0, 220.0);
                        ui.horizontal(|ui| {
                            if let Some(value) = widgets::slider_row(
                                ui, offset, -10.0, 10.0, slider_w, p, accent, true,
                            ) {
                                offset = value;
                                self.set_active_lyric_offset(value);
                            }
                            ui.add_space(6.0);
                            ui.label(theme::rich(
                                format!("{:+.1} 秒", offset),
                                11.2,
                                p.text_muted,
                            ));
                            ui.add_space(6.0);
                            if widgets::button(ui, "归零", widgets::ButtonKind::Ghost, p, accent)
                            {
                                self.set_active_lyric_offset(0.0);
                            }
                        });
                    });
            });
        self.lyric_offset_rect = Some(area.response.rect);
        let _ = area;
        if close {
            self.lyric_offset_open = false;
            self.lyric_offset_rect = None;
        }
    }

    /// 自定义背景图（UI-124）：路径变化时才重载纹理，按配置透明度覆盖在纯色背景之上。
    fn draw_custom_background(&mut self, ui: &mut egui::Ui, full: Rect, p: Palette) {
        let path = self.config.background_image.trim().to_string();
        if path.is_empty() {
            self.background_tex = None;
            return;
        }
        let need_reload = self
            .background_tex
            .as_ref()
            .map(|(cached, _)| cached != &path)
            .unwrap_or(true);
        if need_reload {
            let tex = crate::cover::load_background(ui.ctx(), std::path::Path::new(&path));
            self.background_tex = tex.map(|t| (path.clone(), t));
        }
        if let Some((_, tex)) = &self.background_tex {
            let alpha = (self.config.background_opacity.clamp(0.0, 1.0) * 255.0) as u8;
            egui::Image::new(tex)
                .fit_to_exact_size(full.size())
                .tint(theme::with_alpha(Color32::WHITE, alpha))
                .paint_at(ui, full);
        }
        // 背景图之上再压一层极淡的主题底色，保证浅色/深色主题文字对比度一致。
        ui.painter()
            .rect_filled(full, 0.0, theme::with_alpha(p.bg, 40));
    }

    /// 音量浮层（UI-123）：点击播放条音量图标弹出，竖向 / 横向滑块 + 静音 + 数值。
    /// 靠近屏幕边缘时智能翻转（UI-124），点浮层外关闭。
    fn draw_volume_popup(&mut self, ctx: &egui::Context) {
        let Some(anchor) = self.volume_popup else {
            self.volume_popup_rect = None;
            return;
        };
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let popup_w = 236.0_f32;
        let popup_h = 96.0_f32;
        // 弹窗智能翻转：优先在锚点上方居中，贴近边缘则翻到内侧。
        let x =
            (anchor.x - popup_w / 2.0).clamp(screen.left() + 6.0, screen.right() - popup_w - 6.0);
        let y = if anchor.y - popup_h - 12.0 > screen.top() + 6.0 {
            anchor.y - popup_h - 12.0
        } else {
            (anchor.y + 16.0).min(screen.bottom() - popup_h - 6.0)
        };
        let area = egui::Area::new(Id::unique("volume_popup"))
            .order(egui::Order::Foreground)
            .current_pos(pos2(x, y))
            .show(ctx, |ui| {
                ui.set_width(popup_w);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 24,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(theme::bold_text("音量", 12.5, p.text));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mute_icon = if self.is_muted() {
                                    Icon::Mute
                                } else {
                                    Icon::Volume
                                };
                                if widgets::icon_button(
                                    ui,
                                    mute_icon,
                                    26.0,
                                    14.0,
                                    accent,
                                    p.card_hover,
                                    if self.is_muted() {
                                        "取消静音"
                                    } else {
                                        "静音"
                                    },
                                ) {
                                    self.toggle_mute();
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let value = self.volume;
                        let slider_rect = ui
                            .allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover())
                            .0;
                        if let Some(v) = widgets::slider_at(
                            ui,
                            Id::unique("vol_popup_slider"),
                            slider_rect,
                            value,
                            0.0,
                            1.0,
                            p,
                            accent,
                            false,
                        ) {
                            self.set_volume(v);
                        }
                        ui.label(theme::rich(
                            format!("{}%", (self.volume * 100.0).round() as i32),
                            10.8,
                            p.text_dim,
                        ));
                    });
            });
        self.volume_popup_rect = Some(area.response.rect);
    }

    /// 播放页歌词右键小菜单：选「曲目匹配」/「播放页/歌词设置」/「歌词偏移」。
    /// 位置跟随右键点，点菜单外或选中任一项即关闭。
    fn draw_lyric_ctx_menu(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.lyric_ctx_menu else {
            self.lyric_ctx_menu_rect = None;
            return;
        };
        let p = self.p();
        let screen = ctx.viewport_rect();
        let menu_w = 176.0_f32;
        // 菜单向右下展开；贴近屏幕右/下边缘时翻到内侧，避免超出视口。
        let x = if pos.x + menu_w + 8.0 > screen.right() {
            (pos.x - menu_w - 8.0).max(screen.left() + 4.0)
        } else {
            pos.x
        };
        let estimated_h = 132.0_f32;
        let y = if pos.y + estimated_h + 8.0 > screen.bottom() {
            (pos.y - estimated_h - 8.0).max(screen.top() + 4.0)
        } else {
            pos.y
        };

        let mut open_match = false;
        let mut open_settings = false;
        let mut open_offset = false;
        let area = egui::Area::new(Id::unique("lyric_ctx_menu"))
            .order(egui::Order::Foreground)
            .current_pos(pos2(x, y))
            .show(ctx, |ui| {
                ui.set_width(menu_w);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 24,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        let item = |ui: &mut egui::Ui, label: &str, icon| {
                            let (rect, response) = ui.allocate_exact_size(
                                vec2(ui.available_width().max(120.0), 34.0),
                                Sense::click(),
                            );
                            if response.hovered() {
                                ui.painter()
                                    .rect_filled(rect, theme::RADIUS_SM, p.hover_wash());
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(
                                    pos2(rect.left() + 18.0, rect.center().y),
                                    Vec2::splat(15.0),
                                ),
                                icon,
                                p.text,
                            );
                            theme::text_in(
                                ui.painter(),
                                ui,
                                Rect::from_min_size(
                                    pos2(rect.left() + 34.0, rect.top()),
                                    vec2(rect.width() - 38.0, rect.height()),
                                ),
                                label,
                                12.5,
                                p.text,
                            );
                            response.clicked()
                        };
                        if item(ui, "曲目匹配", Icon::Search) {
                            open_match = true;
                        }
                        if item(ui, "播放页/歌词设置", Icon::MusicNote) {
                            open_settings = true;
                        }
                        if item(ui, "歌词偏移", Icon::Clock) {
                            open_offset = true;
                        }
                    });
            });
        self.lyric_ctx_menu_rect = Some(area.response.rect);

        if open_match {
            self.lyric_ctx_menu = None;
            self.lyric_ctx_menu_rect = None;
            if let Some(index) = self.current {
                self.open_match_picker(index);
            }
        } else if open_settings {
            self.lyric_ctx_menu = None;
            self.lyric_ctx_menu_rect = None;
            self.open_lyric_settings();
        } else if open_offset {
            self.lyric_ctx_menu = None;
            self.lyric_ctx_menu_rect = None;
            self.lyric_offset_open = true;
            self.lyric_offset_guard = true;
        }
    }

    /// 曲目「更多」浮层菜单（首页大家都在听 / 独立搜索页共用），
    /// 内容与列表右键菜单完全一致（复用 `track_menu_items` + `apply_track_menu_action`）。
    fn draw_track_more_menu(&mut self, ctx: &egui::Context) {
        let Some((index, pos)) = self.track_more_menu else {
            self.track_more_menu_rect = None;
            return;
        };
        let p = self.p();
        let screen = ctx.viewport_rect();
        let menu_w = 190.0_f32;
        let estimated_h = 340.0_f32;
        // 贴近视口右/下边缘时翻到内侧弹出。
        let x = if pos.x + menu_w + 8.0 > screen.right() {
            (pos.x - menu_w - 8.0).max(screen.left() + 4.0)
        } else {
            pos.x
        };
        let y = if pos.y + estimated_h + 8.0 > screen.bottom() {
            (pos.y - estimated_h + 8.0).max(screen.top() + 4.0)
        } else {
            pos.y
        };
        let mut picked: Option<TrackMenuAction> = None;
        let area = egui::Area::new(Id::unique("track_more_menu"))
            .order(egui::Order::Foreground)
            .current_pos(pos2(x, y))
            .show(ctx, |ui| {
                ui.set_width(menu_w);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 10],
                        blur: 24,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        picked = self.track_menu_items(ui, index, p);
                    });
            });
        self.track_more_menu_rect = Some(area.response.rect);
        if let Some(action) = picked {
            self.track_more_menu = None;
            self.track_more_menu_rect = None;
            self.apply_track_menu_action(index, action);
        }
    }

    // ------------------------------------------------------------ 绘制工具

    /// 画封面：有纹理用纹理（带圆角），无封面用首字渐变占位。
    fn draw_cover(&mut self, ui: &egui::Ui, rect: Rect, index: usize, radius: u8) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let path = track.path.clone();
        let bytes = track.cover_bytes.as_deref();
        // 高分屏按物理像素选档：小图标只解 60 档，播放页大封面才解 640 档。
        let max_side = rect.width().max(rect.height()) * ui.pixels_per_point();
        let texture = self.covers.get_or_load(ui.ctx(), &path, bytes, max_side);
        // 专辑封面设置开启「列表封面联动」后，小封面也按同一圆角百分比绘制。
        let radius = if self.config.album_art.sync_list_covers {
            let short = rect.width().min(rect.height());
            (short * self.config.album_art.corner_radius_pct.clamp(0.0, 100.0) / 200.0)
                .clamp(0.0, short * 0.5)
        } else {
            radius as f32
        };
        match texture {
            Some(texture) => {
                egui::Image::new(&texture)
                    .corner_radius(radius as f32)
                    .sense(Sense::empty())
                    .paint_at(ui, rect);
            }
            None => {
                let title = self.track_title(index);
                let base = theme::cover_color(&title, self.accent);
                let shade = theme::mix(base, Color32::from_rgb(12, 14, 18), 0.35);
                // 渐变必须贴合圆角轮廓：先前用直角网格铺满会盖掉圆角底，
                // 让无封面占位图变成方块，与有封面的圆角不一致（搜索/播放/所有列表统一修复）。
                theme::vertical_gradient_rounded(ui.painter(), rect, radius as f32, base, shade);
                let initial = title.chars().next().unwrap_or('♪').to_string();
                let size = (rect.width() * 0.34).clamp(13.0, 92.0);
                theme::text_center(
                    ui.painter(),
                    ui,
                    rect,
                    &initial,
                    size,
                    theme::with_alpha(Color32::WHITE, 220),
                );
            }
        }
    }

    /// 播放中的小均衡器（四根跳动竖条）
    fn draw_equalizer(&self, ui: &egui::Ui, center: egui::Pos2, width: f32) {
        let accent = self.accent();
        let t = self.clock;
        let bar_w = (width / 7.0).max(1.8);
        for i in 0..4 {
            let phase = t * (4.2 + i as f32 * 1.5) + i as f32 * 1.9;
            let amp = 0.32 + 0.68 * (phase.sin() * 0.5 + 0.5);
            let h = (width * 0.9 * amp).max(2.5);
            let x = center.x - width * 0.5 + i as f32 * (bar_w * 1.9);
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(x, center.y + width * 0.45 - h), vec2(bar_w, h)),
                bar_w / 2.0,
                accent,
            );
        }
    }

    /// 右下角整库匹配进度浮窗：像 toast 一样贴着播放条上方，显示整个进度条与统计。
    fn draw_batch_progress(&mut self, ctx: &egui::Context) {
        let Some(state) = self.online.as_ref() else {
            return;
        };
        let Some(batch) = state.batch.as_ref() else {
            return;
        };
        let label = batch.label.clone();
        let total = batch.total;
        let done = batch.done;
        let ok = batch.ok;
        let fail = batch.fail;
        let p = self.p();
        let accent = self.accent();
        let ratio = if total == 0 {
            0.0
        } else {
            done as f32 / total as f32
        };

        egui::Area::new(Id::unique("batch_progress"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-26.0, -(PLAYER_H + 28.0)))
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                egui::Frame::new()
                    .fill(p.card_active)
                    .corner_radius(theme::RADIUS_CTRL)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 110 } else { 36 }),
                    })
                    .inner_margin(egui::Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
                                Icon::Search,
                                accent,
                            );
                            ui.add_space(4.0);
                            ui.label(theme::heading(&label, 12.2, p.text));
                            ui.add_space(ui.available_width().max(0.0) - 44.0);
                            if widgets::button(ui, "中止", widgets::ButtonKind::Ghost, p, accent)
                            {
                                self.cancel_batch();
                            }
                        });
                        ui.add_space(6.0);
                        ui.label(theme::rich(
                            format!("{done} / {total}　成功 {ok}　失败 {fail}"),
                            11.0,
                            p.text_muted,
                        ));
                        ui.add_space(6.0);
                        let (bar, _) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(160.0), 6.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(bar, 3.0, p.track);
                        ui.painter().rect_filled(
                            Rect::from_min_size(bar.min, vec2(bar.width() * ratio, bar.height())),
                            3.0,
                            accent,
                        );
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(150));
    }

    /// 扫描 / 导入后台任务的进度提示（无精确百分比，显示旋转指示 + 文案）。
    fn draw_library_job_progress(&mut self, ctx: &egui::Context) {
        let Some(job) = self.bg_library.as_ref() else {
            return;
        };
        let label = job.label.clone();
        let p = self.p();
        let accent = self.accent();
        let pulse = (self.clock * 3.0).sin() * 0.5 + 0.5;
        egui::Area::new(Id::unique("library_job_progress"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-26.0, -(PLAYER_H + 92.0)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(300.0);
                egui::Frame::new()
                    .fill(p.card_active)
                    .corner_radius(theme::RADIUS_CTRL)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .inner_margin(egui::Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let center = ui
                                .allocate_exact_size(Vec2::splat(16.0), Sense::hover())
                                .0
                                .center();
                            let color = theme::with_alpha(accent, (120.0 + 135.0 * pulse) as u8);
                            ui.painter().circle_filled(center, 5.0 + 2.0 * pulse, color);
                            ui.add_space(4.0);
                            ui.label(theme::heading(&label, 12.2, p.text));
                        });
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(90));
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some(toast) = &self.toast else {
            return;
        };
        if toast.at.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        let text = toast.text.clone();
        let p = self.p();
        let accent = self.accent();
        egui::Area::new(Id::unique("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-26.0, -(PLAYER_H + 28.0)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_max_width(380.0);
                egui::Frame::new()
                    .fill(p.card_active)
                    .corner_radius(theme::RADIUS_CTRL)
                    .inner_margin(egui::Margin::symmetric(14, 11))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
                                Icon::Info,
                                accent,
                            );
                            ui.add_space(4.0);
                            ui.label(theme::rich(text, 12.4, p.text));
                        });
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    /// 破坏性操作的确认框
    fn draw_confirm(&mut self, ctx: &egui::Context) {
        let Some(confirm) = self.confirm.clone() else {
            return;
        };
        let p = self.p();
        let accent = self.accent();
        let (title, detail, count, unit) = match &confirm {
            Confirm::DeleteTracks {
                indices,
                from_playlist,
            } => {
                if from_playlist.is_some() {
                    (
                        "从歌单移除".to_string(),
                        "只从当前歌单里移除，音频文件不受影响。".to_string(),
                        indices.len(),
                        "首",
                    )
                } else {
                    (
                        "从曲库移除".to_string(),
                        "音频文件会被永久删除，无法恢复；链接曲目只取消链接。".to_string(),
                        indices.len(),
                        "首",
                    )
                }
            }
            Confirm::DeletePlaylist(index) => (
                "删除歌单".to_string(),
                self.store
                    .playlists
                    .get(*index)
                    .map(|list| format!("「{}」会被删除，歌单里的歌曲不会动。", list.name))
                    .unwrap_or_default(),
                1,
                "个",
            ),
            Confirm::DeletePlaylists(indices) => (
                "批量删除歌单".to_string(),
                "选中的歌单会被删除，歌单里的歌曲不会动。".to_string(),
                indices.len(),
                "个",
            ),
        };
        let mut action: Option<bool> = None;
        egui::Area::new(Id::unique("confirm"))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.painter().rect_filled(
                    ui.ctx().viewport_rect(),
                    0.0,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 90),
                );
                egui::Frame::new()
                    .fill(p.content)
                    .corner_radius(theme::RADIUS_CARD)
                    .inner_margin(egui::Margin::same(22))
                    .stroke(egui::Stroke::new(1.0, p.hairline))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        ui.label(theme::bold_text(title, 15.0, p.text));
                        ui.add_space(6.0);
                        ui.label(theme::rich(
                            format!("{detail}（{count} {unit}）"),
                            11.5,
                            p.text_muted,
                        ));
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if crate::widgets::button(
                                ui,
                                "取消",
                                crate::widgets::ButtonKind::Secondary,
                                p,
                                accent,
                            ) {
                                action = Some(false);
                            }
                            ui.add_space(6.0);
                            if crate::widgets::button(
                                ui,
                                "确认执行",
                                crate::widgets::ButtonKind::Primary,
                                p,
                                accent,
                            ) {
                                action = Some(true);
                            }
                        });
                    });
            });
        match action {
            Some(true) => {
                self.confirm = None;
                match confirm {
                    Confirm::DeleteTracks {
                        indices,
                        from_playlist,
                    } => self.perform_delete(indices, from_playlist),
                    Confirm::DeletePlaylist(index) => self.delete_playlist(index),
                    Confirm::DeletePlaylists(indices) => {
                        self.delete_playlists(&indices);
                        self.playlist_batch = false;
                        self.playlist_selection.clear();
                    }
                }
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }

    // ------------------------------------------------------------ 顶层布局

    /// 冷启动首扫期间的骨架屏：标题占位 + 若干灰色行，配一个呼吸的「扫描中」指示。
    /// 首扫一般很快，骨架只需传达「正在准备」而非精确进度。
    fn draw_startup_skeleton(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);
        let pulse = (self.clock * 3.0).sin() * 0.5 + 0.5;

        ui.horizontal(|ui| {
            let center = ui
                .allocate_exact_size(Vec2::splat(22.0), Sense::hover())
                .0
                .center();
            ui.painter().circle_filled(
                center,
                5.0 + 2.0 * pulse,
                theme::with_alpha(accent, (120.0 + 135.0 * pulse) as u8),
            );
            ui.add_space(4.0);
            ui.label(theme::heading("正在扫描曲库…", 22.0, p.text));
        });
        ui.add_space(10.0);
        ui.label(theme::rich(
            "首次扫描需要解析每首歌的标签与封面，请稍候",
            11.5,
            p.text_muted,
        ));
        ui.add_space(22.0);

        let row_h = 52.0;
        let row_count = ((ui.available_height() - 20.0) / row_h).floor().max(1.0) as usize;
        for i in 0..row_count {
            let alpha_scale = 1.0 - (i as f32 * 0.06).clamp(0.0, 0.5);
            let color = theme::with_alpha(
                p.divider,
                ((if self.dark() { 70 } else { 40 }) as f32 * alpha_scale) as u8,
            );
            let (rect, _) = ui.allocate_exact_size(vec2(width, row_h - 6.0), Sense::hover());
            ui.painter().rect_filled(rect, theme::RADIUS_CTRL, color);
            // 左侧封面方块占位
            let cover = Rect::from_min_size(rect.min, vec2(row_h - 12.0, row_h - 12.0));
            ui.painter().rect_filled(
                cover,
                theme::RADIUS_SM as u8,
                theme::with_alpha(p.divider, (if self.dark() { 40 } else { 22 }) as u8),
            );
        }
    }

    fn draw_body(&mut self, ui: &mut egui::Ui, body: Rect) {
        let p = self.p();
        let nav_w = self.nav_width();
        let content_h = (body.height() - PLAYER_H - GAP * 2.0).max(140.0);

        let nav_rect =
            Rect::from_min_size(pos2(body.left() + GAP, body.top()), vec2(nav_w, content_h));
        let main_rect = Rect::from_min_max(
            pos2(nav_rect.right() + GAP * 0.6, body.top()),
            pos2(body.right() - GAP, body.top() + content_h),
        );

        // 内容卡片：只用极淡的一层柔光和导航/播放条区分，浅色下几乎看不见边框，
        // 避免白天出现一条突兀的深灰投影线。
        theme::soft_shadow(
            ui.painter(),
            main_rect,
            theme::RADIUS_CARD as u8,
            if self.dark() { 10.0 } else { 6.0 },
            theme::with_alpha(p.shadow, if self.dark() { 60 } else { 12 }),
        );
        ui.painter()
            .rect_filled(main_rect, theme::RADIUS_CARD, p.content);
        if !self.dark() {
            ui.painter().rect_stroke(
                main_rect,
                theme::RADIUS_CARD,
                egui::Stroke::new(1.0, theme::with_alpha(p.shadow, 7)),
                egui::StrokeKind::Inside,
            );
        }

        // 每个子 Ui 都必须有独立的 id_salt：UiBuilder::new() 默认盐是同一个 "child"，
        // 多个作用域会共用 scope_id，自动控件 ID 与 ScrollArea 持久 ID 会在同一帧撞车，
        // egui 会直接在界面上画红色 "First/Second use of ... ID" 调试框。
        let _ = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("scope_nav")
                .max_rect(nav_rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| self.draw_nav(ui),
        );

        let inner = Rect::from_min_max(
            pos2(main_rect.left() + 26.0, main_rect.top() + 20.0),
            pos2(main_rect.right() - 26.0, main_rect.bottom() - 16.0),
        );
        let view_opacity = theme::ease_in_out(self.view_fade.clamp(0.0, 1.0));
        // 页面切换：淡入的同时做轻微水平滑入，强化转场感（UI-120）。
        // 只变换视觉、不变换输入，避免动画期间点击坐标错位。
        let slide = (1.0 - view_opacity) * 12.0;
        let transform = egui::emath::TSTransform::from_translation(vec2(slide, 0.0));
        let _ = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("scope_main")
                .max_rect(inner)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_opacity(view_opacity);
                ui.with_visual_transform(transform, |ui| {
                    if self.startup_scanning {
                        // 冷启动首扫：先用骨架屏占位，扫描完成自动切回真实曲库。
                        self.draw_startup_skeleton(ui);
                        return;
                    }
                    match self.body_view() {
                        View::Home => self.draw_home(ui),
                        View::Library => self.draw_library(ui),
                        View::Settings => self.draw_settings(ui),
                        View::Stats => self.draw_stats(ui),
                        View::Detail => self.draw_detail(ui),
                        View::Search => self.draw_search_page(ui),
                        View::Recommend => self.draw_recommend_page(ui),
                        View::Playing => {}
                    }
                });
            },
        );

        // 浮动播放条
        let bar = Rect::from_min_size(
            pos2(body.left() + GAP, body.bottom() - GAP - PLAYER_H),
            vec2(body.width() - GAP * 2.0, PLAYER_H),
        );
        self.player_rect = bar;
        let _ = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("scope_player_bar")
                .max_rect(bar)
                .layout(Layout::top_down(Align::Min)),
            |ui| self.draw_player(ui),
        );
    }
}

impl eframe::App for MusicApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // 正常关闭时把进度写到最后一刻，而不是停留在上一次 5 秒快照
        self.persist_position();
        // 结算本次收听：退出前的播放也算进 30 天热度统计。
        self.settle_listen();
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 先处理上一帧收集的跳转，避免在 draw_* 遍历过程中改动 visible / grid。
        self.flush_pending_detail();
        // 设置开启时才按窗口尺寸决定 UI 缩放，关闭则保持固定字号
        theme::apply_viewport_scale(ctx, self.config.scale_with_window);
        // 全局样式只在强调色 / 明暗调色板变化时重建；稳态播放每帧跳过，
        // 省掉整套 Visuals 分配与两次样式锁写入（主题过渡期间仍逐帧更新）。
        let palette = self.p();
        let key = (self.accent, palette);
        if self.style_key != Some(key) {
            self.style_key = Some(key);
            theme::apply_global_style(ctx, self.accent, palette);
        }
        let now = Instant::now();
        let dt = now
            .duration_since(self.last_frame)
            .as_secs_f32()
            .clamp(0.0, 0.12);
        self.last_frame = now;

        // 拖拽文件到窗口 = 导入音乐
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect()
        });
        if !dropped.is_empty() {
            self.import_paths(&dropped);
        }

        self.handle_keys(ctx);
        self.tick(dt);

        // 动画 / 播放时保持高频重绘；静止时降频省电
        let theme_target = if self.dark() { 1.0 } else { 0.0 };
        // 滚动是平滑动画，需要连续帧把剩余位移走完，否则滚轮只挪动 1~2px
        let wheel_event = ctx.input(|i| {
            i.events
                .iter()
                .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
        });
        if wheel_event {
            self.wheel_until = Instant::now() + Duration::from_millis(800);
        }
        let scrolling = ctx.input(|i| i.is_scrolling()) || Instant::now() < self.wheel_until;
        let repaint = if self.playing()
            || self.bg_library.is_some()
            || self.zoom != self.zoom_target
            || self.aurora_progress < 1.0
            || self.pause_pending
            || (self.fade_gain - self.fade_target).abs() > 0.001
            || self.view_fade < 1.0
            || self
                .match_picker
                .as_ref()
                .is_some_and(|picker| picker.anim < 1.0)
            || scrolling
        {
            Duration::from_millis(16)
        } else if self.aurora > 0.01 || (self.theme_blend - theme_target).abs() > 0.01 {
            Duration::from_millis(60)
        } else {
            Duration::from_millis(320)
        };
        ctx.request_repaint_after(repaint);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = self.p();
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, p.bg);
        // 自定义背景图（UI-124）：按配置透明度覆盖，弱化后不干扰内容可读性。
        self.draw_custom_background(ui, full, p);

        let body = Rect::from_min_max(pos2(full.left(), full.top() + TITLEBAR_H), full.max);
        // 播放页完全展开且不透明时，主页被整块遮挡：跳过整页绘制与控件注册，
        // 省掉曲库列表、侧栏、播放条的逐帧开销。动画期间仍照常绘制，
        // 收起第一帧主页立即就位，不会露空背景或闪一下。
        // 注意保留 player_rect 的更新——它是封面飞行与缩放入场的几何锚点。
        let occluded = self.view == View::Playing && self.zoom >= 0.999;
        if occluded {
            self.player_rect = Rect::from_min_size(
                pos2(body.left() + GAP, body.bottom() - GAP - PLAYER_H),
                vec2(body.width() - GAP * 2.0, PLAYER_H),
            );
        } else {
            self.draw_body(ui, body);
        }
        if self.view == View::Playing || self.zoom > 0.0 {
            // 透明挡板让动画期间的主页控件不可点击；播放页控件在其后绘制，仍优先拿到交互。
            let _ = ui.interact(full, Id::unique("playing_overlay_shield"), Sense::click());
            // 播放页铺满整窗（含标题栏区域），标题栏最后叠加，保证拖拽与按钮在上层
            self.draw_playing(ui, full);
            // 底栏只在这里绘制一次：中段/右段复用主页播放条的实现，
            // 不会与主页播放条叠绘出两套按钮、进度条与音量滑杆。
            self.draw_playing_bar(ui, full);
        }
        self.draw_titlebar(ui, full);
        if self.edit_meta.is_some() {
            self.draw_meta_edit(&ctx);
        }
        if self.playlist_rename.is_some() {
            self.draw_playlist_rename(&ctx);
        }

        if self.queue_open {
            // 浮层打开时，点浮层以外的任何地方都收起它；队列图标自己的点击放行
            let clicked_outside = !self.queue_toggle_guard
                && ctx.input(|i| {
                    if !i.pointer.primary_clicked() {
                        return false;
                    }
                    match (i.pointer.interact_pos(), self.queue_rect) {
                        (Some(pos), Some(rect)) => !rect.contains(pos),
                        _ => false,
                    }
                });
            if clicked_outside {
                self.queue_open = false;
                self.queue_rect = None;
            } else {
                self.draw_queue_popup(&ctx);
            }
        } else {
            self.queue_rect = None;
            ctx.animate_bool_with_time(Id::unique("queue_popup_anim"), false, 0.16);
        }
        self.queue_toggle_guard = false;

        if self.eq_open {
            let clicked_outside = !self.eq_toggle_guard
                && ctx.input(|i| {
                    if !i.pointer.primary_clicked() {
                        return false;
                    }
                    match (i.pointer.interact_pos(), self.eq_rect) {
                        (Some(pos), Some(rect)) => !rect.contains(pos),
                        _ => false,
                    }
                });
            if clicked_outside {
                self.eq_open = false;
                self.eq_rect = None;
            } else {
                self.draw_eq_popup(&ctx);
            }
        } else {
            self.eq_rect = None;
            ctx.animate_bool_with_time(Id::unique("eq_popup_anim"), false, 0.16);
        }
        self.eq_toggle_guard = false;

        // 歌词右键小菜单：点菜单外即关闭（右键打开当帧不是 primary 点击，不会误关）。
        if self.lyric_ctx_menu.is_some() {
            let clicked_outside = ctx.input(|i| {
                if !i.pointer.primary_clicked() {
                    return false;
                }
                match (i.pointer.interact_pos(), self.lyric_ctx_menu_rect) {
                    (Some(pos), Some(rect)) => !rect.contains(pos),
                    _ => false,
                }
            });
            if clicked_outside {
                self.lyric_ctx_menu = None;
                self.lyric_ctx_menu_rect = None;
            } else {
                self.draw_lyric_ctx_menu(&ctx);
            }
        } else {
            self.lyric_ctx_menu_rect = None;
        }

        // 曲目「更多」浮层：点浮层外关闭（打开当帧不是 primary 点击，不会误关）。
        if self.track_more_menu.is_some() {
            let clicked_outside = ctx.input(|i| {
                if !i.pointer.primary_clicked() {
                    return false;
                }
                match (i.pointer.interact_pos(), self.track_more_menu_rect) {
                    (Some(pos), Some(rect)) => !rect.contains(pos),
                    _ => false,
                }
            });
            if clicked_outside {
                self.track_more_menu = None;
                self.track_more_menu_rect = None;
            } else {
                self.draw_track_more_menu(&ctx);
            }
        } else {
            self.track_more_menu_rect = None;
        }

        // 音量浮层（UI-123）：点浮层外关闭（打开当帧不是 primary 点击，不会误关）。
        if self.volume_popup.is_some() {
            let clicked_outside = ctx.input(|i| {
                if !i.pointer.primary_clicked() {
                    return false;
                }
                match (i.pointer.interact_pos(), self.volume_popup_rect) {
                    (Some(pos), Some(rect)) => !rect.contains(pos),
                    _ => false,
                }
            });
            if clicked_outside {
                self.volume_popup = None;
                self.volume_popup_rect = None;
            } else {
                self.draw_volume_popup(&ctx);
            }
        } else {
            self.volume_popup_rect = None;
        }

        // 歌词偏移小窗：点窗外关闭（打开当帧跳过判定）。
        if self.lyric_offset_open {
            let clicked_outside = !self.lyric_offset_guard
                && ctx.input(|i| {
                    if !i.pointer.primary_clicked() {
                        return false;
                    }
                    match (i.pointer.interact_pos(), self.lyric_offset_rect) {
                        (Some(pos), Some(rect)) => !rect.expand(8.0).contains(pos),
                        _ => false,
                    }
                });
            if clicked_outside {
                self.lyric_offset_open = false;
                self.lyric_offset_rect = None;
            } else {
                self.draw_lyric_offset(&ctx);
            }
        } else {
            self.lyric_offset_rect = None;
        }
        self.lyric_offset_guard = false;

        if self.match_picker.as_ref().is_some_and(|picker| picker.open) {
            let clicked_outside = ctx.input(|i| {
                if !i.pointer.primary_clicked() {
                    return false;
                }
                match (
                    i.pointer.interact_pos(),
                    self.match_picker.as_ref().and_then(|p| p.rect),
                ) {
                    (Some(pos), Some(rect)) => !rect.contains(pos),
                    _ => false,
                }
            });
            if clicked_outside {
                if let Some(picker) = self.match_picker.as_mut() {
                    picker.cancel.store(true, Ordering::Relaxed);
                }
                self.match_picker = None;
            } else {
                self.draw_match_picker(&ctx);
            }
        }

        if self.lyric_settings_open {
            // 刚打开这一帧跳过外部点击判定，避免被打开动作自身误关。
            let clicked_outside = !self.lyric_settings_guard
                && ctx.input(|i| {
                    if !i.pointer.primary_clicked() {
                        return false;
                    }
                    match (i.pointer.interact_pos(), self.lyric_settings_rect) {
                        // 小幅外扩：调色盘浮层可能紧贴按钮超出窗口边缘，避免点它时误关。
                        (Some(pos), Some(rect)) => !rect.expand(20.0).contains(pos),
                        _ => false,
                    }
                });
            if clicked_outside {
                self.lyric_settings_open = false;
                self.lyric_settings_rect = None;
                // 关闭时兜底落盘：样式改动可能刚发生还没到延迟写盘时机。
                self.config_dirty_at = Some(Instant::now());
            } else {
                self.draw_lyric_settings(&ctx);
            }
        } else {
            self.lyric_settings_rect = None;
        }
        self.lyric_settings_guard = false;
        if self.batch_playlist_picker {
            self.draw_batch_playlist_picker(&ctx);
        }

        // 整库匹配选源弹窗：点窗外关闭（打开当帧跳过判定）。
        if self.match_source_picker {
            let clicked_outside = !self.match_source_guard
                && ctx.input(|i| {
                    if !i.pointer.primary_clicked() {
                        return false;
                    }
                    match (i.pointer.interact_pos(), self.match_source_rect) {
                        (Some(pos), Some(rect)) => !rect.expand(8.0).contains(pos),
                        _ => false,
                    }
                });
            if clicked_outside {
                self.match_source_picker = false;
                self.match_source_rect = None;
            } else {
                self.draw_match_source_picker(&ctx);
            }
        } else {
            self.match_source_rect = None;
        }
        self.match_source_guard = false;

        self.draw_confirm(&ctx);
        self.draw_window_edges(&ctx, full);
        self.draw_batch_progress(&ctx);
        self.draw_library_job_progress(&ctx);
        self.draw_toast(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Collection, MusicApp, View, apply_list_order, in_overlay_rects, inject_next_in_queue,
        queue_cursor_for, remap_indices_by_path, search_signature,
    };
    use crate::library::Track;
    use crate::sort::Sort;
    use eframe::egui::{Rect, pos2, vec2};
    use std::path::PathBuf;
    use std::time::Duration;

    fn test_track(title: &str) -> Track {
        Track {
            path: PathBuf::from(format!("{title}.flac")),
            title: title.to_string(),
            artist: String::new(),
            album: String::new(),
            duration: Duration::from_secs(1),
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }
    }

    #[test]
    fn search_signature_changes_when_track_metadata_changes() {
        let mut tracks = vec![test_track("晴天")];
        let base = search_signature(&tracks);
        assert_eq!(base, search_signature(&tracks.clone()), "相同曲库签名稳定");

        tracks[0].title = "七里香".to_string();
        assert_ne!(base, search_signature(&tracks), "改标题必须触发索引重建");

        let base2 = search_signature(&tracks);
        tracks[0].artist = "周杰伦".to_string();
        assert_ne!(base2, search_signature(&tracks), "改歌手必须触发索引重建");

        let base3 = search_signature(&tracks);
        tracks.push(test_track("稻香"));
        assert_ne!(base3, search_signature(&tracks), "加曲目必须触发索引重建");
    }

    #[test]
    fn body_view_falls_back_to_previous_while_playing() {
        assert_eq!(
            MusicApp::body_view_for(View::Playing, View::Settings),
            View::Settings
        );
        assert_eq!(
            MusicApp::body_view_for(View::Library, View::Settings),
            View::Library
        );
    }

    #[test]
    fn zoom_close_does_not_override_detail_page_opened_during_animation() {
        // 播放页从首页进入，动画期间用户点了歌手 / 专辑：收起结束必须停在详情页。
        assert_eq!(
            MusicApp::view_after_zoom_close(View::Detail, View::Home),
            View::Detail
        );
        assert_eq!(
            MusicApp::view_after_zoom_close(View::Recommend, View::Home),
            View::Recommend
        );
        // 普通收起播放页仍回到进入前的视图。
        assert_eq!(
            MusicApp::view_after_zoom_close(View::Playing, View::Home),
            View::Home
        );
    }

    #[test]
    fn aurora_transition_uses_slow_fixed_duration() {
        assert_eq!(MusicApp::aurora_duration(), 3.0);
    }

    #[test]
    fn first_play_does_not_start_aurora_transition() {
        // 启动恢复、曲库第一次点播都没有旧歌可滑出，必须直接落位。
        assert_eq!(MusicApp::aurora_progress_after_load(true), 1.0);
        assert_eq!(MusicApp::aurora_progress_after_load(false), 0.0);
    }

    #[test]
    fn match_source_fetches_only_once_until_retried() {
        use std::collections::BTreeSet;
        let key = 0usize;
        let empty = BTreeSet::new();
        // 从未搜过：需要拉取。
        assert!(MusicApp::source_needs_fetch(&empty, &empty, key));
        // 正在搜索中：不得重复拉取。
        let pending = BTreeSet::from([key]);
        assert!(!MusicApp::source_needs_fetch(&empty, &pending, key));
        // 已有结果：切源只读缓存，不重拉。
        let searched = BTreeSet::from([key]);
        assert!(!MusicApp::source_needs_fetch(&searched, &empty, key));
        // 信息与歌词统一后来源只有一个列表；开窗不预取任何源，全部靠点击触发。
        assert_eq!(crate::online::Source::ALL.len(), 5);
    }

    #[test]
    fn zoom_step_reaches_target_without_tail() {
        let dt = 0.18;
        let mut zoom = 0.0;
        let mut frames = 0;
        while zoom < 1.0 && frames < 12 {
            zoom = MusicApp::zoom_step(zoom, 1.0, dt);
            frames += 1;
        }
        assert_eq!(zoom, 1.0, "固定步长必须精确落位到 1");
        assert!(frames <= 5, "0.72 秒时长下不应出现指数拖尾");
        assert!(MusicApp::zoom_step(1.0, 0.0, dt) < 1.0);
        assert_eq!(MusicApp::zoom_step(0.05, 0.0, dt), 0.0);
    }

    #[test]
    fn collection_scope_key_round_trip() {
        for scope in [
            Collection::All,
            Collection::Recent,
            Collection::Liked,
            Collection::Playlist(0),
            Collection::Playlist(3),
        ] {
            assert_eq!(Collection::parse(&scope.key()), scope);
        }
        // 旧配置 / 损坏值安全回退到音乐库
        assert_eq!(Collection::parse(""), Collection::All);
        assert_eq!(Collection::parse("playlist:x"), Collection::All);
        assert_eq!(Collection::parse("unknown"), Collection::All);
    }

    #[test]
    fn recent_keeps_real_play_order_under_sort() {
        let tracks = vec![test_track("C"), test_track("a"), test_track("B")];
        // 最近播放顺序是 store.recent 的播放时间倒序，即使存在排序偏好也不重排。
        let mut recent = vec![2usize, 0, 1];
        apply_list_order(
            &tracks,
            &mut recent,
            Collection::Recent,
            Some(Sort::default()),
        );
        assert_eq!(recent, vec![2, 0, 1]);
        assert!(!Collection::Recent.sortable());

        // 音乐库仍按表头排序；喜欢列表保持用户自己的自然顺序。
        let mut library = vec![2usize, 0, 1];
        apply_list_order(
            &tracks,
            &mut library,
            Collection::All,
            Some(Sort::default()),
        );
        assert_eq!(library, vec![1, 2, 0]);
        let mut liked = vec![1usize, 2, 0];
        apply_list_order(&tracks, &mut liked, Collection::Liked, None);
        assert_eq!(liked, vec![1, 2, 0]);
        // 只有用户点过表头才按显式排序；歌单同样默认保持添加顺序。
        let mut liked_sorted = vec![2usize, 1, 0]; // C, a, B
        apply_list_order(
            &tracks,
            &mut liked_sorted,
            Collection::Liked,
            Some(Sort::default()),
        );
        assert_eq!(liked_sorted, vec![1, 2, 0], "点过表头后按标题升序");
        let mut playlist = vec![2usize, 1, 0];
        apply_list_order(&tracks, &mut playlist, Collection::Playlist(0), None);
        assert_eq!(playlist, vec![2, 1, 0], "歌单默认按添加时间倒序");
    }

    #[test]
    fn library_match_skips_fully_matched_tracks() {
        // 封面与歌词都齐全 → 跳过；缺任一 → 仍需匹配。
        assert!(!MusicApp::track_needs_match(true, true));
        assert!(MusicApp::track_needs_match(false, true));
        assert!(MusicApp::track_needs_match(true, false));
        assert!(MusicApp::track_needs_match(false, false));
    }

    #[test]
    fn rescan_remaps_queue_by_path_not_index() {
        // 旧曲库顺序：a, b, c；新曲库在 a 前插了一首 x，并删掉了 c。
        let old = vec![
            PathBuf::from("a.flac"),
            PathBuf::from("b.flac"),
            PathBuf::from("c.flac"),
        ];
        let new = vec![
            PathBuf::from("x.flac"),
            PathBuf::from("a.flac"),
            PathBuf::from("b.flac"),
        ];
        let current = PathBuf::from("b.flac");
        let queue = vec![2usize, 0, 1]; // c, a, b
        let source = vec![0usize, 1, 2];
        // 已移除集合含 b(旧1，仍在库 → 映射到新2)与 c(旧2，已删 → 丢弃)。
        let removed: std::collections::HashSet<usize> = [1, 2].into_iter().collect();

        let (cur, new_queue, new_source, new_removed, cursor) =
            remap_indices_by_path(&old, &new, Some(&current), &queue, &source, &removed);
        assert_eq!(cur, Some(2), "当前曲目 b 应从旧下标 1 移到新下标 2");
        assert_eq!(new_queue, vec![1, 2], "c 被删除应丢弃，a/b 按新下标重排");
        assert_eq!(new_source, vec![1, 2], "队列来源同样按路径映射，c 丢弃");
        assert!(new_removed.contains(&2), "b 仍在库，旧1 应映射到新2");
        assert_eq!(new_removed.len(), 1, "c 已不在库，应丢弃");
        assert_eq!(cursor, 1, "游标应指向当前曲目在新队列中的位置");
    }

    #[test]
    fn rescan_drops_current_when_track_disappears() {
        let old = vec![PathBuf::from("a.flac")];
        let new = vec![PathBuf::from("b.flac")];
        let current = PathBuf::from("a.flac");
        let (cur, queue, _source, _removed, cursor) =
            remap_indices_by_path(&old, &new, Some(&current), &[0], &[0], &Default::default());
        assert_eq!(cur, None, "当前曲目已不在新曲库应失活");
        assert!(queue.is_empty(), "映射不到的队列项应丢弃");
        assert_eq!(cursor, 0);
    }

    #[test]
    fn inject_next_moves_existing_track_without_duplicating() {
        // 已在队列：从原位置摘除，插到当前曲之后，长度不变（剪切语义）。
        let (queue, position) = inject_next_in_queue(&[10, 11, 12, 13], Some(11), 13);
        assert_eq!(queue, vec![10, 11, 13, 12]);
        assert_eq!(position, 2);
        assert_eq!(queue.len(), 4, "绝不能复制一份");
    }

    #[test]
    fn inject_next_appends_new_track_after_current() {
        // 不在队列：插到当前曲之后，保持其余相对顺序。
        let (queue, position) = inject_next_in_queue(&[10, 11, 12], Some(10), 99);
        assert_eq!(queue, vec![10, 99, 11, 12]);
        assert_eq!(position, 1);

        // 当前曲在队尾：插到末尾；当前曲未知：落到队首。
        let (queue, position) = inject_next_in_queue(&[10, 11], Some(11), 99);
        assert_eq!(queue, vec![10, 11, 99]);
        assert_eq!(position, 2);
        let (queue, position) = inject_next_in_queue(&[10, 11], None, 99);
        assert_eq!(queue, vec![99, 10, 11]);
        assert_eq!(position, 0);
    }

    #[test]
    fn whole_list_playback_starts_from_clicked_track() {
        // 大家都在听：点第 N 首就从第 N 首开播，队列顺序保持原样。
        let order = [10, 11, 12, 13, 14, 15, 16, 17, 18];
        assert_eq!(queue_cursor_for(&order, 10), 0);
        assert_eq!(queue_cursor_for(&order, 13), 3);
        assert_eq!(queue_cursor_for(&order, 18), 8);
        // 目标不在列表里时兜底为队首，绝不越界。
        assert_eq!(queue_cursor_for(&order, 99), 0);
        assert_eq!(queue_cursor_for(&[], 10), 0);
    }

    #[test]
    fn overlay_rect_blocks_lyric_right_click() {
        let pos = pos2(500.0, 500.0);
        let queue = Rect::from_min_size(pos2(480.0, 460.0), vec2(220.0, 300.0));
        let elsewhere = Rect::from_min_size(pos2(10.0, 10.0), vec2(40.0, 40.0));
        assert!(in_overlay_rects(pos, [Some(queue), None, None, None, None]));
        assert!(!in_overlay_rects(
            pos,
            [Some(elsewhere), None, None, None, None]
        ));
        assert!(!in_overlay_rects(pos, [None, None, None, None, None]));
    }
}
