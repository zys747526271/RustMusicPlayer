//! 专辑封面设置（对齐并扩展 BetterLyrics 的专辑封面区设置）。
//!
//! 控制播放页大封面的圆角、投影、切歌过渡、淡出遮罩、鼠标视差，
//! 以及歌曲信息（歌名 / 歌手 / 专辑）的阴影与长标题自动滚动。
//! 所有字段都带 serde 默认值，旧配置缺少该表时自动补齐，不破坏已有配置。

use serde::{Deserialize, Serialize};

/// 切歌时封面的过渡动画。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AlbumSwitch {
    /// 直接切换（旧版行为）
    None,
    /// 淡入淡出
    #[default]
    Crossfade,
    /// 新封面从侧边滑入
    Slide,
}

impl AlbumSwitch {
    pub fn label(self) -> &'static str {
        match self {
            AlbumSwitch::None => "无",
            AlbumSwitch::Crossfade => "淡入淡出",
            AlbumSwitch::Slide => "滑动",
        }
    }
    pub const ALL: [AlbumSwitch; 3] = [
        AlbumSwitch::None,
        AlbumSwitch::Crossfade,
        AlbumSwitch::Slide,
    ];
}

/// 淡出遮罩的快捷方向；实际渲染仍使用起止坐标（便于自定义任意角度）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FadeDirection {
    /// 从左向右渐隐（左侧清晰，右侧透明）
    #[default]
    Right,
    /// 从右向左渐隐
    Left,
    /// 从上向下渐隐
    Down,
    /// 从下向上渐隐
    Up,
    /// 起止坐标不匹配任何预设
    Custom,
}

impl FadeDirection {
    pub fn label(self) -> &'static str {
        match self {
            FadeDirection::Right => "向右",
            FadeDirection::Left => "向左",
            FadeDirection::Down => "向下",
            FadeDirection::Up => "向上",
            FadeDirection::Custom => "自定义",
        }
    }
    pub const ALL: [FadeDirection; 5] = [
        FadeDirection::Right,
        FadeDirection::Left,
        FadeDirection::Down,
        FadeDirection::Up,
        FadeDirection::Custom,
    ];
}

/// 专辑封面设置页的功能分组，用于按组恢复默认值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlbumArtGroup {
    /// 封面样式：圆角 / 投影 / 列表联动
    Style,
    /// 封面动效：切歌过渡 / 视差 / 淡出遮罩
    Effect,
    /// 歌曲信息：阴影 / 自动滚动
    SongInfo,
}

/// 专辑封面完整配置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlbumArtConfig {
    // ---- 封面样式 ----
    /// 封面圆角百分比 0~100：0 为直角方图，100 为正圆（半径 = 短边的一半）
    pub corner_radius_pct: f32,
    /// 封面投影强度 0~100
    pub shadow_strength: f32,
    /// 列表 / 歌单 / 搜索里的小封面同步使用上面的圆角百分比
    pub sync_list_covers: bool,

    // ---- 封面动效 ----
    /// 切歌过渡动画
    pub switch_animation: AlbumSwitch,
    /// 鼠标悬停封面时的 3D 视差倾斜
    pub parallax_enabled: bool,
    /// 视差倾斜强度 0~100
    pub parallax_strength: f32,
    /// 淡出遮罩（按起止点做方向性透明渐变）
    pub fade_mask_enabled: bool,
    /// 遮罩起点 X（0~100，相对于封面宽度）
    pub fade_start_x: f32,
    /// 遮罩起点 Y（0~100，相对于封面高度）
    pub fade_start_y: f32,
    /// 遮罩终点 X（0~100）：到达该点完全透明
    pub fade_end_x: f32,
    /// 遮罩终点 Y（0~100）
    pub fade_end_y: f32,

    // ---- 歌曲信息 ----
    /// 歌曲信息（歌名 / 歌手 / 专辑）文字阴影强度 0~100
    pub song_info_shadow: f32,
    /// 长标题自动滚动（跑马灯）
    pub marquee_enabled: bool,
    /// 跑马灯速度 10~100
    pub marquee_speed: f32,
}

