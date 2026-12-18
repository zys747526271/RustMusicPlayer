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

/// 逐字 KTV 进度：返回 `[0,1]` 表示当前行已唱到第几个字符。
/// `line_end` 是本行结束时间（通常是下一行时间戳），用来给「最后一个字」一个
/// 真实的演唱区间——否则一旦越过末字起点就会瞬间跳到满色（用户反馈的
/// 「扫到最后一个字瞬间满色再切下一句」）。没有逐字轴时返回 `None`。
pub fn word_progress(line: &LyricLine, pos: Duration, line_end: Duration) -> Option<f32> {
    let (index, start, end) = word_span(line, pos, line_end)?;
    let count = line.text.chars().count();
    let span = end.saturating_sub(start).as_secs_f32();
    let within = if span > 0.0 {
        pos.saturating_sub(start).as_secs_f32() / span
    } else {
        1.0
    };
    Some((index as f32 + within.clamp(0.0, 1.0)) / count as f32)
}

/// 当前正在唱的字及其真实时间区间：`(字下标, 起点, 终点)`。
/// 末字用下一行时间作为终点，保证最后一个字也有完整的演唱区间，扫色不会提前跳满。
pub fn word_span(
    line: &LyricLine,
    pos: Duration,
    line_end: Duration,
) -> Option<(usize, Duration, Duration)> {
    if line.char_times.is_empty() || line.text.is_empty() {
        return None;
    }
    let count = line.text.chars().count();
    if count != line.char_times.len() {
        return None;
    }
    let mut started = 0usize;
    while started < count && line.char_times[started] <= pos {
        started += 1;
    }
    let index = started.saturating_sub(1).min(count - 1);
    let start = line.char_times[index];
    let end = if started < count {
        line.char_times[started]
    } else {
        line_end.max(start + Duration::from_millis(60))
    };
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
        // 末字「你」(11.00) 在 [11.00, 12.00] 区间内平滑扫过：11.50 只到 5/6，
        // 不再一越过末字起点就瞬间满色。
        assert!(
            (word_progress(line, Duration::from_millis(11_500), line_end).unwrap() - 5.0 / 6.0)
                .abs()
                < 0.001
        );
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
        assert_eq!(
            word_span(line, Duration::from_millis(11_800), end),
            Some((2, Duration::from_millis(11_000), end))
        );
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
    fn active_index_boundaries() {
        let lines = parse_lrc("[00:01.00]A\n[00:02.00]B\n[00:03.00]C\n");
        assert_eq!(active_index(&lines, Duration::from_millis(500)), None);
        assert_eq!(active_index(&lines, Duration::from_secs(1)), Some(0));
        assert_eq!(active_index(&lines, Duration::from_millis(2_999)), Some(1));
        assert_eq!(active_index(&lines, Duration::from_secs(10)), Some(2));
    }
}
