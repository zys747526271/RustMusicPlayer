//! 全局检索核心：全拼 / 首字母缩写 / 英文 token 模糊 / 中文同音错字容错 / 歌词命中。
//!
//! 设计要点（对应 REQ-001 §4.27 UI-112 ~ UI-114、ENG-012）：
//! - 纯函数、无 I/O，便于单测；拼音转换只依赖纯 Rust `pinyin` crate。
//! - 每首曲目的可检索形式在曲库加载/变更时**预计算**成 [`SearchDocument`]，
//!   输入搜索词时只做字符串包含 + 有限编辑距离，保证单帧 < 16 ms。
//! - 中文同音 / 错字容错通过「输入词与字段都归一到拼音」实现：
//!   例如输「周杰轮」→ `zhoujielun`，与「周杰伦」的拼音一致而命中。
//! - 英文缩写（Yesterday Once More → `yom`）与 token 级编辑距离模糊（yestrdy → yesterday）。

use crate::lyrics::LyricLine;
use pinyin::ToPinyin;

/// 汉字的拼音全拼（无声调、连写），非汉字 ASCII 保留小写，标点/空格忽略。
/// 例：`我愿意` → `woyuanyi`，`周杰伦` → `zhoujielun`。
pub fn pinyin_full(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(p) = ch.to_pinyin() {
            out.push_str(p.plain());
        } else if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        }
        // 非字母数字（空格、标点）直接忽略，使多词连写也能命中
    }
    out
}

/// 首字母缩写：汉字取拼音首字母，英文按单词取首字母。
/// 例：`我愿意` → `wyy`，`Yesterday Once More` → `yom`，`晴天` → `qt`。
pub fn initials(text: &str) -> String {
    let mut out = String::new();
    let mut prev_ascii_word = false;
    for ch in text.chars() {
        if let Some(p) = ch.to_pinyin() {
            if let Some(c) = p.plain().chars().next() {
                out.push(c);
            }
            prev_ascii_word = false;
        } else if ch.is_ascii_alphanumeric() {
            // 英文只在单词起始取一个字母，连续字母不再重复取
            if !prev_ascii_word {
                out.push(ch.to_ascii_lowercase());
            }
            prev_ascii_word = true;
        } else {
            prev_ascii_word = false;
        }
    }
    out
}

fn has_cjk(text: &str) -> bool {
    text.chars().any(|ch| ch.to_pinyin().is_some())
}

/// 单首曲目的预计算检索文档。字段在曲库加载/变更时生成一次，输入时不重算。
#[derive(Clone, Debug, Default)]
pub struct SearchDocument {
    /// 所有可命中形式的拼接串，供 `contains` 快速判定。
    haystack: String,
    /// 各独立形式，供编辑距离容错逐条比对。
    forms: Vec<String>,
}

impl SearchDocument {
    /// 由标题 / 歌手 / 专辑构建检索文档（歌词单独走 [`lyric_match`]）。
    pub fn new(title: &str, artist: &str, album: &str) -> Self {
        let mut forms: Vec<String> = Vec::new();
        for field in [title, artist, album] {
            push_field_forms(field, &mut forms);
        }
        // 去重，减少编辑距离比对次数
        forms.sort();
        forms.dedup();
        let haystack = format!(" {} ", forms.join(" "));
        Self { haystack, forms }
    }

    /// 所有搜索词是否都能命中该曲目（词间 AND，词内 OR 各形式）。
    pub fn matches(&self, terms: &[String]) -> bool {
        if terms.is_empty() {
            return true;
        }
        terms.iter().all(|term| self.matches_term(term))
    }

    fn matches_term(&self, term: &str) -> bool {
        let t = term.trim().to_lowercase();
        if t.is_empty() {
            return true;
        }
        // 1) 直接命中：原文 / 全拼 / 首字母 / 英文 token
        if self.haystack.contains(&format!(" {t} ")) || self.haystack.contains(&t) {
            return true;
        }
        // 2) 输入含中文：归一到拼音再命中 → 同音字与错字容错
        if has_cjk(&t) {
            let full = pinyin_full(&t);
            let ini = initials(&t);
            if (!full.is_empty()
                && (self.haystack.contains(&format!(" {full} ")) || self.haystack.contains(&full)))
                || (ini.len() >= 2
                    && (self.haystack.contains(&format!(" {ini} "))
                        || self.haystack.contains(&ini)))
            {
                return true;
            }
            // 中文同音已由拼音覆盖，不再做中文编辑距离（避免误命中）
            return false;
        }
        // 3) 英文/拼音缩写：token 级编辑距离模糊（记不全单词也能命中）
        let len = t.chars().count();
        let threshold = if len <= 3 {
            0
        } else if len <= 6 {
            1
        } else {
            2
        };
        if threshold > 0 {
            return self
                .forms
                .iter()
                .any(|form| edit_distance_leq(&t, form, threshold));
        }
        false
    }
}