impl Default for AlbumArtConfig {
    fn default() -> Self {
        Self {
            // 默认 20% 圆角、关闭封面与歌曲信息阴影（与当前释放版设置一致）。
            corner_radius_pct: 20.0,
            shadow_strength: 0.0,
            sync_list_covers: false,
            switch_animation: AlbumSwitch::Crossfade,
            parallax_enabled: false,
            parallax_strength: 55.0,
            fade_mask_enabled: false,
            fade_start_x: 0.0,
            fade_start_y: 50.0,
            fade_end_x: 100.0,
            fade_end_y: 50.0,
            song_info_shadow: 0.0,
            marquee_enabled: true,
            marquee_speed: 40.0,
        }
    }
}

impl AlbumArtConfig {
    /// 当前起止坐标对应的快捷方向（无匹配时返回 [`FadeDirection::Custom`]）。
    pub fn fade_direction(&self) -> FadeDirection {
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        if near(self.fade_start_x, 0.0)
            && near(self.fade_start_y, 50.0)
            && near(self.fade_end_x, 100.0)
            && near(self.fade_end_y, 50.0)
        {
            FadeDirection::Right
        } else if near(self.fade_start_x, 100.0)
            && near(self.fade_start_y, 50.0)
            && near(self.fade_end_x, 0.0)
            && near(self.fade_end_y, 50.0)
        {
            FadeDirection::Left
        } else if near(self.fade_start_x, 50.0)
            && near(self.fade_start_y, 0.0)
            && near(self.fade_end_x, 50.0)
            && near(self.fade_end_y, 100.0)
        {
            FadeDirection::Down
        } else if near(self.fade_start_x, 50.0)
            && near(self.fade_start_y, 100.0)
            && near(self.fade_end_x, 50.0)
            && near(self.fade_end_y, 0.0)
        {
            FadeDirection::Up
        } else {
            FadeDirection::Custom
        }
    }

    /// 套用快捷方向的起止坐标；`Custom` 保持现状。
    pub fn apply_fade_direction(&mut self, dir: FadeDirection) {
        match dir {
            FadeDirection::Right => {
                self.fade_start_x = 0.0;
                self.fade_start_y = 50.0;
                self.fade_end_x = 100.0;
                self.fade_end_y = 50.0;
            }
            FadeDirection::Left => {
                self.fade_start_x = 100.0;
                self.fade_start_y = 50.0;
                self.fade_end_x = 0.0;
                self.fade_end_y = 50.0;
            }
            FadeDirection::Down => {
                self.fade_start_x = 50.0;
                self.fade_start_y = 0.0;
                self.fade_end_x = 50.0;
                self.fade_end_y = 100.0;
            }
            FadeDirection::Up => {
                self.fade_start_x = 50.0;
                self.fade_start_y = 100.0;
                self.fade_end_x = 50.0;
                self.fade_end_y = 0.0;
            }
            FadeDirection::Custom => {}
        }
    }

    /// 遮罩起止坐标（归一化到 0..1），供渲染层直接使用。
    pub fn fade_params(&self) -> [f32; 4] {
        [
            self.fade_start_x / 100.0,
            self.fade_start_y / 100.0,
            self.fade_end_x / 100.0,
            self.fade_end_y / 100.0,
        ]
    }

