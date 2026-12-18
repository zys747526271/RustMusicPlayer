//! 首页猜你喜欢卡片的时段问候与应景文案。
//!
//! - 六个时段覆盖全天：凌晨 / 早上 / 上午 / 中午 / 下午 / 晚上；
//! - 每段预置多条应景短句，按「自然日序号 + 时段」确定性取一条，
//!   同一天刷新不跳变、连续一周基本不重样（每段至少 8 条）；
//! - 纯函数、无 I/O，便于单测。

/// 时段划分（按本地小时，24 小时制，右开区间）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Period {
    /// 0:00–5:59
    Dawn,
    /// 6:00–8:59
    Morning,
    /// 9:00–11:59
    Forenoon,
    /// 12:00–13:59
    Noon,
    /// 14:00–17:59
    Afternoon,
    /// 18:00–23:59
    Evening,
}

impl Period {
    pub fn from_hour(hour: u32) -> Self {
        match hour {
            0..=5 => Period::Dawn,
            6..=8 => Period::Morning,
            9..=11 => Period::Forenoon,
            12..=13 => Period::Noon,
            14..=17 => Period::Afternoon,
            _ => Period::Evening,
        }
    }

    /// 时段主标题（卡片大字号问候）。
    pub fn title(self) -> &'static str {
        match self {
            Period::Dawn => "夜深了",
            Period::Morning => "早上好",
            Period::Forenoon => "上午好",
            Period::Noon => "中午好",
            Period::Afternoon => "下午好",
            Period::Evening => "晚上好",
        }
    }

    /// 该时段的应景短句池，每段 8 条，连续一周不重样。
    pub fn lines(self) -> &'static [&'static str] {
        match self {
            Period::Dawn => &[
                "尝试来点音乐提提神吧~",
                "这么晚了，让旋律陪你一会儿",
                "夜色正好，听首安静的歌",
                "别熬太晚，听歌也要记得休息",
                "把今天的疲惫交给一首慢歌",
                "深夜的耳机，是自己的小世界",
                "再听一首，就准备睡觉吧",
                "城市睡了，音乐还醒着",
            ],
            Period::Morning => &[
                "新的一天，从一首好歌开始",
                "起床了，让音乐帮你醒醒神",
                "早安，今天也要元气满满",
                "清晨的第一首歌，送给认真的你",
                "拉开窗帘，让旋律一起晒太阳",
                "早餐配上轻音乐，刚刚好",
                "今天想听点什么醒脑的？",
                "把起床气交给一首快乐的歌",
            ],
            Period::Forenoon => &[
                "工作间隙，来点音乐提提神吧~",
                "专注的时刻，让节奏陪你",
                "上午的效率，从一首歌开始",
                "忙里偷闲，听一首放松一下",
                "给大脑换个频道，继续加油",
                "状态正好，听点带感的",
                "把待办清单交给节拍",
                "一段旋律，一段专注时光",
            ],
            Period::Noon => &[
                "午休时间，听点轻松的",
                "吃饭配音乐，胃口也变好",
                "中午了，给自己放个假",
                "小憩一会儿，让旋律当闹钟",
                "饭后一首歌，元气续上",
                "阳光正好，适合听点温暖的",
                "歇一歇，下午继续冲",
                "把午后的慵懒揉进歌里",
            ],
            Period::Afternoon => &[
                "下午容易困，来首歌醒醒神~",
                "撑过这段，就快下班了",
                "给下午加点节奏和动力",
                "提神的歌单已经为你备好",
                "犯困的时候，听点带劲的",
                "让旋律赶走午后的倦意",
                "再坚持一下，好歌陪你",
                "把效率交给喜欢的节拍",
            ],
            Period::Evening => &[
                "下班了，听首歌放松一下吧~",
                "今晚的温柔，都在这首歌里",
                "晚餐时间，配点轻快的旋律",
                "把一天的疲惫交给音乐",
                "华灯初上，适合听点慢歌",
                "今晚想听点什么放松？",
                "卸下忙碌，先听一首再说",
                "夜晚的歌，总是格外动人",
            ],
        }
    }
}

/// 由 Unix 秒数取本地小时（调用方用本地时间构造，这里只接受小时参数以保持纯函数）。
/// 换算成「自然日序号」：一天一个序号，同一天取同一条文案。
pub fn day_index(unix_secs: u64) -> u64 {
    unix_secs / 86_400
}

/// 选出当前时段应展示的应景短句：同一天固定、跨天轮换。
pub fn pick_line(period: Period, unix_secs: u64) -> &'static str {
    let lines = period.lines();
    let index = (day_index(unix_secs) as usize) % lines.len();
    lines[index]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn period_boundaries_cover_all_hours() {
        assert_eq!(Period::from_hour(0), Period::Dawn);
        assert_eq!(Period::from_hour(5), Period::Dawn);
        assert_eq!(Period::from_hour(6), Period::Morning);
        assert_eq!(Period::from_hour(8), Period::Morning);
        assert_eq!(Period::from_hour(9), Period::Forenoon);
        assert_eq!(Period::from_hour(11), Period::Forenoon);
        assert_eq!(Period::from_hour(12), Period::Noon);
        assert_eq!(Period::from_hour(13), Period::Noon);
        assert_eq!(Period::from_hour(14), Period::Afternoon);
        assert_eq!(Period::from_hour(17), Period::Afternoon);
        assert_eq!(Period::from_hour(18), Period::Evening);
        assert_eq!(Period::from_hour(23), Period::Evening);
    }

    #[test]
    fn each_period_has_enough_lines_for_a_week() {
        for period in [
            Period::Dawn,
            Period::Morning,
            Period::Forenoon,
            Period::Noon,
            Period::Afternoon,
            Period::Evening,
        ] {
            assert!(period.lines().len() >= 7, "{period:?} 文案不足一周不重样");
            // 同一段内不应有完全重复的文案
            let mut seen = std::collections::HashSet::new();
            for line in period.lines() {
                assert!(seen.insert(*line), "{period:?} 出现重复文案: {line}");
            }
        }
    }

    #[test]
    fn pick_line_is_stable_within_day_and_rotates_across_days() {
        let base = 10 * 86_400;
        assert_eq!(
            pick_line(Period::Dawn, base),
            pick_line(Period::Dawn, base + 100)
        );
        let distinct: std::collections::HashSet<_> = (0..8)
            .map(|d| pick_line(Period::Dawn, (10 + d) * 86_400))
            .collect();
        assert_eq!(distinct.len(), 8, "连续 8 天应取到 8 条不同文案（8 条池）");
    }
}