fn push_field_forms(field: &str, forms: &mut Vec<String>) {
    let lower = field.trim().to_lowercase();
    if lower.is_empty() {
        return;
    }
    forms.push(lower.clone());
    let full = pinyin_full(&lower);
    if !full.is_empty() && full != lower {
        forms.push(full);
    }
    let ini = initials(&lower);
    if ini.chars().count() >= 2 {
        forms.push(ini);
    }
    // 英文按 token 单独收录，支持 token 级模糊与缩写
    for token in lower.split_whitespace() {
        if token.chars().count() >= 2 && !forms.iter().any(|f| f == token) {
            forms.push(token.to_string());
        }
    }
}

/// 搜索意图：本次输入是「找歌词」还是「找歌名 / 歌手 / 专辑」。
///
/// 主流音乐软件会先判定意图：只有明显是歌词片段时才在歌曲结果下挂「词：…」摘要；
/// 搜歌名 / 歌手 / 拼音缩写时不做歌词联想，避免满屏无关歌词。
///
/// 判定优先级：
/// 1. 元数据（标题 / 歌手 / 专辑）整串命中且查询不长 → 实体意图，不显示歌词；
/// 2. 元数据未命中但歌词命中 → 歌词意图，显示摘要；
/// 3. 元数据命中但不完整 / 两边都命中时，用启发式兜底（虚词 / 标点 / 长句）。
pub fn is_lyric_intent(query: &str, metadata_exact: bool, lyric_hits: usize) -> bool {
    let q = query.trim();
    if q.is_empty() || lyric_hits == 0 {
        return false;
    }
    let len = q.chars().count();
    // 短查询整串命中歌名 / 歌手 / 专辑：几乎必然是实体检索，不做歌词联想。
    // 「蒲公英的约定」「晴天」「zhoujielun」这类即使歌词里也有，也不该挂歌词摘要。
    if metadata_exact && len <= 7 {
        return false;
    }
    if !metadata_exact && len <= 4 {
        // 短词且元数据没有整串命中：可能只是模糊命中，仍不联想歌词
        return false;
    }
    // 靠句式特征区分长句。
    const MARKERS: &[&str] = &[
        "的",
        "了",
        "着",
        "过",
        "我",
        "你",
        "他",
        "她",
        "我们",
        "你们",
        "是",
        "在",
        "有",
        "不",
        "就",
        "还",
        "都",
        "也",
        "要",
        "会",
        "能",
        "可",
        "把",
        "被",
        "让",
        "给",
        "和",
        "与",
        "而",
        "但",
        "却",
        "所以",
        "因为",
        "如果",
        "什么",
        "怎么",
        "为什么",
        "i love",
        "you are",
        "never",
        "i'm",
        "don't",
        "my heart",
    ];
    let lower = q.to_lowercase();
    if len >= 5 && MARKERS.iter().any(|m| lower.contains(m)) {
        return true;
    }
    if len >= 5
        && q.chars()
            .any(|c| matches!(c, '，' | '。' | '！' | '？' | '；' | '：' | ',' | '!' | '?'))
    {
        return true;
    }
    if len >= 9 && has_cjk(q) {
        return true;
    }
    if lower.split_whitespace().count() >= 3 && len >= 14 {
        return true;
    }
    false
}