    /// 把指定功能分组的字段恢复默认，其余分组保持不变。
    pub fn reset_group(&mut self, group: AlbumArtGroup) {
        let d = Self::default();
        match group {
            AlbumArtGroup::Style => {
                self.corner_radius_pct = d.corner_radius_pct;
                self.shadow_strength = d.shadow_strength;
                self.sync_list_covers = d.sync_list_covers;
            }
            AlbumArtGroup::Effect => {
                self.switch_animation = d.switch_animation;
                self.parallax_enabled = d.parallax_enabled;
                self.parallax_strength = d.parallax_strength;
                self.fade_mask_enabled = d.fade_mask_enabled;
                self.fade_start_x = d.fade_start_x;
                self.fade_start_y = d.fade_start_y;
                self.fade_end_x = d.fade_end_x;
                self.fade_end_y = d.fade_end_y;
            }
            AlbumArtGroup::SongInfo => {
                self.song_info_shadow = d.song_info_shadow;
                self.marquee_enabled = d.marquee_enabled;
                self.marquee_speed = d.marquee_speed;
            }
        }
    }

    /// 指定功能分组当前是否全部处于默认值。
    pub fn group_is_default(&self, group: AlbumArtGroup) -> bool {
        let mut probe = self.clone();
        probe.reset_group(group);
        probe == *self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_group_only_touches_its_own_fields() {
        let mut c = AlbumArtConfig::default();
        c.corner_radius_pct = 80.0;
        c.shadow_strength = 70.0;
        c.sync_list_covers = true;
        c.switch_animation = AlbumSwitch::Slide;
        c.parallax_enabled = true;
        c.parallax_strength = 90.0;
        c.fade_mask_enabled = true;
        c.apply_fade_direction(FadeDirection::Down);
        c.song_info_shadow = 60.0;
        c.marquee_enabled = true;
        c.marquee_speed = 80.0;
        let all_changed = c.clone();

        c.reset_group(AlbumArtGroup::Style);
        assert_eq!(c.corner_radius_pct, 20.0);
        assert_eq!(c.shadow_strength, 0.0);
        assert!(!c.sync_list_covers);
        assert!(c.group_is_default(AlbumArtGroup::Style));
        assert!(!c.group_is_default(AlbumArtGroup::Effect));
        assert_eq!(c.switch_animation, AlbumSwitch::Slide);
        assert_eq!(c.song_info_shadow, 60.0);

        let mut c = all_changed;
        for g in [
            AlbumArtGroup::Style,
            AlbumArtGroup::Effect,
            AlbumArtGroup::SongInfo,
        ] {
            c.reset_group(g);
            assert!(c.group_is_default(g));
        }
        assert_eq!(c, AlbumArtConfig::default());
    }

    #[test]
    fn fade_direction_roundtrip() {
        let mut c = AlbumArtConfig::default();
        assert_eq!(c.fade_direction(), FadeDirection::Right);
        c.apply_fade_direction(FadeDirection::Left);
        assert_eq!(c.fade_direction(), FadeDirection::Left);
        c.apply_fade_direction(FadeDirection::Down);
        assert_eq!(c.fade_direction(), FadeDirection::Down);
        c.apply_fade_direction(FadeDirection::Up);
        assert_eq!(c.fade_direction(), FadeDirection::Up);
        c.fade_end_x = 33.0;
        assert_eq!(c.fade_direction(), FadeDirection::Custom);
        // Custom 不改动坐标
        let before = c.clone();
        c.apply_fade_direction(FadeDirection::Custom);
        assert_eq!(c, before);
    }

    #[test]
    fn serde_roundtrip_and_missing_fields_default() {
        let mut c = AlbumArtConfig::default();
        c.corner_radius_pct = 42.0;
        c.switch_animation = AlbumSwitch::None;
        c.fade_mask_enabled = true;
        c.marquee_enabled = true;
        let s = toml::to_string_pretty(&c).unwrap();
        let back: AlbumArtConfig = toml::from_str(&s).unwrap();
        assert_eq!(back, c);

        let partial: AlbumArtConfig = toml::from_str("corner_radius_pct = 30.0\n").unwrap();
        assert_eq!(partial.corner_radius_pct, 30.0);
        assert_eq!(partial.switch_animation, AlbumSwitch::Crossfade);
        assert_eq!(partial.fade_direction(), FadeDirection::Right);
    }
}