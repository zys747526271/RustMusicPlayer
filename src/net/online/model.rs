//! 匹配内核的纯数据模型：来源、查询、候选、归一化与相似度评分。
//!
//! 参考 BetterLyrics / Lyricify-Lyrics-Helper 的思路：
//! - 标题 / 艺术家 / 专辑 / 时长多维加权，缺失字段不参与归一化，不会拉低正确候选；
//! - 归一化覆盖大小写、常用简繁、全半角、括号书名号、标点与 feat / live 等版本后缀；
//! - 搜索关键词最多两级回退（清理后的「歌名 艺术家」→「歌名」），普通命中只发一次请求；
//! - 低于阈值或标题本身不相似的候选不采纳，避免选错曲目后反复重试。

use std::fmt;

/// 来源列表与界面展示顺序。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    #[default]
    Netease,
    Kugou,
    QQMusic,
    ITunes,
    Kuwo,
    Lrclib,
}

impl Source {
    /// 可提供曲目信息 / 封面的来源，按自动匹配优先级排列。
    /// 只列出在中文网络直连可稳定拿到信息与封面的平台（Deezer / MusicBrainz 的
    /// API 或封面 CDN 在本地网络不可达，已由酷我替换，避免界面出现空壳来源）。
    pub const ALL: [Source; 5] = [
        Source::Netease,
        Source::Kugou,
        Source::QQMusic,
        Source::ITunes,
        Source::Kuwo,
    ];
    /// 可提供歌词的来源，按自动匹配优先级排列。
    ///
    /// 逐字源优先：酷狗 KRC / QQ QRC 都能解出逐字时间轴，网易云只返回普通 LRC。
    /// 逐字扫色依赖行内 `<mm:ss.mmm>`，因此把逐字源排在网易云前面，避免普通 LRC 抢先命中。
    pub const LYRIC_ALL: [Source; 5] = [
        Source::Kugou,
        Source::QQMusic,
        Source::Netease,
        Source::Kuwo,
        Source::Lrclib,
    ];

    /// 标签对应的来源列表（遗留接口：0 = 曲目信息，1 = 歌词）。
    /// 匹配窗口已合并为单一来源列表 `ALL`，保留供测试与兼容使用。
    #[allow(dead_code)]
    pub fn for_tab(tab: u8) -> &'static [Source] {
        if tab == 1 {
            &Self::LYRIC_ALL
        } else {
            &Self::ALL
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ITunes => "iTunes",
            Self::Kuwo => "酷我",
            Self::Netease => "网易云",
            Self::Kugou => "酷狗",
            Self::QQMusic => "QQ音乐",
            Self::Lrclib => "lrclib",
        }
    }

    /// 缓存 / 映射里保存的稳定短名。
    pub fn id(self) -> &'static str {
        match self {
            Self::ITunes => "itunes",
            Self::Kuwo => "kuwo",
            Self::Netease => "netease",
            Self::Kugou => "kugou",
            Self::QQMusic => "qqmusic",
            Self::Lrclib => "lrclib",
        }
    }

    /// 兼容旧缓存里保存的中文来源名与短名。
    pub fn parse_stored(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        [
            Self::ITunes,
            Self::Kuwo,
            Self::Netease,
            Self::Kugou,
            Self::QQMusic,
            Self::Lrclib,
        ]
        .into_iter()
        .find(|source| {
            source.id().eq_ignore_ascii_case(value) || source.label().eq_ignore_ascii_case(value)
        })
    }

    /// 是否提供曲目信息与封面。
    pub fn supports_info(self) -> bool {
        !matches!(self, Self::Lrclib)
    }

    /// 是否提供歌词。
    ///
    /// iTunes 搜索接口本身不返回歌词，但取歌词时会用候选标题 / 歌手经 lrclib 兜底，
    /// 因此同样视为「可提供歌词」，让在线匹配窗口的 iTunes 候选也能预览到普通歌词。
    pub fn provides_lyrics(self) -> bool {
        matches!(
            self,
            Self::Netease | Self::Kugou | Self::QQMusic | Self::Kuwo | Self::Lrclib | Self::ITunes
        )
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// 一次匹配请求的输入，不依赖 UI 与音频库类型。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 本地文件时长（毫秒）；0 表示未知，评分时该字段不参与。
    pub duration_ms: u32,
}

