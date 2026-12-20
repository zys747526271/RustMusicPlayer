use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LyricLine {
    pub time: Duration,
    pub text: String,
    /// 逐字时间轴：`char_times[i]` 是 `text` 第 i 个字符的开始时间。
    /// 只有增强 LRC（行内 `<mm:ss.xx>`）才会填充；为空表示没有逐字轴，不启用 KTV。
    pub char_times: Vec<Duration>,
}

fn parse_timestamp(raw: &str) -> Option<Duration> {
    let (min, rest) = raw.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let (sec, ms) = match rest.split_once('.') {
        Some((sec, frac)) => {
            let sec: u64 = sec.parse().ok()?;
            let mut padded = frac.to_string();
            while padded.len() < 3 {
                padded.push('0');
            }
            padded.truncate(3);
            (sec, padded.parse::<u64>().ok()?)
        }
        None => (rest.parse::<u64>().ok()?, 0),
    };
    Some(Duration::from_secs(min * 60 + sec) + Duration::from_millis(ms))
}

/// 解析 LRC 文本，忽略 [ar:...] 等元数据行，支持一行多时间戳。
pub fn parse_lrc(input: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw in input.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else { break };
            if let Some(t) = parse_timestamp(&after[..end]) {
                stamps.push(t);
            }
            rest = &after[end + 1..];
        }
        if stamps.is_empty() {
            continue;
        }
        let raw_text = rest.trim();
        // 增强 LRC：行内 `<mm:ss.cc>` 逐字时间戳。每个时间戳标记其后那一段文字
        // （通常一个字）的开始时间；解析成与 text 字符一一对应的时间数组。
        let (text, char_times) = parse_inline_timestamps(raw_text);

        for time in stamps {
            lines.push(LyricLine {
                time,
                text: text.clone(),
                char_times: char_times.clone(),
            });
        }
    }
    lines.sort_by_key(|line| line.time);
    lines.dedup_by(|a, b| a.time == b.time && a.text == b.text);
    lines
}

/// 解析行内 `<mm:ss.cc>` 逐字时间戳。返回（纯文本，每个字符的开始时间）。
/// 没有时间戳时 `char_times` 为空；有时间戳时长度与 `text.chars().count()` 一致。
fn parse_inline_timestamps(raw: &str) -> (String, Vec<Duration>) {
    if !raw.contains('<') {
        return (raw.to_string(), Vec::new());
    }
    // 每个元素：(字符, 该字符的时间)；标签后的文字用标签时间，其余沿用上一个时间
    let mut parts: Vec<(char, Duration)> = Vec::new();
    let mut current = Duration::ZERO;
    let mut has_tag = false;
    // 首个有效时间戳出现前已积累的字符数及其时间。标签前的首部文字（和声标记
    // 「(合)」、伴唱括号等）继承第一个时间戳而不是落在 0ms——否则行一激活
    // 它们就被瞬间染满，扫色看起来快人声半句。
    let mut leading_end = usize::MAX;
    let mut leading_time = Duration::ZERO;
    let mut scan = raw;
    while let Some(pos) = scan.find('<') {
        for ch in scan[..pos].chars() {
            parts.push((ch, current));
        }
        let rest = &scan[pos + 1..];
        let Some(end) = rest.find('>') else {
            for ch in scan[pos..].chars() {
                parts.push((ch, current));
            }
            scan = "";
            break;
        };
        if let Some(stamp) = parse_timestamp(&rest[..end]) {
            if !has_tag {
                leading_end = parts.len();
                leading_time = stamp;
            }
            current = stamp;
            has_tag = true;
        }
        scan = &rest[end + 1..];
    }
    if !scan.is_empty() {
        for ch in scan.chars() {
            parts.push((ch, current));
        }
    }
    if !has_tag {
        return (raw.to_string(), Vec::new());
    }
    let leading_count = leading_end.min(parts.len());
    for slot in parts.iter_mut().take(leading_count) {
        slot.1 = leading_time;
    }
    let text: String = parts.iter().map(|(ch, _)| *ch).collect();
    let times = parts.iter().map(|(_, t)| *t).collect();
    (text, times)
}