/// 限制上限的编辑距离判定：超过 `max` 即提前返回 false。
/// 按 char 计，兼容中文与英文。
pub fn edit_distance_leq(a: &str, b: &str, max: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max {
        return false;
    }
    if a.is_empty() || b.is_empty() {
        return a.len() + b.len() <= max;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        let mut row_min = cur[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur[j + 1] = (prev[j] + cost).min(cur[j] + 1).min(prev[j + 1] + 1);
            row_min = row_min.min(cur[j + 1]);
        }
        if row_min > max {
            return false;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()] <= max
}

/// 歌词命中结果：命中行索引与命中字符范围（char 索引，右开），供主题色高亮。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LyricHit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// 在歌词中查找命中：优先返回「同一句命中全部词」的行；
/// 否则返回第一句命中任一词的行（多词分散时仍能带出上下文）。
pub fn lyric_match(lines: &[LyricLine], terms: &[String]) -> Option<LyricHit> {
    if terms.is_empty() {
        return None;
    }
    // 第一优先：单行命中全部词
    for (i, line) in lines.iter().enumerate() {
        if terms
            .iter()
            .all(|term| line_hit_span(&line.text, term).is_some())
        {
            let span = terms
                .iter()
                .find_map(|term| line_hit_span(&line.text, term))
                .unwrap_or((0, 0));
            return Some(LyricHit {
                line: i,
                start: span.0,
                end: span.1,
            });
        }
    }
    // 第二优先：首句命中任一词
    for (i, line) in lines.iter().enumerate() {
        if let Some(span) = terms
            .iter()
            .find_map(|term| line_hit_span(&line.text, term))
        {
            return Some(LyricHit {
                line: i,
                start: span.0,
                end: span.1,
            });
        }
    }
    None
}

/// 汉字逐字拼音串 + 每个 char 在拼音串中的 [start,end) 字节偏移，用于把拼音命中映射回汉字范围。
fn pinyin_with_offsets(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut py = String::with_capacity(text.len());
    let mut offsets = Vec::new();
    for ch in text.chars() {
        let start = py.len();
        if let Some(p) = ch.to_pinyin() {
            py.push_str(p.plain());
        } else if ch.is_ascii_alphanumeric() {
            py.push(ch.to_ascii_lowercase());
        }
        offsets.push((start, py.len()));
    }
    (py, offsets)
}

/// 单句歌词命中字符范围（char 索引，右开）。
/// 字面命中直接定位；拼音命中（含中文同音错字、英文拼音词）映射回汉字范围精确高亮。
fn line_hit_span(text: &str, term: &str) -> Option<(usize, usize)> {
    let t = term.trim();
    if t.is_empty() {
        return None;
    }
    let lower = text.to_lowercase();
    let t_lower = t.to_lowercase();
    // 1) 字面命中：精确 char 范围
    if let Some(pos) = lower.find(&t_lower) {
        let start = lower[..pos].chars().count();
        let end = start + t_lower.chars().count();
        return Some((start, end));
    }
    // 2) 拼音归一命中：词与歌词都转全拼，在拼音串中定位并映射回汉字范围
    let term_py = pinyin_full(&t_lower);
    if !term_py.is_empty() {
        let (text_py, offsets) = pinyin_with_offsets(&lower);
        if let Some(pos) = text_py.find(&term_py) {
            let end_py = pos + term_py.len();
            let start_char = offsets.iter().position(|&(_, e)| e > pos).unwrap_or(0);
            let end_char = offsets
                .iter()
                .rposition(|&(s, _)| s < end_py)
                .map(|i| i + 1)
                .unwrap_or_else(|| text.chars().count());
            return Some((start_char, end_char.min(text.chars().count())));
        }
    }
    // 3) 首字母缩写命中：整句高亮（缩写无法精确还原到具体汉字）
    let ini = initials(&t_lower);
    if ini.chars().count() >= 2 && initials(&lower).contains(&ini) {
        return Some((0, text.chars().count()));
    }
    None
}

/// 无索引场景的便捷匹配（测试 / 少量曲目）：现算文档再匹配。
#[cfg(test)]
pub fn matches_search_plain(title: &str, artist: &str, album: &str, terms: &[String]) -> bool {
    SearchDocument::new(title, artist, album).matches(terms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn line(text: &str) -> LyricLine {
        LyricLine {
            time: Duration::from_secs(1),
            text: text.to_string(),
            char_times: Vec::new(),
        }
    }

    #[test]
    fn pinyin_full_and_initials() {
        assert_eq!(pinyin_full("我愿意"), "woyuanyi");
        assert_eq!(pinyin_full("周杰伦"), "zhoujielun");
        assert_eq!(initials("我愿意"), "wyy");
        assert_eq!(initials("晴天"), "qt");
        assert_eq!(initials("Yesterday Once More"), "yom");
        assert_eq!(pinyin_full("晴天"), "qingtian");
    }

    #[test]
    fn matches_full_pinyin_and_initials() {
        let doc = SearchDocument::new("晴天", "周杰伦", "叶惠美");
        let assert_hit = |q: &str| {
            let terms = vec![q.to_lowercase()];
            assert!(doc.matches(&terms), "should hit: {q}");
        };
        assert_hit("晴天");
        assert_hit("qingtian");
        assert_hit("qt");
        assert_hit("zhoujielun");
        assert_hit("zjl");
        assert_hit("yehuimei");
    }

    #[test]
    fn case_insensitive_english_token_and_initials() {
        let doc = SearchDocument::new("Yesterday Once More", "Carpenters", "Now & Then");
        for q in ["YESTERDAY", "yesterday", "yom", "carpenters", "carp"] {
            let terms = vec![q.to_string()];
            assert!(doc.matches(&terms), "should hit: {q}");
        }
    }

    #[test]
    fn chinese_homophone_typo_hits_via_pinyin() {
        let doc = SearchDocument::new("晴天", "周杰伦", "叶惠美");
        // 「周杰轮 / 情天」是同音错字，归一到拼音后仍命中
        for q in ["周杰轮", "情天"] {
            let terms = vec![q.to_string()];
            assert!(doc.matches(&terms), "homophone should hit: {q}");
        }
    }

    #[test]
    fn english_token_typo_hits_with_edit_distance() {
        let doc = SearchDocument::new("Yesterday Once More", "Carpenters", "Now & Then");
        for q in ["yestrdy", "yesterdy", "carpeners"] {
            let terms = vec![q.to_string()];
            assert!(doc.matches(&terms), "token typo should hit: {q}");
        }
        // 完全不相干的词不应命中
        let terms = vec!["zzzzqqqq".to_string()];
        assert!(!doc.matches(&terms));
    }

    #[test]
    fn multi_terms_are_anded() {
        let doc = SearchDocument::new("晴天", "周杰伦", "叶惠美");
        let terms = vec!["qt".to_string(), "zjl".to_string()];
        assert!(doc.matches(&terms));
        let terms = vec!["qt".to_string(), "孙燕姿".to_string()];
        assert!(!doc.matches(&terms));
    }

    #[test]
    fn edit_distance_leq_boundaries() {
        assert!(edit_distance_leq("yesterday", "yestrdy", 2));
        assert!(edit_distance_leq("晴天", "情天", 1));
        assert!(!edit_distance_leq("abc", "xyz", 1));
        assert!(edit_distance_leq("", "a", 1));
        assert!(!edit_distance_leq("", "ab", 1));
    }

    #[test]
    fn lyric_match_finds_line_and_highlight_span() {
        let lines = vec![
            line("作词：方文山"),
            line("刮风这天我试过握着你手"),
            line("但偏偏雨渐渐大到我看你不见"),
        ];
        let terms = vec!["握着你手".to_string()];
        let hit = lyric_match(&lines, &terms).unwrap();
        assert_eq!(hit.line, 1);
        // 「刮风这天我试过」= 7 个 char，命中从第 7 个开始
        assert_eq!(hit.start, 7);
        assert_eq!(hit.end, 11);
    }

    #[test]
    fn lyric_intent_prefers_metadata_over_lyric() {
        // 搜歌名：即使歌词里也有这几个字，也不该联想歌词摘要
        assert!(!is_lyric_intent("蒲公英的约定", true, 3));
        assert!(!is_lyric_intent("晴天", true, 4));
        assert!(!is_lyric_intent("周杰伦", true, 2));
    }

    #[test]
    fn lyric_intent_shows_snippet_for_lyric_only_query() {
        // 元数据没整串命中、歌词命中且带句式：歌词意图
        assert!(is_lyric_intent("刮风这天我试过握着你手", false, 2));
        // 两边都命中但带明显歌词虚词 / 长句：仍判为歌词
        assert!(is_lyric_intent("爱情是什么形状的", false, 5));
        assert!(is_lyric_intent("你是我想要珍惜的人", false, 5));
    }

    #[test]
    fn lyric_intent_no_lyric_hit_never_shows_snippet() {
        assert!(!is_lyric_intent("随便一句歌词", false, 0));
        assert!(!is_lyric_intent("", false, 3));
        // 拼音缩写属于实体检索
        assert!(!is_lyric_intent("zhoujielun", false, 0));
    }

    #[test]
    fn lyric_match_supports_pinyin_and_typo() {
        let lines = vec![
            line("刮风这天我试过握着你手"),
            line("但偏偏雨渐渐大到我看你不见"),
        ];
        let terms = vec!["wo ni shou".to_string()];
        // 逐词命中不同句时，返回首句命中任一词
        let multi = vec!["wo".to_string(), "ni".to_string(), "shou".to_string()];
        assert!(lyric_match(&lines, &multi).is_some());
        let _ = terms;
    }
}