impl Query {
    pub fn new(title: impl Into<String>, artist: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        }
    }

    /// 歌词缓存键：归一化标题 / 艺术家 / 专辑 + 秒级时长，避免同名不同版本串歌词。
    pub fn cache_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            normalize(&self.title),
            normalize(&self.artist),
            normalize(&self.album),
            self.duration_ms / 1000
        )
    }

    /// 人工映射键：只含归一化标题 / 艺术家 / 专辑（时长可能不准，不参与）。
    pub fn mapping_key(&self) -> String {
        format!(
            "{}|{}|{}",
            normalize(&self.title),
            normalize(&self.artist),
            normalize(&self.album)
        )
    }

    /// 搜索关键词：最多两级（清理后的歌名 + 艺术家，再退到仅歌名）。
    pub fn search_keywords(&self) -> Vec<SearchKeyword> {
        let title = self.title.trim();
        if title.is_empty() {
            return Vec::new();
        }
        let clean_title = strip_decoration(title);
        let clean_artist = strip_decoration(self.artist.trim());
        let mut out: Vec<SearchKeyword> = Vec::new();
        let mut push = |title: String, artist: String| {
            let keyword = SearchKeyword { title, artist };
            if !keyword.title.is_empty() && !out.contains(&keyword) {
                out.push(keyword);
            }
        };
        if !clean_artist.is_empty() {
            push(clean_title.clone(), clean_artist);
        }
        push(clean_title, String::new());
        out
    }
}

/// 平台查询词：标题与艺术家分开保存，文本搜索拼成 `标题 艺术家`，结构化接口各取所需。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchKeyword {
    pub title: String,
    pub artist: String,
}

impl SearchKeyword {
    pub fn text(&self) -> String {
        if self.artist.trim().is_empty() {
            self.title.clone()
        } else {
            format!("{} {}", self.title.trim(), self.artist.trim())
        }
    }
}

/// 平台返回的曲目候选。
#[derive(Clone, Debug, Default)]
pub struct Candidate {
    pub title: String,
    /// 展示用的艺术家串（通常用 ` / ` 连接）。
    pub artist: String,
    pub artists: Vec<String>,
    pub album: String,
    pub duration_ms: u32,
    pub cover_url: String,
    /// 平台内主标识：QQ 的 songmid / 网易云的 id / 酷狗的 hash / lrclib 的 id。
    pub id: String,
    /// 平台内备用数字标识：QQ 逐字歌词接口需要的 musicid，其它来源为空。
    pub numeric_id: String,
}

impl Candidate {
    /// 把艺术家展示串规整成列表；平台没填 `artists` 时从 `artist` 拆分。
    pub fn artist_list(&self) -> Vec<String> {
        if self.artists.is_empty() {
            split_artists(&self.artist)
        } else {
            self.artists.clone()
        }
    }
}

/// 匹配百分比与各维度的关键门槛。
#[derive(Clone, Copy, Debug)]
pub struct MatchScore {
    percent: u8,
    title: f32,
    artist: Option<f32>,
}

impl MatchScore {
    /// 0..=100 的匹配百分比，供界面展示与排序。
    pub fn percent(self) -> u8 {
        self.percent
    }

    /// 是否采纳：总分达标且标题确实相似；提供了艺术家时不能是明显不同的歌手。
    pub fn accepted(self) -> bool {
        self.percent >= ACCEPT_PERCENT
            && self.title >= TITLE_MIN_SIMILARITY
            && self
                .artist
                .is_none_or(|artist| artist >= ARTIST_MIN_SIMILARITY)
    }

    /// 高置信度：自动匹配只请求一首候选的歌词详情。
    pub fn strong(self) -> bool {
        self.accepted() && self.percent >= STRONG_PERCENT
    }
}

