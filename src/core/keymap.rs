//! 应用内快捷键映射（UI-125）：动作 → 组合键，可改键。
//!
//! 设计要点：
//! - 只做**应用内**作用域，不注册系统全局热键，因此不存在与系统/其它软件的全局冲突，
//!   也就不弹「全局冲突」提示窗（已确认的产品决策）。
//! - 绑定表可序列化进 config.toml；改键后即时生效，重启后保留。
//! - 同一个组合键可被多个动作使用（例如 Ctrl+F 聚焦搜索、Home 回首页互不冲突）；
//!   这里只提供「查询某动作当前绑定」与「合法性校验（不能绑到纯修饰键）」的纯函数，
//!   真正的按键匹配由 UI 层用 egui 的 modifiers + key 完成。

use serde::{Deserialize, Serialize};

/// 可改键的动作集合。每个动作对应一个稳定的 key，写进配置后不随文案变化。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    FocusSearch,
    SelectAll,
    TogglePlay,
    SeekForward,
    SeekBackward,
    VolumeUp,
    VolumeDown,
    NextTrack,
    PrevTrack,
    ToggleQueue,
    Cancel,
}

impl Action {
    pub const ALL: [Action; 11] = [
        Action::FocusSearch,
        Action::SelectAll,
        Action::TogglePlay,
        Action::SeekForward,
        Action::SeekBackward,
        Action::VolumeUp,
        Action::VolumeDown,
        Action::NextTrack,
        Action::PrevTrack,
        Action::ToggleQueue,
        Action::Cancel,
    ];

    /// 稳定 key（写入配置）。
    pub fn key(self) -> &'static str {
        match self {
            Action::FocusSearch => "focus_search",
            Action::SelectAll => "select_all",
            Action::TogglePlay => "toggle_play",
            Action::SeekForward => "seek_forward",
            Action::SeekBackward => "seek_backward",
            Action::VolumeUp => "volume_up",
            Action::VolumeDown => "volume_down",
            Action::NextTrack => "next_track",
            Action::PrevTrack => "prev_track",
            Action::ToggleQueue => "toggle_queue",
            Action::Cancel => "cancel",
        }
    }

    /// 应用内展示名。
    pub fn label(self) -> &'static str {
        match self {
            Action::FocusSearch => "聚焦搜索框",
            Action::SelectAll => "批量模式下全选",
            Action::TogglePlay => "播放 / 暂停",
            Action::SeekForward => "快进",
            Action::SeekBackward => "快退",
            Action::VolumeUp => "音量增加",
            Action::VolumeDown => "音量减少",
            Action::NextTrack => "下一曲",
            Action::PrevTrack => "上一曲",
            Action::ToggleQueue => "打开 / 收起队列",
            Action::Cancel => "关闭浮层 / 退出",
        }
    }

    /// 由稳定 key 反查动作（供配置迁移 / 外部工具使用，当前 UI 直接遍历 ALL）。
    #[allow(dead_code)]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == value)
    }
}

/// 一个组合键：ctrl / shift / alt + 主按键（egui::Key 的稳定字符串名）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Binding {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub alt: bool,
    /// egui::Key 的字符串名（如 `F` / `Space` / `ArrowRight`），空串表示未绑定。
    pub key: String,
}

impl Binding {
    pub fn new(ctrl: bool, shift: bool, alt: bool, key: &str) -> Self {
        Self {
            ctrl,
            shift,
            alt,
            key: key.to_string(),
        }
    }

    /// 人类可读的展示串，如 `Ctrl+Shift+F`。
    pub fn display(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        if !self.key.is_empty() {
            parts.push(self.key.as_str());
        }
        if parts.is_empty() {
            "未绑定".to_string()
        } else {
            parts.join("+")
        }
    }

    /// 合法绑定：必须有主按键，且主按键不能是纯修饰键。
    pub fn is_valid(&self) -> bool {
        !matches!(self.key.as_str(), "" | "Control" | "Shift" | "Alt" | "Meta")
    }
}

/// 默认绑定表。保留原有快捷键习惯，避免老用户重新学习。
pub fn default_bindings() -> std::collections::BTreeMap<String, Binding> {
    use Action::*;
    let pairs = [
        (FocusSearch, Binding::new(true, false, false, "F")),
        (SelectAll, Binding::new(true, false, false, "A")),
        (TogglePlay, Binding::new(false, false, false, "Space")),
        (SeekForward, Binding::new(false, false, false, "ArrowRight")),
        (SeekBackward, Binding::new(false, false, false, "ArrowLeft")),
        (VolumeUp, Binding::new(false, false, false, "ArrowUp")),
        (VolumeDown, Binding::new(false, false, false, "ArrowDown")),
        (NextTrack, Binding::new(true, false, false, "N")),
        (PrevTrack, Binding::new(true, false, false, "P")),
        (ToggleQueue, Binding::new(true, false, false, "Q")),
        (Cancel, Binding::new(false, false, false, "Escape")),
    ];
    pairs
        .into_iter()
        .map(|(action, binding)| (action.key().to_string(), binding))
        .collect()
}

/// 读取某动作的绑定；缺失时回退到默认值（兼容旧配置 / 部分配置）。
pub fn binding_for(map: &std::collections::BTreeMap<String, Binding>, action: Action) -> Binding {
    map.get(action.key())
        .cloned()
        .unwrap_or_else(|| default_bindings()[action.key()].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_cover_all_actions() {
        let map = default_bindings();
        assert_eq!(map.len(), Action::ALL.len());
        for action in Action::ALL {
            assert!(map.contains_key(action.key()));
            assert!(binding_for(&map, action).is_valid());
        }
    }

    #[test]
    fn binding_display_and_validity() {
        let b = Binding::new(true, true, false, "F");
        assert_eq!(b.display(), "Ctrl+Shift+F");
        assert!(b.is_valid());
        assert!(!Binding::new(false, false, false, "Shift").is_valid());
        assert!(!Binding::new(false, false, false, "").is_valid());
    }

    #[test]
    fn missing_binding_falls_back_to_default() {
        let map = std::collections::BTreeMap::new();
        assert_eq!(
            binding_for(&map, Action::TogglePlay),
            Binding::new(false, false, false, "Space")
        );
    }

    #[test]
    fn action_key_round_trip() {
        for action in Action::ALL {
            assert_eq!(Action::parse(action.key()), Some(action));
        }
        assert_eq!(Action::parse("nope"), None);
    }
}