/// 二分查找当前时间点的歌词行下标。
pub fn active_index(lines: &[LyricLine], pos: Duration) -> Option<usize> {
    if lines.is_empty() || lines[0].time > pos {
        return None;
    }
    let mut lo = 0usize;
    let mut hi = lines.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if lines[mid].time <= pos {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo.checked_sub(1)
}

/// 每个字符的演唱区间 `[start, end)`（BetterLyrics 算法）。
///
/// 忠实逐字时间轴、不做任何收敛 / clamp / 停顿修正：
/// - 字符 `i` 的起点 = 该字的时间戳 `char_times[i]`；
/// - 终点 = 下一个字符的时间戳 `char_times[i+1]`，最后一个字符用 `line_end`；
/// - 连续共享同一时间戳的一串字符（如英文词 "OneRepublic"）视为一个音节，
///   在音节窗口内按字符数均分——`avgCharDuration = 音节时长 / 音节字数`，
///   与 BetterLyrics `LyricsLine.cs` 的 `avgCharDuration` 完全一致。
///
/// 这样扫色节奏直接由原始时间戳决定，不掺入任何启发式修正。
fn char_spans(line: &LyricLine, line_end: Duration) -> Vec<(Duration, Duration)> {
    let count = line.text.chars().count();
    if count == 0 || line.char_times.len() != count {
        return Vec::new();
    }
    let mut spans = Vec::with_capacity(count);
    let mut first = 0usize;
    while first < count {
        let start = line.char_times[first];
        let mut next = first + 1;
        while next < count && line.char_times[next] == start {
            next += 1;
        }
        // 音节终点 = 下一个音节起点；行末音节用本行结束时间（下一行时间戳）。
        let end = if next < count {
            line.char_times[next]
        } else {
            line_end.max(start)
        };
        let syllable_len = next - first;
        let avg = end.saturating_sub(start).div_f64(syllable_len as f64);
        for i in first..next {
            let char_start = start + avg.mul_f64((i - first) as f64);
            let char_end = char_start + avg;
            spans.push((char_start, char_end));
        }
        first = next;
    }
    spans
}

/// 逐字 KTV 进度：返回 `[0,1]` 表示当前行已唱到的字符位置（可为小数，
/// 小数部分是「正在唱的那个字」内的扫色进度）。
///
/// 采用 BetterLyrics 的直接均分算法：每个字符按 `[char_times[i], char_times[i+1])`
/// 的区间线性扫色，整行进度 = 已完成字符数 + 当前字符进度，除以总字符数。
/// 没有逐字轴（或时间轴与文本长度不一致）时返回 `None`。
pub fn word_progress(line: &LyricLine, pos: Duration, line_end: Duration) -> Option<f32> {
    let spans = char_spans(line, line_end);
    if spans.is_empty() {
        return None;
    }
    let mut filled = 0.0f32;
    for &(start, end) in &spans {
        if pos >= end {
            filled += 1.0;
        } else if pos >= start {
            let span_secs = end.saturating_sub(start).as_secs_f32();
            let progress = if span_secs > 0.0 {
                ((pos - start).as_secs_f32() / span_secs).clamp(0.0, 1.0)
            } else {
                1.0
            };
            filled += progress;
            break;
        } else {
            break;
        }
    }
    Some((filled / spans.len() as f32).clamp(0.0, 1.0))
}

/// 当前正在演唱的音节信息（供辉光 / 缩放等歌词效果使用）。
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveSyllable {
    /// 音节首字符下标（含）
    pub start_char: usize,
    /// 音节末字符下标（不含）
    pub end_char: usize,
    /// 音节时长（毫秒）
    pub duration_ms: f32,
    /// 音节内进度 0~1
    pub progress: f32,
}

/// 取当前时刻所在音节；普通 LRC 没有逐字轴时，把整行视为一个长音节。
pub fn active_syllable(
    line: &LyricLine,
    pos: Duration,
    line_end: Duration,
) -> Option<ActiveSyllable> {
    let count = line.text.chars().count();
    if count == 0 {
        return None;
    }
    if line.char_times.len() == count {
        let mut first = 0usize;
        while first < count {
            let start = line.char_times[first];
            let mut next = first + 1;
            while next < count && line.char_times[next] == start {
                next += 1;
            }
            let end = if next < count {
                line.char_times[next]
            } else {
                line_end.max(start)
            };
            if pos < end || next == count {
                let dur = end.saturating_sub(start).as_secs_f32() * 1000.0;
                let progress = if dur > 0.0 {
                    (pos.saturating_sub(start).as_secs_f32() * 1000.0 / dur).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return Some(ActiveSyllable {
                    start_char: first,
                    end_char: next,
                    duration_ms: dur.max(1.0),
                    progress,
                });
            }
            first = next;
        }
        return None;
    }
    let dur = line_end.saturating_sub(line.time).as_secs_f32() * 1000.0;
    let progress = if dur > 0.0 {
        (pos.saturating_sub(line.time).as_secs_f32() * 1000.0 / dur).clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some(ActiveSyllable {
        start_char: 0,
        end_char: count,
        duration_ms: dur.max(1.0),
        progress,
    })
}

/// 歌词布局中的一行：真实歌词行，或独立占一行的间奏呼吸点行。
#[derive(Clone, Debug, PartialEq)]
pub struct DisplayRow {
    /// 真实歌词行下标；`None` 表示间奏呼吸点独立行。
    pub real: Option<usize>,
    /// 该行开始成为「当前行」的时间。
    pub start: Duration,
}

/// 估算某行歌词的人声结束时刻（用于判断其后是否存在长间奏）。
fn vocal_end_estimate(line: &LyricLine, next_start: Option<Duration>) -> Duration {
    let chars = line.text.chars().count().max(1);
    let sung_est = if let Some(last) = line.char_times.last() {
        last.saturating_sub(line.time) + Duration::from_millis(900)
    } else {
        Duration::from_millis((chars as f32 * 380.0).clamp(1500.0, 4500.0) as u64)
    };
    let mut end = line.time + sung_est;
    if let Some(next) = next_start {
        end = end.min(next);
    }
    end
}

/// 构造带「间奏呼吸点独立行」的显示行序列。
///
/// - 关闭时与真实歌词一一对应，保持旧行为；
/// - 开启时在开头长间奏、两行之间的长间奏以及末尾长尾奏中各插入一个 `real=None`
///   的独立行，参与滚动居中、上下行间距与横竖排布局。
pub fn build_display_rows(
    lines: &[LyricLine],
    enabled: bool,
    min_ms: u64,
    track_duration: Option<Duration>,
) -> Vec<DisplayRow> {
    if !enabled || min_ms == 0 {
        return lines
            .iter()
            .enumerate()
            .map(|(i, l)| DisplayRow {
                real: Some(i),
                start: l.time,
            })
            .collect();
    }
    let min = Duration::from_millis(min_ms);
    let mut rows = Vec::with_capacity(lines.len() + 3);
    let Some(first) = lines.first() else {
        return rows;
    };
    // 开头长间奏：从 0 开始就是呼吸点行，首行歌词到来后切换。
    if first.time >= min && first.time > Duration::ZERO {
        rows.push(DisplayRow {
            real: None,
            start: Duration::ZERO,
        });
    }
    for (i, line) in lines.iter().enumerate() {
        rows.push(DisplayRow {
            real: Some(i),
            start: line.time,
        });
        let next_start = lines.get(i + 1).map(|l| l.time).or(track_duration);
        let Some(next) = next_start else { continue };
        let vocal_end = vocal_end_estimate(line, Some(next));
        if next > vocal_end && next.saturating_sub(vocal_end) >= min {
            rows.push(DisplayRow {
                real: None,
                start: vocal_end,
            });
        }
    }
    rows
}

/// 当前时刻对应的显示行下标（含间奏呼吸点行）。
pub fn active_display_index(rows: &[DisplayRow], pos: Duration) -> usize {
    if rows.is_empty() {
        return 0;
    }
    let idx = rows.partition_point(|r| r.start <= pos);
    idx.saturating_sub(1).min(rows.len() - 1)
}

/// 当前正在唱的字符及其演唱区间：`(字符下标, 起点, 终点)`。
/// 供进度条 / 回归测试定位当前字；生产扫色统一走 [`word_progress`]。
#[allow(dead_code)]
pub fn word_span(
    line: &LyricLine,
    pos: Duration,
    line_end: Duration,
) -> Option<(usize, Duration, Duration)> {
    let spans = char_spans(line, line_end);
    if spans.is_empty() {
        return None;
    }
    let index = spans
        .iter()
        .rposition(|&(start, _)| start <= pos)
        .unwrap_or(0);
    let (start, end) = spans[index];
    Some((index, start, end))
}

/// 歌词文本是否带逐字时间轴。缓存升级时用它区分旧版普通 LRC 与增强 LRC。
pub fn has_word_timeline(text: &str) -> bool {
    parse_lrc(text)
        .iter()
        .any(|line| !line.char_times.is_empty())
}

/// 去掉增强 LRC 的行内 `<mm:ss.mmm>` 标签，只用于匹配窗口的纯文本预览。
/// 播放器仍使用原始文本解析 KTV，不能把返回值写回曲库。
pub fn strip_inline_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let Some(close_offset) = rest[open..].find('>') else {
            out.push_str(&rest[open..]);
            return out;
        };
        rest = &rest[open + close_offset + 1..];
    }
    out.push_str(rest);
    out
}

/// 歌词视图模型：把「中心行显著大、其余行统一大小并按距离渐虚」的规则做成纯函数，
/// 播放页与设置预览共用，避免两处各写一套魔法数字。
pub mod view {
    /// 字号占比：只有视觉中心行放大（0.68），其余行一律用固定字号（0.36）。
    ///
    /// 为什么不让普通行字号随距离渐变：字号一旦跟着平滑滚动的 `position` 连续变化，
    /// egui 会为每个新字号重新 shaping、把中文栅格化进字体图集；图集很快撑到 80%
    /// 触发整体清空重建，滚动时周期性「卡一下」。两档固定字号让字形/galley 缓存长期命中。
    /// 上下行的层次感改由 `visibility` 的渐隐 + 虚化提供。
    /// 若将来换用支持字形缩放的渲染引擎（如 SDF / 预烘焙字形），可恢复渐变字号方案，
    /// 详见 docs/PERFORMANCE_REPORT.md 的「歌词字号方案取舍」。
    pub fn font_size(line_h: f32, distance: f32, active: bool, scale: f32) -> f32 {
        let _ = distance; // 保留参数以兼容预览/调用方；字号不再依赖距离
        let ratio = if active { 0.68 } else { 0.36 };
        ((line_h * ratio * scale.clamp(0.7, 1.6)).max(9.0)).round()
    }

    /// 行的可见度与虚化强度：`edge` 是上下边缘淡出系数，`strength` 是用户设置的虚化量。
    /// 当前行始终清晰；其它行按距离逐渐变淡、变糊，形成景深。
    pub fn visibility(distance: f32, edge: f32, strength: f32, active: bool) -> (f32, f32) {
        if active {
            return (edge.clamp(0.0, 1.0), 0.0);
        }
        let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
        let blur = (strength.clamp(0.0, 1.0) * (0.25 + 0.75 * distance.min(3.0) / 3.0)).min(1.0);
        let alpha = edge.clamp(0.0, 1.0) * (0.22 + 0.78 * fade) * (1.0 - 0.45 * blur);
        (alpha.clamp(0.0, 1.0), blur)
    }

    /// 临界阻尼弹簧：歌词行上下移动时先加速再缓慢落位，比线性插值更贴近
    /// Salt Player 那种「滑过去」的手感。dt 由调用方钳制，避免大跳帧发散。
    pub fn spring_step(position: f32, velocity: f32, target: f32, dt: f32) -> (f32, f32) {
        let dt = dt.clamp(0.0, 0.05);
        let stiffness = 120.0_f32;
        let damping = 2.0 * stiffness.sqrt();
        let accel = (target - position) * stiffness - velocity * damping;
        let velocity = (velocity + accel * dt).clamp(-80.0, 80.0);
        (position + velocity * dt, velocity)
    }

    /// 指数错峰滚动：中心行先动，越远的行跟随越慢，形成 BetterLyrics 那种
    /// 逐层展开的流动感。`velocity` 是弹簧的行/秒速度，静止时返回 0。
    pub fn stagger_lag(distance: f32, velocity: f32, line_h: f32) -> f32 {
        let follow = 1.0 - (-distance.abs() * 0.55).exp();
        (velocity.clamp(-40.0, 40.0) / 40.0) * follow * line_h * 0.16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_lrc() {
        let parsed = parse_lrc("[00:12.34]第一句\n[01:05]第二句\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].time, Duration::from_millis(12_340));
        assert_eq!(parsed[0].text, "第一句");
        assert_eq!(parsed[1].time, Duration::from_secs(65));
    }

    #[test]
    fn skips_metadata_and_handles_multi_stamp() {
        let parsed = parse_lrc("[ar:陈奕迅]\n[ti:可以了]\n[00:01.00][00:03.00]重复的歌词\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].time, Duration::from_secs(1));
        assert_eq!(parsed[1].time, Duration::from_secs(3));
        assert!(parsed.iter().all(|l| l.text == "重复的歌词"));
    }

    #[test]
    fn parses_inline_word_timestamps() {
        let parsed = parse_lrc("[00:10.00]<00:10.00>我<00:10.50>爱<00:11.00>你");
        assert_eq!(parsed.len(), 1);
        let line = &parsed[0];
        assert_eq!(line.text, "我爱你");
        assert_eq!(line.char_times.len(), 3);
        assert_eq!(line.char_times[0], Duration::from_millis(10_000));
        assert_eq!(line.char_times[1], Duration::from_millis(10_500));
        assert_eq!(line.char_times[2], Duration::from_millis(11_000));
        let line_end = Duration::from_secs(12);
        // 10.25 处于「我」(10.00) 与「爱」(10.50) 的中点，应刷到半个字，
        // 而不是等 10.50 才整字跳色。
        assert!(
            (word_progress(line, Duration::from_millis(10_250), line_end).unwrap() - 1.0 / 6.0)
                .abs()
                < 0.001
        );
        assert_eq!(
            word_progress(line, Duration::from_millis(10_500), line_end),
            Some(1.0 / 3.0)
        );
        // 行末字「你」(11.00) 跟随真实演唱间隔到行尾 12.00（前字「爱」500ms×2=1000ms
        // 上限 ≥ 真实 1000ms，故完整保留）。全程渐进，不提前满色、也不瞬间满色。
        let p1125 = word_progress(line, Duration::from_millis(11_250), line_end).unwrap();
        assert!(
            p1125 > 2.0 / 3.0 && p1125 < 1.0,
            "行末字应有渐进拖音: {p1125}"
        );
        // 11.90 仍未满色（progress≈0.967）——扫色跟着歌声走到行尾，而非提前到头。
        let p1190 = word_progress(line, Duration::from_millis(11_900), line_end).unwrap();
        assert!(p1190 > 0.9 && p1190 < 1.0, "行末字不应提前满色: {p1190}");
        // 行尾 12.00 恰好满色。
        assert_eq!(
            word_progress(line, Duration::from_secs(12), line_end),
            Some(1.0)
        );
    }

    #[test]
    fn plain_lrc_has_no_word_timeline() {
        let parsed = parse_lrc("[00:10.00]普通歌词");
        assert!(parsed[0].char_times.is_empty());
        assert_eq!(
            word_progress(&parsed[0], Duration::from_secs(11), Duration::from_secs(15)),
            None
        );
    }

    #[test]
    fn active_line_is_larger_and_other_lines_share_one_size() {
        let active = view::font_size(80.0, 0.0, true, 1.0);
        let adjacent = view::font_size(80.0, 1.0, false, 1.0);
        let far = view::font_size(80.0, 3.0, false, 1.0);
        assert!(active > adjacent * 1.5, "{active} vs {adjacent}");
        // 非中心行统一字号，不随距离变化——只有中心行放大。
        assert_eq!(adjacent, far, "非中心行应共用同一字号");
    }

    #[test]
    fn blur_grows_with_distance_and_active_line_stays_sharp() {
        let (alpha, blur) = view::visibility(3.0, 1.0, 1.0, false);
        let (near_alpha, near_blur) = view::visibility(1.0, 1.0, 1.0, false);
        assert!(blur > near_blur);
        assert!(alpha < near_alpha);
        assert_eq!(view::visibility(3.0, 1.0, 1.0, true), (1.0, 0.0));
    }

    /// 构造带逐字时间戳的一行：每个 (字, 起点ms) 合成 `<mm:ss.mmm>字`。
    fn line_from_chars(line_ms: u64, pairs: &[(char, u64)]) -> LyricLine {
        let mut raw = format!(
            "[{:02}:{:02}.{:03}]",
            line_ms / 60_000,
            (line_ms / 1_000) % 60,
            line_ms % 1_000
        );
        for (ch, ms) in pairs {
            raw.push_str(&format!(
                "<{:02}:{:02}.{:03}>{}",
                ms / 60_000,
                (ms / 1_000) % 60,
                ms % 1_000,
                ch
            ));
        }
        parse_lrc(&raw).into_iter().next().unwrap()
    }

    /// 统计某个字符在整行时间跨度内被 KTV 判定为「正在扫色」的毫秒数。
    fn sweep_ms(line: &LyricLine, char_index: usize, line_end_ms: u64) -> u64 {
        let start_ms = line.time.as_millis() as u64;
        let end = Duration::from_millis(line_end_ms);
        let count = line.text.chars().count();
        (start_ms..line_end_ms)
            .filter(|&ms| {
                word_progress(line, Duration::from_millis(ms), end)
                    .map(|p| (p * count as f32) as usize == char_index)
                    .unwrap_or(false)
            })
            .count() as u64
    }

    #[test]
    fn clause_space_does_not_freeze_previous_character() {
        // 复刻真实缓存：「任性过 自弃过 跌低过」，分句末字与后面的空格共享时间戳。
        // 分句末字既不能瞬间满色，也不能吞掉整段停顿而拖得飞慢——应与前字节奏相当。
        let pairs = [
            ('任', 0),
            ('性', 351),
            ('过', 666),
            (' ', 666),
            ('自', 1476),
            ('弃', 1808),
            ('过', 2195),
            (' ', 2195),
            ('跌', 2930),
            ('低', 3323),
            ('过', 3784),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = 6000;
        // BetterLyrics 忠实时间戳：分句末字「过」(666) 与空格共享时间戳，
        // 到下一音节「自」(1476) 共 810ms，按 2 字符均分 ≈405ms/字。
        // 末字严格用均分后的真实间隔，前字「性」= 666-351 = 315ms。
        let last = sweep_ms(&line, 2, line_end);
        let prev = sweep_ms(&line, 1, line_end);
        assert!(
            (390..=420).contains(&last),
            "分句末字[2]应按均分真实间隔≈405ms: {last}ms"
        );
        assert_eq!(prev, 315, "前字[1]「性」应严格用真实间隔 315ms");
        // 分句首字「自」1476→1808 = 332ms，严格按真实间隔。
        let zi = sweep_ms(&line, 4, line_end);
        assert_eq!(zi, 332, "分句首字「自」应严格用真实间隔 332ms");
    }

    #[test]
    fn space_after_clause_end_keeps_last_word_sweep() {
        // 复刻真实缓存：「红尘内不孤单 长长路伴你行」，「单」后紧跟同时间戳空格。
        let pairs = [
            ('红', 0),
            ('尘', 277),
            ('内', 624),
            ('不', 918),
            ('孤', 1334),
            ('单', 1821),
            (' ', 1821),
            ('长', 2871),
            ('长', 3294),
            ('路', 3597),
            ('伴', 3987),
            ('你', 4376),
            ('行', 4859),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = 6000;
        // BetterLyrics 忠实时间戳：分句末字「单」+空格共享 1821ms，到「长」2871
        // 共 1050ms 均分 525ms/字；前字「孤」1334→1821 = 487ms。
        let (dan, gu) = (sweep_ms(&line, 5, line_end), sweep_ms(&line, 4, line_end));
        assert!(
            (510..=540).contains(&dan),
            "分句末字「单」应按均分真实间隔≈525ms: {dan}ms"
        );
        assert_eq!(gu, 487, "前字「孤」应严格用真实间隔 487ms");
        // 行末「行」4859→6000 = 1141ms，完整保留真实间隔（不设 900ms 硬上限）。
        let xing = sweep_ms(&line, 12, line_end);
        assert!(
            (1120..=1160).contains(&xing),
            "行末字「行」应完整用真实间隔≈1141ms: {xing}ms"
        );
    }

    #[test]
    fn word_span_covers_last_character_until_line_end() {
        let parsed = parse_lrc("[00:10.00]<00:10.00>我<00:10.50>爱<00:11.00>你");
        let line = &parsed[0];
        let end = Duration::from_secs(12);
        assert_eq!(
            word_span(line, Duration::from_millis(10_100), end),
            Some((
                0,
                Duration::from_millis(10_000),
                Duration::from_millis(10_500)
            ))
        );
        // 行末字跟随真实演唱间隔到行尾 12.00：前字「爱」500ms×2=1000ms 上限
        // 不小于真实 1000ms，故扫色区间为 11.00~12.00。全程渐进，不提前满色。
        assert_eq!(
            word_span(line, Duration::from_millis(11_800), end),
            Some((
                2,
                Duration::from_millis(11_000),
                Duration::from_millis(12_000)
            ))
        );
    }

    #[test]
    fn same_timestamp_word_sweeps_across_its_chars() {
        // QRC / KRC 按「词」打点：OneRepublic 11 个字符（含词后空格 12 个）
        // 共享起点 0，下一词 509ms 才出现。旧逻辑按字符逐个判断，行一激活
        // 整个词瞬间染满、扫色领先人声整整一个词；词组模型把词的演唱窗口
        // 在词内字符间顺序铺开，扫色跟着歌声走。
        let pairs = [
            ('O', 0),
            ('n', 0),
            ('e', 0),
            ('R', 0),
            ('e', 0),
            ('p', 0),
            ('u', 0),
            ('b', 0),
            ('l', 0),
            ('i', 0),
            ('c', 0),
            (' ', 0),
            ('-', 509),
            (' ', 509),
            ('S', 560),
            ('t', 560),
            ('a', 560),
            ('r', 560),
            ('s', 560),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = Duration::from_millis(2000);
        let progress = |ms: u64| word_progress(&line, Duration::from_millis(ms), line_end).unwrap();
        // 行起点：一个字都不该被提前染上（旧实现在 0ms 就染满 12 个字符）。
        assert_eq!(progress(0), 0.0);
        // 词唱到一半（250/509ms）：扫光停在词内一半处，而不是已经越过整词。
        let mid = progress(250);
        assert!(
            mid > 5.0 / 19.0 && mid < 6.0 / 19.0,
            "词唱到一半扫光应停在词内（5~6 字），实际 {mid}"
        );
        // 词唱完那一刻：OneRepublic 与空格满色，扫光停在「-」的字形左缘
        // （新词组 within=0，自身尚未染色）。
        assert_eq!(progress(509), 12.0 / 19.0);
        let dash_mid = progress(534);
        assert!(
            dash_mid > 12.0 / 19.0 && dash_mid < 13.0 / 19.0,
            "「-」应有自己的扫色区间，实际 {dash_mid}"
        );
        // 「- 」唱完满色，进度落到 Stars 词组首字符（下标 14）。
        assert_eq!(progress(560), 14.0 / 19.0);
        // 行末词 Stars（6 字符共享 560ms）按 BetterLyrics 字内均分，
        // 区间 [560, 2000)÷6 ≈ 240ms/字：700ms 时渐进了第一个字，未提前满色。
        let tail = progress(700);
        assert!(
            tail > 14.0 / 19.0 && tail < 16.0 / 19.0,
            "行末词应字内均分渐进扫色: {tail}"
        );
        assert_eq!(progress(2000), 1.0);
    }

    #[test]
    fn sweep_holds_through_clause_pause() {
        // 分句末字「过」+同时间戳空格收敛到 666+630=1296ms 满色，
        // 之后到下一分句「自」@1476 是句间停顿：扫色必须停在满色等待，
        // 不能提前渗进下一句的第一个字。
        let pairs = [
            ('任', 0),
            ('性', 351),
            ('过', 666),
            (' ', 666),
            ('自', 1476),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = Duration::from_millis(3000);
        let progress = |ms: u64| word_progress(&line, Duration::from_millis(ms), line_end).unwrap();
        assert_eq!(progress(666), 2.0 / 5.0);
        // BetterLyrics 忠实时间戳：「过」+空格共享 666ms，区间到下一音节 1476ms，
        // 两字符均分 405ms/字。「过」在 [666,1071) 渐进，「空格」在 [1071,1476) 渐进。
        let sweeping = progress(900);
        assert!(
            sweeping > 2.0 / 5.0 && sweeping < 3.0 / 5.0,
            "分句末字应按真实间隔渐进扫色，实际 {sweeping}"
        );
        // BetterLyrics 忠实时间戳：该音节（过+空格）区间到 1476ms 结束，
        // 期间空格字符持续扫色，1475ms 时 progress 已接近 4/5（空格几乎满）。
        // 不设"停顿停满色"的旧语义——时间戳说到几时就唱到几时。
        let near_end = progress(1475);
        assert!(
            near_end > 3.9 / 5.0 && near_end <= 4.0 / 5.0,
            "音节末应渐进到满: {near_end}"
        );
        // 下一分句起唱（1476ms）才进入第 5 个字符。
        assert_eq!(progress(1476), 4.0 / 5.0);
    }

    #[test]
    fn text_before_first_tag_joins_first_tag_time() {
        // 行首无标签的首部文字（和声标记、伴唱括号）继承第一个时间戳，
        // 而不是落在 0ms 被行一激活就瞬间染满。
        let parsed = parse_lrc("[00:10.00](合)<00:10.50>唱");
        assert_eq!(parsed[0].text, "(合)唱");
        assert_eq!(
            parsed[0].char_times,
            vec![
                Duration::from_millis(10_500),
                Duration::from_millis(10_500),
                Duration::from_millis(10_500),
                Duration::from_millis(10_500),
            ]
        );
    }

    #[test]
    fn trailing_word_uses_real_timestamp_span() {
        // 复刻真实缓存「途人长嗟短叹 礼貌里笑面也短暂」：分句末字后跟同时间戳空格。
        // BetterLyrics 忠实时间戳、不做末字收敛：末字区间 = 相邻时间戳真实间隔，
        // 共享时间戳的音节内均分。故末字可能"吞掉"整段停顿（这是算法的预期行为，
        // 与旧版"末字收敛"启发式相反，见方案 §1.4 风险提示）。
        let pairs = [
            ('途', 0),
            ('人', 281),
            ('长', 623),
            ('嗟', 1006),
            ('短', 1476),
            ('叹', 1890),
            (' ', 1890),
            ('礼', 2868),
            ('貌', 3143),
            ('里', 3358),
            ('笑', 3602),
            ('面', 4019),
            ('也', 4211),
            ('短', 4464),
            ('暂', 4954),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = 6039; // 下一行时间戳，末字后约 1 秒停顿
        // BetterLyrics 忠实时间戳：分句末字「叹」+空格共享 1890ms，到「礼」2868
        // 共 978ms 均分 489ms/字；前字「短」1476→1890 = 414ms。
        let tan = sweep_ms(&line, 5, line_end);
        let duan = sweep_ms(&line, 4, line_end);
        assert!(
            (470..=510).contains(&tan),
            "分句末字「叹」应按均分真实间隔≈489ms: {tan}ms"
        );
        assert_eq!(duan, 414, "前字「短」应严格用真实间隔 414ms");
        // 行末字「暂」4954→6039 = 1085ms，完整吞掉行尾停顿（算法预期，不做收敛）。
        let zan = sweep_ms(&line, 14, line_end);
        assert!(
            (1060..=1100).contains(&zan),
            "行末字「暂」应完整用真实间隔≈1085ms: {zan}ms"
        );
        // 段首字「礼」2868→3143 = 275ms，严格按真实间隔。
        let li = sweep_ms(&line, 7, line_end);
        assert_eq!(li, 275, "段首字「礼」应严格用真实间隔 275ms");
    }

    #[test]
    fn last_word_sweep_follows_real_interval_not_fixed_factor() {
        // 用户核心诉求（2026-12-19）：「字还没唱就扫过去了」。
        // 复刻真实缓存「红尘内不孤单 长长路伴你行」：分句末字「单」@1821，
        // 下一分句首字「长」@2871，真实演唱间隔 1050ms。旧的固定系数方案
        // （前字 487ms × 1.4 = 682ms）让扫色提前 368ms 满色——颜色跑到歌声前面。
        // 新方案「真实间隔优先」应让「单」扫色接近 1050ms（上限前字×2=974ms），
        // 大幅缩小提前量；同时行末「行」也不再被 900ms 硬上限截断。
        let pairs = [
            ('红', 0),
            ('尘', 277),
            ('内', 624),
            ('不', 918),
            ('孤', 1334),
            ('单', 1821),
            (' ', 1821),
            ('长', 2871),
            ('长', 3294),
            ('路', 3597),
            ('伴', 3987),
            ('你', 4376),
            ('行', 4859),
        ];
        let line = line_from_chars(0, &pairs);
        let line_end = 5959; // 真实缓存：下一行时间戳
        let dan = sweep_ms(&line, 5, line_end);
        // BetterLyrics 忠实时间戳：「单」+空格共享 1821ms，到下一音节 2871ms
        // 共 1050ms，按字符均分 525ms/字。「单」严格用均分后的真实间隔，
        // 不做任何"前字×系数"或"末字收敛"，也不提前满色。
        assert!(
            (500..=540).contains(&dan),
            "分句末字「单」应按真实间隔均分(约525ms)，实测 {dan}ms"
        );
        // 行末「行」到 line_end 共 1100ms（单字符区间），完整保留真实间隔。
        let xing = sweep_ms(&line, 12, line_end);
        assert!(
            (1080..=1120).contains(&xing),
            "行末字「行」应完整用真实间隔(约1100ms)，实测 {xing}ms"
        );
        // 普通字仍严格按真实间隔扫色，不受末字逻辑影响。
        let chang = sweep_ms(&line, 7, line_end);
        assert_eq!(chang, 423, "段首字「长」应严格用真实间隔 423ms");
    }

    #[test]
    fn font_size_is_quantized_and_distance_independent() {
        // 字号必须落在整数像素上且非中心行不随距离变化：连续/多档字号会让 egui
        // 每帧重新 shaping 并栅格化中文，撑满字形图集后整体重建，造成滚动掉帧。
        let first = view::font_size(70.0, 0.0, false, 1.0);
        assert_eq!(first, first.round(), "字号未量化: {first}");
        for step in 0..=600 {
            let distance = step as f32 / 100.0; // 0.00 ..= 6.00，模拟平滑滚动
            let size = view::font_size(70.0, distance, false, 1.0);
            assert_eq!(size, size.round(), "distance={distance} 字号未量化: {size}");
            assert_eq!(
                size, first,
                "distance={distance} 非中心行字号不应随距离变化"
            );
        }
    }

    #[test]
    fn stagger_lag_is_zero_at_center_and_grows_with_distance() {
        assert_eq!(view::stagger_lag(0.0, 20.0, 70.0), 0.0);
        let near = view::stagger_lag(1.0, 20.0, 70.0);
        let far = view::stagger_lag(3.0, 20.0, 70.0);
        assert!(near > 0.0 && far > near);
        assert_eq!(view::stagger_lag(3.0, 0.0, 70.0), 0.0);
    }

    #[test]
    fn spring_converges_without_overshooting_far() {
        let (mut pos, mut vel) = (0.0_f32, 0.0_f32);
        for _ in 0..180 {
            (pos, vel) = view::spring_step(pos, vel, 4.0, 1.0 / 60.0);
        }
        assert!((pos - 4.0).abs() < 0.01, "弹簧应收敛到目标行，实际 {pos}");
        assert!(pos < 4.2, "不应大幅越过目标行，实际 {pos}");
    }

    #[test]
    fn word_timeline_detection_and_preview_stripping() {
        let word = "[00:01.00]<00:01.00>我<00:01.50>爱";
        assert!(has_word_timeline(word));
        assert!(!has_word_timeline("[00:01.00]普通歌词"));
        assert_eq!(strip_inline_tags(word), "[00:01.00]我爱");
    }

    #[test]
    fn active_syllable_tracks_word_groups_and_plain_fallback() {
        let parsed = parse_lrc("[00:10.00]<00:10.00>One<00:10.50>Two<00:11.50>你");
        let line = &parsed[0];
        let end = Duration::from_secs(13);
        // "One" 是共享同一时间戳的音节（10.00~10.50）
        let s = active_syllable(line, Duration::from_millis(10_250), end).unwrap();
        assert_eq!((s.start_char, s.end_char), (0, 3));
        assert!((s.duration_ms - 500.0).abs() < 1.0);
        assert!((s.progress - 0.5).abs() < 0.01);
        // "Two"（10.50~11.50）
        let s = active_syllable(line, Duration::from_millis(11_000), end).unwrap();
        assert_eq!((s.start_char, s.end_char), (3, 6));
        assert!((s.duration_ms - 1000.0).abs() < 1.0);
        // 普通 LRC：整行作为一个音节
        let plain = parse_lrc("[00:10.00]普通歌词").remove(0);
        let s = active_syllable(&plain, Duration::from_secs(12), Duration::from_secs(14)).unwrap();
        assert_eq!((s.start_char, s.end_char), (0, 4));
        assert!((s.duration_ms - 4000.0).abs() < 1.0);
        assert!((s.progress - 0.5).abs() < 0.01);
    }

    #[test]
    fn gap_rows_are_independent_display_rows_and_support_trailing_gap() {
        let lines = parse_lrc("[00:00.00]第一句歌词\n[00:12.00]第二句\n");
        let rows = build_display_rows(&lines, true, 6000, None);
        // 行、间奏点、下一行：间奏点是独立的一行。
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].real, Some(0));
        assert_eq!(rows[1].real, None);
        assert_eq!(rows[2].real, Some(1));
        assert_eq!(rows[1].start, Duration::from_millis(1900));
        assert_eq!(active_display_index(&rows, Duration::from_secs(1)), 0);
        assert_eq!(active_display_index(&rows, Duration::from_secs(5)), 1);
        assert_eq!(active_display_index(&rows, Duration::from_secs(12)), 2);
        // 阈值大于间隔时不插入呼吸点行。
        let rows_no_gap = build_display_rows(&lines, true, 12000, None);
        assert_eq!(rows_no_gap.len(), 2);
        assert_eq!(
            active_display_index(&rows_no_gap, Duration::from_secs(5)),
            0
        );
        // 开头长前奏。
        let intro = parse_lrc("[00:08.00]第一句\n");
        let rows = build_display_rows(&intro, true, 6000, None);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].real, None);
        assert_eq!(active_display_index(&rows, Duration::from_secs(1)), 0);
        assert_eq!(active_display_index(&rows, Duration::from_secs(9)), 1);
        // 末尾长尾奏（已知歌曲时长时）也给出独立呼吸点行。
        let outro = parse_lrc("[00:00.00]归期\n");
        let rows = build_display_rows(&outro, true, 6000, Some(Duration::from_secs(30)));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].real, None);
        assert_eq!(active_display_index(&rows, Duration::from_secs(20)), 1);
        // 关闭时保持一一对应。
        let plain = build_display_rows(&lines, false, 6000, None);
        assert_eq!(plain.len(), 2);
    }

    #[test]
    fn active_index_boundaries() {
        let lines = parse_lrc("[00:01.00]A\n[00:02.00]B\n[00:03.00]C\n");
        assert_eq!(active_index(&lines, Duration::from_millis(500)), None);
        assert_eq!(active_index(&lines, Duration::from_secs(1)), Some(0));
        assert_eq!(active_index(&lines, Duration::from_millis(2_999)), Some(1));
        assert_eq!(active_index(&lines, Duration::from_secs(10)), Some(2));
    }
}