/// 采纳阈值（百分比）。
pub const ACCEPT_PERCENT: u8 = 62;
/// 高置信度阈值（百分比）。
pub const STRONG_PERCENT: u8 = 82;
/// 标题最低相似度：短中文歌名一字之差也容易误配，单独设门槛。
const TITLE_MIN_SIMILARITY: f32 = 0.55;
/// 艺术家最低相似度（仅当双方都有艺术家时才检查）。
const ARTIST_MIN_SIMILARITY: f32 = 0.45;

/// 对候选打分。
pub fn score(query: &Query, candidate: &Candidate) -> MatchScore {
    let title_sim = compare_title(&query.title, &candidate.title);
    let query_artists = split_artists(&query.artist);
    let candidate_artists = candidate.artist_list();
    let artist_sim = compare_artists(&query_artists, &candidate_artists);
    let album_sim = compare_album(&query.album, &candidate.album);
    let duration_sim = compare_duration(query.duration_ms, candidate.duration_ms);

    let mut value = 0.0_f32;
    let mut max = 0.0_f32;
    if let Some(title) = title_sim {
        value += title * 3.0;
        max += 3.0;
    }
    if let Some(artist) = artist_sim {
        value += artist * 2.5;
        max += 2.5;
    }
    if let Some(album) = album_sim {
        value += album * 0.4;
        max += 0.4;
    }
    if let Some(duration) = duration_sim {
        value += duration * 0.8;
        max += 0.8;
    }
    let percent = if max <= 0.0 {
        0
    } else {
        ((value / max) * 100.0).round().clamp(0.0, 100.0) as u8
    };
    MatchScore {
        percent,
        title: title_sim.unwrap_or(0.0),
        artist: artist_sim,
    }
}

/// 归一化：大小写、全半角、常用简繁、标点、括号与空白。
pub fn normalize(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.trim().chars() {
        let ch = fullwidth_to_ascii(to_simplified(ch));
        match ch {
            'A'..='Z' => out.push(ch.to_ascii_lowercase()),
            '（' | '〔' | '【' | '［' | '{' | '[' => out.push('('),
            '）' | '〕' | '】' | '］' | '}' | ']' => out.push(')'),
            '《' | '〈' | '「' | '『' => out.push('<'),
            '》' | '〉' | '」' | '』' => out.push('>'),
            '，' => out.push(','),
            '。' => out.push('.'),
            '、' => out.push('/'),
            '；' => out.push(';'),
            '：' => out.push(':'),
            '！' => out.push('!'),
            '？' => out.push('?'),
            '’' | '‘' | '＇' | '`' => out.push('\''),
            '－' | '—' | '–' | '﹣' => out.push('-'),
            '·' | '・' | '•' => out.push(' '),
            c if c.is_whitespace() => out.push(' '),
            c => out.push(c),
        }
    }
    // 去掉标点两侧的空格，避免 "九张机 ( live )" 与 "九张机(live)" 不等。
    let chars: Vec<char> = out.chars().collect();
    let mut compact = String::with_capacity(out.len());
    for (i, &ch) in chars.iter().enumerate() {
        if ch == ' ' {
            let prev = i.checked_sub(1).map(|index| chars[index]);
            let next = chars.get(i + 1).copied();
            let boundary = matches!(prev, Some('(' | '<' | '/' | '-' | ','))
                || matches!(next, Some('(' | ')' | '<' | '>' | '/' | '-' | ','));
            if boundary {
                continue;
            }
        }
        compact.push(ch);
    }
    collapse_spaces(&compact)
}

fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending = false;
    for ch in text.chars() {
        if ch == ' ' {
            pending = true;
            continue;
        }
        if pending && !out.is_empty() {
            out.push(' ');
        }
        pending = false;
        out.push(ch);
    }
    out
}

