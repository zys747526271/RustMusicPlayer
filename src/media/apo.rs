//! Equalizer APO 预设文本（`.txt` / `.apo`）解析。
//!
//! APO 是音效预设的事实标准、纯文本格式，被 AutoEq / Music Assistant 等广泛使用。
//! 解析策略：**原样保留参数滤波链**（PK / LS / HS / LSC / HSC，含 Fc / Gain / Q），
//! 由 `fx_engine::EqProcessor` 用 RBJ 双二阶直接渲染，不再坍缩成十段峰值近似。
//! 十段增益仅作为 UI 滑块的近似显示：在每段中心频率求整条滤波链的真实幅频响应。
//!
//! 纯函数、不依赖 rodio，便于单独测试；无法解析的行安全忽略。
//! 滤波器未写 ON/OFF 时按 APO 规范默认 ON。

use crate::media::dsp::{Biquad, BiquadKind};
use serde::{Deserialize, Serialize};

/// 十段均衡器频段（与 `effects::BANDS` 一致，这里重复声明以避免跨模块耦合）。
const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

/// 原生参数滤波链上限（AutoEq 耳机校正一般 ≤10 条，32 足够宽裕）。
pub const MAX_APO_FILTERS: usize = 32;

/// 单条参数滤波器的增益钳制（dB）。每条独立钳制，不做跨条累加。
const FILTER_GAIN_LIMIT: f32 = 24.0;
/// 前置增益钳制（dB）。
const PREAMP_LIMIT: f32 = 24.0;

/// 滤波器类型。LSC/HSC（带 Q 的架式）与 LS/HS 渲染公式相同，
/// 区别只在 Q：LS/HS 无 Q 时用 S=1 斜率，LSC/HSC 按给定 Q。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilterKind {
    Pk,
    Ls,
    Hs,
}

/// 一条原生参数滤波器（Copy POD，可进原子快照 / 定长数组）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApoFilter {
    pub kind: FilterKind,
    /// 中心 / 转折频率（Hz）。
    pub fc: f32,
    /// 增益（dB）。
    pub gain_db: f32,
    /// Q 值；0 表示默认（PK→1.0，架式→S=1 斜率）。
    pub q: f32,
}

impl Default for ApoFilter {
    fn default() -> Self {
        Self {
            kind: FilterKind::Pk,
            fc: 1_000.0,
            gain_db: 0.0,
            q: 0.0,
        }
    }
}

impl ApoFilter {
    /// 配置到 RBJ 双二阶（按实际采样率）。
    pub fn apply(self, bq: &mut Biquad, sample_rate: f32) {
        let (kind, q) = match self.kind {
            FilterKind::Pk => (BiquadKind::Peak, if self.q > 0.0 { self.q } else { 1.0 }),
            FilterKind::Ls => (BiquadKind::LowShelf, self.q),
            FilterKind::Hs => (BiquadKind::HighShelf, self.q),
        };
        bq.configure(kind, sample_rate, self.fc, q, self.gain_db);
    }

    /// 只更新系数、保留状态（连续调参用）。
    pub fn update(self, bq: &mut Biquad, sample_rate: f32) {
        let (kind, q) = match self.kind {
            FilterKind::Pk => (BiquadKind::Peak, if self.q > 0.0 { self.q } else { 1.0 }),
            FilterKind::Ls => (BiquadKind::LowShelf, self.q),
            FilterKind::Hs => (BiquadKind::HighShelf, self.q),
        };
        bq.update_coefficients(kind, sample_rate, self.fc, q, self.gain_db);
    }
}

/// 解析结果：前置增益（dB）+ 原生滤波链 + 十段近似曲线（仅供 UI 显示）。
#[derive(Clone, Debug, PartialEq)]
pub struct ApoPreset {
    pub preamp: f32,
    pub gains: [f32; 10],
    pub filters: Vec<ApoFilter>,
}

impl Default for ApoPreset {
    fn default() -> Self {
        Self {
            preamp: 0.0,
            gains: [0.0; 10],
            filters: Vec::new(),
        }
    }
}

