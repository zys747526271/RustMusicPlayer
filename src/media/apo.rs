//! Equalizer APO 预设文本（`.txt`）解析。
//!
//! APO 是音效预设的事实标准、纯文本格式，被 Music Assistant 等广泛支持。
//! 这里只解析与十段均衡器能对应的部分：`Preamp:` 与 `Filter N: ... PK Fc ... Gain ...`，
//! 峰值滤波按中心频率归入最接近的 EQ 频段；低架 / 高架并入最低 / 最高频段。
//! 纯函数、不依赖 rodio，便于单独测试；无法解析的行安全忽略。

/// 十段均衡器频段（与 `effects::BANDS` 一致，这里重复声明以避免跨模块耦合）。
const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

/// 解析结果：前置增益（dB）+ 十段增益（dB）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ApoPreset {
    pub preamp: f32,
    pub gains: [f32; 10],
}

impl Default for ApoPreset {
    fn default() -> Self {
        Self {
            preamp: 0.0,
            gains: [0.0; 10],
        }
    }
}

/// 把中心频率归入最接近的 EQ 频段下标（按倍频程取最近的 log 距离）。
fn band_for_freq(freq: f32) -> usize {
    let freq = freq.max(1.0);
    let mut best = 0;
    let mut best_dist = f32::MAX;
    for (index, band) in BANDS.iter().enumerate() {
        let dist = (freq / band).ln().abs();
        if dist < best_dist {
            best_dist = dist;
            best = index;
        }
    }
    best
}

/// 从文本里读一个 `key=value dB` 形式的数值；tolerate 大小写与多余空格。
fn parse_db(rest: &str) -> Option<f32> {
    let token = rest
        .split_whitespace()
        .find(|part| part.parse::<f32>().is_ok())?;
    token.parse::<f32>().ok()
}

/// 解析 APO 预设文本。返回 `None` 当且仅当没有任何可识别的滤波/前置增益行。
pub fn parse(text: &str) -> Option<ApoPreset> {
    let mut out = ApoPreset::default();
    let mut found = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();

        if let Some(rest) = lower.strip_prefix("preamp:") {
            if let Some(db) = parse_db(rest) {
                out.preamp = db.clamp(-12.0, 12.0);
                found = true;
            }
            continue;
        }

        if !lower.starts_with("filter") {
            continue;
        }
        // 形如：filter 1: on pk fc 100 hz gain 3 db q 1.0
        let on = lower.contains(" on ") || lower.ends_with(" on");
        if !on {
            continue;
        }
        let is_pk = lower.contains(" pk ");
        let is_ls = lower.contains(" ls ");
        let is_hs = lower.contains(" hs ");
        if !is_pk && !is_ls && !is_hs {
            continue;
        }
        let freq = lower
            .split(" fc ")
            .nth(1)
            .and_then(|rest| parse_db(rest))
            .unwrap_or(0.0);
        let gain = lower
            .split(" gain ")
            .nth(1)
            .and_then(|rest| parse_db(rest))
            .unwrap_or(0.0);
        if freq <= 0.0 {
            continue;
        }
        let band = if is_ls {
            0
        } else if is_hs {
            BANDS.len() - 1
        } else {
            band_for_freq(freq)
        };
        out.gains[band] += gain.clamp(-12.0, 12.0);
        found = true;
    }
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_preamp_and_peaking_filters() {
        let text = "\
Preamp: -4.5 dB
Filter 1: ON PK Fc 100 Hz Gain 3 dB Q 1.0
Filter 2: ON PK Fc 8000 Hz Gain -2 dB Q 0.7
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.preamp, -4.5);
        // 100Hz 归到 125Hz 段（index 2），8kHz 归到 index 8
        assert!((preset.gains[2] - 3.0).abs() < 0.01);
        assert!((preset.gains[8] + 2.0).abs() < 0.01);
        assert_eq!(preset.gains[0], 0.0);
    }

    #[test]
    fn shelves_map_to_extreme_bands() {
        let text = "\
Filter 1: ON LS Fc 80 Hz Gain 4 dB
Filter 2: ON HS Fc 12000 Hz Gain 3 dB
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.gains[0], 4.0);
        assert_eq!(preset.gains[9], 3.0);
    }

    #[test]
    fn ignores_off_filters_and_garbage() {
        let text = "\
# comment
garbage line
Filter 1: OFF PK Fc 100 Hz Gain 9 dB
Filter 2: ON LP Fc 500 Hz Gain 2 dB
";
        assert!(parse(text).is_none());
    }

    #[test]
    fn clamps_gains_to_safe_range() {
        let text = "Preamp: -30 dB\nFilter 1: ON PK Fc 1000 Hz Gain 20 dB";
        let preset = parse(text).unwrap();
        assert_eq!(preset.preamp, -12.0);
        assert!(preset.gains[5] <= 12.0);
    }
}