/// 清理搜索用标题：去掉末尾括号版本说明（Live / Remix / 伴奏 / 影视主题曲等）
/// 与行内 `feat.` / `ft.` 片段；清理后为空则保留原文。
fn strip_decoration(text: &str) -> String {
    const VERSION_WORDS: [&str; 12] = [
        "live",
        "remix",
        "instrumental",
        "伴奏",
        "现场",
        "版",
        "demo",
        "acoustic",
        "karaoke",
        "cover",
        "mix",
        "remaster",
    ];
    let mut current = text.trim().to_string();
    // 去掉行内 feat. / ft. / featuring 及其之后的片段。
    let lower = current.to_ascii_lowercase();
    for marker in [" feat.", " ft.", " featuring ", " feat ", " ft "] {
        if let Some(index) = lower.find(marker)
            && index > 0
        {
            current.truncate(index);
            break;
        }
    }
    // 末尾用横线接版本说明（`Song - Remix`）时只保留主标题。
    if let Some(index) = [" - ", " – ", " — ", "—"]
        .iter()
        .filter_map(|separator| current.rfind(separator))
        .max()
    {
        let tail = current[index..].to_lowercase();
        if VERSION_WORDS.iter().any(|word| tail.contains(word)) {
            current = current[..index].trim().to_string();
        }
    }
    // 循环剥掉末尾括号段。
    loop {
        let trimmed = current
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '–' | '—' | '·'))
            .to_string();
        let Some(open) = trimmed.rfind(['(', '（', '[', '【', '{', '《']) else {
            current = trimmed;
            break;
        };
        let open_char = trimmed[open..].chars().next();
        let close_char = trimmed.chars().last();
        let matching_close = matches!(
            (open_char, close_char),
            (Some('('), Some(')'))
                | (Some('（'), Some('）'))
                | (Some('['), Some(']'))
                | (Some('【'), Some('】'))
                | (Some('{'), Some('}'))
                | (Some('《'), Some('》'))
        );
        if !matching_close || open == 0 {
            current = trimmed;
            break;
        }
        current = trimmed[..open].trim().to_string();
        if current.is_empty() {
            current = text.trim().to_string();
            break;
        }
    }
    current
}

fn fullwidth_to_ascii(ch: char) -> char {
    let code = ch as u32;
    if (0xFF01..=0xFF5E).contains(&code) {
        char::from_u32(code - 0xFEE0).unwrap_or(ch)
    } else if code == 0x3000 {
        ' '
    } else {
        ch
    }
}

/// 常用繁体字 → 简体（歌名 / 艺术家高频字，避免引入额外依赖）。
fn to_simplified(ch: char) -> char {
    match ch {
        '愛' => '爱',
        '時' => '时',
        '間' => '间',
        '會' => '会',
        '說' => '说',
        '國' => '国',
        '學' => '学',
        '聽' => '听',
        '見' => '见',
        '風' => '风',
        '雲' => '云',
        '華' => '华',
        '語' => '语',
        '詩' => '诗',
        '詞' => '词',
        '畫' => '画',
        '夢' => '梦',
        '淚' => '泪',
        '無' => '无',
        '與' => '与',
        '為' => '为',
        '從' => '从',
        '對' => '对',
        '開' => '开',
        '關' => '关',
        '過' => '过',
        '還' => '还',
        '進' => '进',
        '遠' => '远',
        '長' => '长',
        '綠' => '绿',
        '紅' => '红',
        '黃' => '黄',
        '藍' => '蓝',
        '門' => '门',
        '問' => '问',
        '聞' => '闻',
        '寫' => '写',
        '讀' => '读',
        '書' => '书',
        '樂' => '乐',
        '聲' => '声',
        '節' => '节',
        '專' => '专',
        '輯' => '辑',
        '場' => '场',
        '現' => '现',
        '實' => '实',
        '際' => '际',
        '線' => '线',
        '經' => '经',
        '總' => '总',
        '數' => '数',
        '幾' => '几',
        '個' => '个',
        '們' => '们',
        '來' => '来',
        '這' => '这',
        '裡' => '里',
        '後' => '后',
        '歲' => '岁',
        '親' => '亲',
        '靈' => '灵',
        '難' => '难',
        '記' => '记',
        '憶' => '忆',
        '離' => '离',
        '別' => '别',
        '歸' => '归',
        '續' => '续',
        '斷' => '断',
        '絕' => '绝',
        '邊' => '边',
        '處' => '处',
        '點' => '点',
        // 港台平台（iTunes TW / HK、酷我）常见人名与歌名繁体
        '車' => '车',
        '陳' => '陈',
        '張' => '张',
        '劉' => '刘',
        '吳' => '吴',
        '楊' => '杨',
        '許' => '许',
        '謝' => '谢',
        '鄭' => '郑',
        '馮' => '冯',
        '蕭' => '萧',
        '盧' => '卢',
        '蔣' => '蒋',
        '鄧' => '邓',
        '趙' => '赵',
        '孫' => '孙',
        '馬' => '马',
        '葉' => '叶',
        '傑' => '杰',
        '倫' => '伦',
        '詠' => '咏',
        '儀' => '仪',
        '樺' => '桦',
        '東' => '东',
        '軒' => '轩',
        '偉' => '伟',
        '強' => '强',
        '麗' => '丽',
        '凱' => '凯',
        '軍' => '军',
        '輝' => '辉',
        '鵬' => '鹏',
        '龍' => '龙',
        '鳳' => '凤',
        '飛' => '飞',
        '彥' => '彦',
        '澤' => '泽',
        '濤' => '涛',
        '著' => '着',
        '麼' => '么',
        '於' => '于',
        '嗎' => '吗',
        '兒' => '儿',
        '兩' => '两',
        '號' => '号',
        '機' => '机',
        '頭' => '头',
        '顏' => '颜',
        '電' => '电',
        '話' => '话',
        '視' => '视',
        '覺' => '觉',
        '劇' => '剧',
        '戲' => '戏',
        '傷' => '伤',
        '堅' => '坚',
        '純' => '纯',
        _ => ch,
    }
}