/// 取 `rest` 的第一个 token 并解析为有限 f32。
/// 只认紧跟在键后的数值：若写成 `Fc NaN Hz Gain 3 dB`，不能跳过非法 token
/// 去把下一字段的 `3` 误当成频率；非有限值（NaN/Inf）同样拒绝。
fn parse_num(rest: &str) -> Option<f32> {
    let token = rest.split_whitespace().next()?;
    token.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// 在 `key`（如 " fc "）之后取数值。
fn value_after(lower: &str, key: &str) -> Option<f32> {
    lower.split(key).nth(1).and_then(parse_num)
}

/// 整条滤波链在 `freq` 处的幅频响应（dB），按 48kHz 名义采样率计算
/// （RBJ 数字滤波器在音频频段内对采样率不敏感，显示用途足够）。
fn chain_magnitude_db(filters: &[ApoFilter], freq: f32) -> f32 {
    let mut sum = 0.0_f32;
    let mut bq = Biquad::default();
    for f in filters {
        f.apply(&mut bq, 48_000.0);
        sum += bq.magnitude_db(48_000.0, freq);
    }
    sum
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
            if let Some(db) = parse_num(rest) {
                out.preamp = db.clamp(-PREAMP_LIMIT, PREAMP_LIMIT);
                found = true;
            }
            continue;
        }

        if !lower.starts_with("filter") {
            continue;
        }
        // 形如：filter 1: on pk fc 100 hz gain 3 db q 1.0
        // APO 规范：未写 ON/OFF 时默认 ON；显式 OFF 的跳过。
        let off = lower.contains(" off ") || lower.ends_with(" off");
        if off {
            continue;
        }
        // LSC/HSC 是带 Q 的架式（AutoEq 标准导出），与 LS/HS 同公式。
        let kind = if lower.contains(" pk ") {
            FilterKind::Pk
        } else if lower.contains(" lsc ") || lower.contains(" ls ") {
            FilterKind::Ls
        } else if lower.contains(" hsc ") || lower.contains(" hs ") {
            FilterKind::Hs
        } else {
            continue;
        };
        let freq = value_after(&lower, " fc ").unwrap_or(0.0);
        let gain = value_after(&lower, " gain ").unwrap_or(0.0);
        let q = value_after(&lower, " q ").unwrap_or(0.0).max(0.0);
        if !freq.is_finite()
            || !gain.is_finite()
            || !q.is_finite()
            || freq <= 0.0
            || out.filters.len() >= MAX_APO_FILTERS
        {
            continue;
        }
        out.filters.push(ApoFilter {
            kind,
            fc: freq,
            gain_db: gain.clamp(-FILTER_GAIN_LIMIT, FILTER_GAIN_LIMIT),
            q,
        });
        found = true;
    }
    if !found {
        return None;
    }
    // UI 近似曲线：在每段中心频率求整条链的真实响应（钳到滑块范围）。
    for (band, freq) in BANDS.iter().enumerate() {
        out.gains[band] = chain_magnitude_db(&out.filters, *freq).clamp(-12.0, 12.0);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_preamp_and_peaking_filters_with_q() {
        let text = "\
Preamp: -4.5 dB
Filter 1: ON PK Fc 100 Hz Gain 3 dB Q 1.0
Filter 2: ON PK Fc 8000 Hz Gain -2 dB Q 0.7
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.preamp, -4.5);
        assert_eq!(preset.filters.len(), 2);
        assert_eq!(preset.filters[0].kind, FilterKind::Pk);
        assert_eq!(preset.filters[0].fc, 100.0);
        assert_eq!(preset.filters[0].gain_db, 3.0);
        assert_eq!(preset.filters[0].q, 1.0);
        assert_eq!(preset.filters[1].q, 0.7);
        // 近似曲线：125Hz 段应接近 +3dB（100Hz Q1 峰值在 125Hz 约 +2.4dB）。
        assert!(preset.gains[2] > 1.5 && preset.gains[2] <= 3.0);
        assert!(preset.gains[8] < -1.0);
    }

    #[test]
    fn parses_lsc_hsc_and_plain_shelves() {
        let text = "\
Filter 1: ON LSC Fc 105 Hz Gain 6.5 dB Q 0.7
Filter 2: ON HSC Fc 8000 Hz Gain -3 dB Q 0.5
Filter 3: ON LS Fc 80 Hz Gain 4 dB
Filter 4: ON HS Fc 12000 Hz Gain 3 dB
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.filters.len(), 4);
        assert_eq!(preset.filters[0].kind, FilterKind::Ls);
        assert_eq!(preset.filters[0].q, 0.7);
        assert_eq!(preset.filters[1].kind, FilterKind::Hs);
        // 无 Q 的架式：q=0 → 渲染时走 S=1 斜率。
        assert_eq!(preset.filters[2].q, 0.0);
        assert_eq!(preset.filters[3].kind, FilterKind::Hs);
        // 低架 105Hz +6.5dB：31/62/125Hz 段都应明显抬升（而不是只落在 31Hz）。
        assert!(preset.gains[0] > 4.0);
        assert!(preset.gains[1] > 4.0);
        assert!(preset.gains[2] > 2.0);
    }

    #[test]
    fn filters_default_to_on() {
        let text = "Filter 1: PK Fc 100 Hz Gain 3 dB Q 1.0";
        let preset = parse(text).unwrap();
        assert_eq!(preset.filters.len(), 1);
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
    fn rejects_non_finite_numbers() {
        let text = "\
Preamp: NaN dB
Filter 1: ON PK Fc NaN Hz Gain 3 dB Q 1.0
Filter 2: ON PK Fc 1000 Hz Gain inf dB Q 1.0
Filter 3: ON PK Fc 2000 Hz Gain 4 dB Q NaN
";
        let preset = parse(text).expect("仍有合法频率的滤波行可解析");
        assert!(preset.preamp.is_finite());
        assert!(preset.preamp == 0.0, "NaN 前置增益应被忽略");
        assert!(
            preset
                .filters
                .iter()
                .all(|f| f.fc.is_finite() && f.gain_db.is_finite() && f.q.is_finite()),
            "解析结果不得含 NaN/Inf"
        );
        assert!(preset.filters.iter().all(|f| f.fc != 0.0));
        // 非法频率行被跳过；合法行仍正常解析。
        let mixed = "\
Filter 1: ON PK Fc NaN Hz Gain 3 dB
Filter 2: ON PK Fc 1000 Hz Gain 3 dB Q 1.0
";
        let preset = parse(mixed).unwrap();
        assert_eq!(preset.filters.len(), 1);
        assert!(preset.filters[0].fc.is_finite());
    }

    #[test]
    fn clamps_preamp_and_each_filter_independently() {
        let text = "\
Preamp: -30 dB
Filter 1: ON PK Fc 1000 Hz Gain 40 dB
Filter 2: ON PK Fc 1000 Hz Gain 40 dB
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.preamp, -PREAMP_LIMIT);
        // 每条独立钳制，不跨条累加越界。
        for f in &preset.filters {
            assert!(f.gain_db <= FILTER_GAIN_LIMIT);
        }
        // UI 近似曲线钳到滑块范围。
        assert!(preset.gains[5] <= 12.0);
    }

    #[test]
    fn autoeq_style_profile_round_trips() {
        // AutoEq 典型导出：Preamp + 若干 PK + 一条 LSC。
        let text = "\
Preamp: -6.2 dB
Filter 1: ON PK Fc 105 Hz Gain -2.3 dB Q 1.2
Filter 2: ON PK Fc 2500 Hz Gain 4.1 dB Q 2.0
Filter 3: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.7
Filter 4: ON PK Fc 9000 Hz Gain -5.0 dB Q 1.4
";
        let preset = parse(text).unwrap();
        assert_eq!(preset.filters.len(), 4);
        assert_eq!(preset.preamp, -6.2);
        // 序列化往返（配置持久化用）。
        let json = serde_json::to_string(&preset.filters).unwrap();
        let back: Vec<ApoFilter> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, preset.filters);
    }
}