/// 切出末尾括号版本标记。返回（主标题，标记列表）。
fn split_version(text: &str) -> (String, Vec<String>) {
    let mut base = text.to_string();
    let mut tags = Vec::new();
    while let Some(open) = base.rfind('(') {
        let Some(close_rel) = base[open..].find(')') else {
            break;
        };
        let close = open + close_rel;
        if !base[close + 1..].trim().is_empty() {
            break;
        }
        let tag = base[open + 1..close].trim().to_string();
        let head = base[..open].trim().to_string();
        if head.is_empty() {
            break;
        }
        if !tag.is_empty() {
            tags.push(tag);
        }
        base = head;
    }
    tags.reverse();
    (base, tags)
}

fn similarity(a: &str, b: &str) -> f32 {
    let left: Vec<char> = a.chars().collect();
    let right: Vec<char> = b.chars().collect();
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    if left == right {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=right.len()).collect();
    let mut cur = vec![0usize; right.len() + 1];
    for (i, ca) in left.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in right.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    let max = left.len().max(right.len()) as f32;
    1.0 - prev[right.len()] as f32 / max
}

fn compare_title(query: &str, candidate: &str) -> Option<f32> {
    let a = normalize(query);
    let b = normalize(candidate);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    if a == b {
        return Some(1.0);
    }
    let (base_a, tags_a) = split_version(&a);
    let (base_b, tags_b) = split_version(&b);
    if base_a == base_b {
        if tags_a == tags_b {
            return Some(0.95);
        }
        if tags_a.is_empty() || tags_b.is_empty() {
            return Some(0.88);
        }
        if tags_a.iter().any(|tag| tags_b.contains(tag)) {
            return Some(0.85);
        }
        return Some(0.68);
    }
    if base_a == b || base_b == a {
        return Some(0.9);
    }
    let full = similarity(&a, &b);
    let base_sim = similarity(&base_a, &base_b) * 0.95;
    Some(full.max(base_sim).clamp(0.0, 1.0))
}

/// 拆分艺术家串：`/` `;` `、` `&` `|` 以及 `feat.` / `ft.`（大小写不敏感）。
pub fn split_artists(value: &str) -> Vec<String> {
    let lower = value.to_ascii_lowercase();
    let mut normalized = value.to_string();
    for marker in [" feat. ", " ft. ", " featuring "] {
        if let Some(index) = lower.find(marker) {
            let tail = index + marker.len();
            normalized = format!("{} / {}", &value[..index], &value[tail..]);
            break;
        }
    }
    normalized
        .split(['/', ';', '、', '&', '|', '＆'])
        .map(normalize)
        .filter(|part| !part.is_empty())
        .collect()
}

fn single_artist_similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let len_a = a.chars().count();
    let len_b = b.chars().count();
    let min_len = len_a.min(len_b);
    if min_len >= 2 && (a.contains(b) || b.contains(a)) {
        return 0.85;
    }
    // 短中文艺名一字之差常是另一位歌手（周杰伦 / 林俊杰），只在较长名字上容忍拼写误差。
    if min_len >= 4 {
        let sim = similarity(a, b);
        if sim >= 0.72 {
            return sim;
        }
    }
    0.0
}

fn compare_artists(query: &[String], candidate: &[String]) -> Option<f32> {
    if query.is_empty() || candidate.is_empty() {
        return None;
    }
    let q: Vec<String> = query
        .iter()
        .map(|item| normalize(item))
        .filter(|item| !item.is_empty())
        .collect();
    let c: Vec<String> = candidate
        .iter()
        .map(|item| normalize(item))
        .filter(|item| !item.is_empty())
        .collect();
    if q.is_empty() || c.is_empty() {
        return None;
    }
    let mut matched_all = true;
    let mut total = 0.0_f32;
    for query_artist in &q {
        let best = c
            .iter()
            .map(|candidate_artist| single_artist_similarity(query_artist, candidate_artist))
            .fold(0.0_f32, f32::max);
        if best < 0.85 {
            matched_all = false;
        }
        total += best;
    }
    let avg = total / q.len() as f32;
    if matched_all && c.len() > q.len() {
        Some(avg.min(0.92))
    } else {
        Some(avg)
    }
}

fn compare_album(query: &str, candidate: &str) -> Option<f32> {
    let a = normalize(query);
    let b = normalize(candidate);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    if a == b {
        return Some(1.0);
    }
    let (base_a, _) = split_version(&a);
    let (base_b, _) = split_version(&b);
    if base_a == base_b {
        return Some(0.9);
    }
    Some(similarity(&a, &b))
}

fn compare_duration(a: u32, b: u32) -> Option<f32> {
    if a == 0 || b == 0 {
        return None;
    }
    let diff = a.abs_diff(b);
    Some(match diff {
        0..=2_000 => 1.0,
        2_001..=5_000 => 0.85,
        5_001..=10_000 => 0.62,
        10_001..=15_000 => 0.4,
        15_001..=30_000 => 0.15,
        _ => 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(title: &str, artist: &str, album: &str, duration_ms: u32) -> Candidate {
        Candidate {
            title: title.into(),
            artist: artist.into(),
            artists: split_artists(artist),
            album: album.into(),
            duration_ms,
            ..Default::default()
        }
    }

    #[test]
    fn normalize_handles_width_punctuation_and_case() {
        assert_eq!(normalize("  Ｈｅｌｌｏ（Ｌｉｖｅ）  "), "hello(live)");
        assert_eq!(normalize("九张机 (Live)"), normalize("九张机（live）"));
        assert_eq!(normalize("稻香 - 周杰伦"), "稻香-周杰伦");
        assert_eq!(normalize("[Album] Song"), "(album) song");
    }

    #[test]
    fn strip_decoration_removes_version_and_feature() {
        assert_eq!(strip_decoration("晴天 (Live)"), "晴天");
        assert_eq!(strip_decoration("歌 (feat. 甲)"), "歌");
        assert_eq!(strip_decoration("Song - Remix"), "Song");
        assert_eq!(strip_decoration("A feat. B"), "A");
        assert_eq!(strip_decoration("(整首)"), "(整首)");
    }

    #[test]
    fn search_keywords_fall_back_stepwise() {
        let q = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let keywords = q.search_keywords();
        assert_eq!(keywords.len(), 2);
        assert_eq!(keywords[0].text(), "稻香 周杰伦");
        assert_eq!(keywords[1].text(), "稻香");

        let decorated = Query::new("晴天 (Live)", "周杰伦");
        let keywords = decorated.search_keywords();
        assert_eq!(keywords[0].text(), "晴天 周杰伦");
        assert_eq!(keywords[1].text(), "晴天");
    }

    #[test]
    fn exact_match_scores_perfectly() {
        let q = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let s = score(&q, &candidate("稻香", "周杰伦", "魔杰座", 223_000));
        assert_eq!(s.percent(), 100);
        assert!(s.accepted() && s.strong());
    }

    #[test]
    fn wrong_title_or_artist_is_rejected() {
        let q = Query::new("稻香", "周杰伦");
        let wrong_title = score(&q, &candidate("青花瓷", "周杰伦", "", 0));
        assert!(!wrong_title.accepted(), "{wrong_title:?}");
        let wrong_artist = score(&q, &candidate("稻香", "林俊杰", "", 0));
        assert!(!wrong_artist.accepted(), "{wrong_artist:?}");
        // 一字之差的标题也不能因为同一歌手蒙混过关
        let similar_title = score(&q, &candidate("雨天", "周杰伦", "", 0));
        assert!(!similar_title.accepted(), "{similar_title:?}");
    }

    #[test]
    fn missing_optional_fields_do_not_penalize() {
        let q = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let partial = score(&q, &candidate("稻香", "周杰伦", "", 0));
        assert_eq!(partial.percent(), 100);
        assert!(partial.accepted());
    }

    #[test]
    fn version_suffix_is_tolerated() {
        let q = Query::new("九张机", "叶炫清");
        let live = score(&q, &candidate("九张机（Live）", "叶炫清", "", 0));
        assert!(live.accepted(), "{live:?}");
        assert!(live.percent() >= 80);
    }

    #[test]
    fn album_and_duration_break_ties() {
        let q = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let right = score(&q, &candidate("稻香", "周杰伦", "魔杰座", 223_000));
        let wrong = score(&q, &candidate("稻香", "周杰伦", "别处", 198_000));
        assert!(right.percent() > wrong.percent());
        // 时长填错不应把正确曲目直接判死
        let wrong_duration = score(&q, &candidate("稻香", "周杰伦", "魔杰座", 170_000));
        assert!(wrong_duration.accepted(), "{wrong_duration:?}");
    }

    #[test]
    fn artist_aliases_and_multiple_artists() {
        let q = Query::new("光年之外", "G.E.M. 邓紫棋");
        let cand = score(&q, &candidate("光年之外", "邓紫棋", "", 0));
        assert!(cand.accepted(), "{cand:?}");

        let q = Query::new("光年之外", "邓紫棋");
        let multi = score(&q, &candidate("光年之外", "邓紫棋 / 周杰伦", "", 0));
        assert!(multi.accepted(), "{multi:?}");

        let artists = split_artists("周杰伦 feat. 费玉清");
        assert_eq!(artists, vec!["周杰伦".to_string(), "费玉清".to_string()]);
    }

    #[test]
    fn cache_keys_are_stable() {
        let a = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: String::new(),
            duration_ms: 223_000,
        };
        let mut b = a.clone();
        b.duration_ms = 230_000;
        assert_ne!(a.cache_key(), b.cache_key());
        assert_eq!(a.mapping_key(), b.mapping_key());
    }

    #[test]
    fn source_orders_and_capabilities() {
        assert_eq!(Source::for_tab(0), &Source::ALL);
        assert_eq!(Source::for_tab(1), &Source::LYRIC_ALL);
        assert!(Source::ALL.iter().all(|s| s.supports_info()));
        assert!(Source::LYRIC_ALL.iter().all(|s| s.provides_lyrics()));
        assert!(Source::ITunes.supports_info() && Source::ITunes.provides_lyrics());
        assert!(!Source::Lrclib.supports_info() && Source::Lrclib.provides_lyrics());
        assert_eq!(Source::parse_stored("QQ音乐"), Some(Source::QQMusic));
        assert_eq!(Source::parse_stored("netease"), Some(Source::Netease));
        assert_eq!(Source::parse_stored("unknown"), None);
    }
}
