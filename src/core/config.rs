use crate::paths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub music_dir: PathBuf,
    pub volume: f32,
    pub mode: String,
    /// 强调色方案：red / blue / green / purple
    #[serde(default = "default_accent")]
    pub accent: String,
    /// 旧版字段（播放页歌词/队列标签），保留只为兼容旧配置，不再使用
    #[serde(default = "default_tab")]
    pub detail_tab: String,
    /// 歌词时间偏移（秒），正值表示歌词提前显示
    #[serde(default)]
    pub lyric_offset: f32,
    /// 曲库视图：list / grid（UI-004）
    #[serde(default = "default_view_mode")]
    pub view_mode: String,
    /// 主题：dark / light / auto（auto = 按本地时间自动昼夜）
    #[serde(default = "default_theme")]
    pub theme: String,
    /// 是否按窗口比例缩放字体与布局（默认关闭）
    #[serde(default)]
    pub scale_with_window: bool,
    /// 减弱流光效果：降低极光亮度与流速，减少 GPU 压力（参考 Salt Player）
    #[serde(default)]
    pub reduce_aurora: bool,
    /// 左侧栏是否收起为纯图标
    #[serde(default)]
    pub nav_collapsed: bool,
    /// 启动时恢复上次播放的曲目与进度
    #[serde(default = "default_true")]
    pub resume: bool,
    /// 上次播放的曲目路径
    #[serde(default)]
    pub last_track: String,
    /// 上次播放进度（秒）
    #[serde(default)]
    pub last_position: f32,
    /// 上次播放所属列表：all / recent / liked / playlist:N（高亮归属）
    #[serde(default = "default_last_scope")]
    pub last_scope: String,
    /// 上次播放队列的曲目路径（重启后按同一顺序恢复）
    #[serde(default)]
    pub last_queue: Vec<String>,
    /// 是否允许联网匹配（封面 / 歌词 / 专辑信息）
    #[serde(default = "default_true")]
    pub online: bool,
    /// 排序规则：`title:asc`（音乐库的排序，兼容旧配置）
    #[serde(default = "default_sort")]
    pub sort: String,
    /// 各集合的排序偏好：key = 集合 key（all/recent/liked/playlist:N），value = `Sort::encode()`。
    /// 独立落盘，避免"只有音乐库排序重启保持、其它集合排序重启即丢"。
    #[serde(default)]
    pub sorts: BTreeMap<String, String>,
    /// 随机模式下手动点播的行为：insert / reshuffle / next
    #[serde(default = "default_shuffle_insert")]
    pub shuffle_insert: String,
    /// 随机模式的「真随机」：每次上一首 / 下一首都从现有队列中随机抽取
    #[serde(default)]
    pub shuffle_true_random: bool,
    /// 播放 / 暂停时做短淡入淡出，避免爆音和突兀停顿
    #[serde(default = "default_true")]
    pub fade_playback: bool,
    /// 导入方式：copy（复制进曲库） / link（引用原路径）
    #[serde(default = "default_import_mode")]
    pub import_mode: String,
    /// 均衡器开关
    #[serde(default)]
    pub eq_enabled: bool,
    /// 均衡器预设名
    #[serde(default = "default_eq_preset")]
    pub eq_preset: String,
    /// 手动调整的十段增益（dB）
    #[serde(default = "default_eq_gains")]
    pub eq_gains: Vec<f32>,
    /// 前置增益（dB）
    #[serde(default)]
    pub eq_preamp: f32,
    /// 低音增强（dB，0~12）
    #[serde(default)]
    pub bass_boost: f32,
    /// 混响混合量（0~1）
    #[serde(default)]
    pub reverb_mix: f32,
    /// 立体声展宽（0~1）
    #[serde(default)]
    pub stereo_width: f32,
    /// DSP 工作模式：off / eq / fx（均衡器与音效互斥）
    #[serde(default = "default_dsp_mode")]
    pub dsp_mode: String,
    /// 音效预设 key（FX 模式下生效）
    #[serde(default = "default_fx_preset")]
    pub fx_preset: String,
    /// 自动增益补偿（防止叠加削波）
    #[serde(default = "default_auto_gain")]
    pub auto_gain: bool,
    /// APO 导入的原生参数滤波链（EQ 模式下优先于十段渲染）
    #[serde(default)]
    pub eq_apo: Vec<crate::apo::ApoFilter>,
    /// 是否按 APO 原生链渲染（拖动滑块/选预设后退出）
    #[serde(default)]
    pub eq_apo_active: bool,
    /// 窗口最大化状态（无边框窗口自己记）
    #[serde(default)]
    pub maximized: bool,
    /// 歌词底色（未唱到的字），#rrggbb；空表示跟随主题
    #[serde(default)]
    pub lyric_base_color: String,
    /// 歌词扫色（唱到的字），#rrggbb；auto 或空表示自动
    #[serde(default = "default_lyric_sing_color")]
    pub lyric_sing_color: String,
    /// 歌词字号倍率（0.7~1.6），1.0 为默认
    #[serde(default = "default_one")]
    pub lyric_font_scale: f32,
    /// 歌词当前行是否加粗
    #[serde(default = "default_true")]
    pub lyric_bold: bool,
    /// 非当前行是否模糊（整行毛玻璃虚化）
    #[serde(default)]
    pub lyric_blur_others: bool,
    /// 非当前行毛玻璃模糊强度（0~1），越大越虚；0 时即便开启也不模糊
    #[serde(default = "default_lyric_blur_strength")]
    pub lyric_blur_strength: f32,
    /// 歌词样式完整配置（对齐 BetterLyrics LyricsStyleSettings），缺省时全部取默认值
    #[serde(default)]
    pub lyric_style: crate::core::lyric_style::LyricStyleConfig,
    /// 歌词效果完整配置（对齐 BetterLyrics LyricsEffectSettings），缺省时取默认值
    #[serde(default)]
    pub lyric_effect: crate::core::lyric_effect::LyricEffectConfig,
    /// 专辑封面设置（圆角 / 投影 / 切歌过渡 / 淡出遮罩 / 视差 / 歌曲信息效果）
    #[serde(default)]
    pub album_art: crate::core::album_art::AlbumArtConfig,
    /// 封面呼吸光圈驱动：off（正常呼吸）/ none（整圈关闭）/ rms（能量探针）/ fft（频段驱动）
    #[serde(default = "default_glow_driver")]
    pub glow_driver: String,
    /// 背景极光模式：normal（正常）/ reduced（减弱）/ off（完全关闭）
    #[serde(default = "default_aurora_mode")]
    pub aurora_mode: String,
    /// 列表加载方式：infinite（无限滚动）/ paged（分页）
    #[serde(default = "default_list_mode")]
    pub list_mode: String,
    /// 分页模式下每页条数：0 = 按窗口高度在 20~30 自适应
    #[serde(default)]
    pub page_size: usize,
    /// 统计页是否统计自建歌单的时长（关闭后只统计次数）
    #[serde(default = "default_true")]
    pub stats_playlist_duration: bool,
    /// 应用内快捷键映射：动作 key → 组合键。空表表示全部用默认值（UI-125）。
    #[serde(default)]
    pub keymap: std::collections::BTreeMap<String, crate::keymap::Binding>,
    /// 自定义背景图路径（空串表示不用，用默认极光背景）。支持 png/jpg/webp（UI-124）。
    #[serde(default)]
    pub background_image: String,
    /// 背景图不透明度（0.0~1.0），越小越淡、越不干扰内容（UI-124）。
    #[serde(default = "default_background_opacity")]
    pub background_opacity: f32,
    /// 写入这份配置时的应用根目录。整个应用文件夹搬走后，用它把曲库等路径一起迁过去。
    #[serde(default)]
    pub saved_root: Option<PathBuf>,
    /// 派生缓存目录（歌词解析 / 三档封面 / 推荐 / 随机权重）。
    /// 空串表示用默认 `data/cache`；改目录不迁移历史 data。
    #[serde(default)]
    pub cache_dir: String,
    /// 缓存容量上限（MB）。超限后按类别 LRU 淘汰最旧的派生缓存。
    #[serde(default = "default_cache_limit_mb")]
    pub cache_limit_mb: u64,
}

/// 缓存容量默认上限 512 MB。
pub fn default_cache_limit_mb() -> u64 {
    512
}

fn default_lyric_blur_strength() -> f32 {
    0.05
}

fn default_lyric_sing_color() -> String {
    "auto".to_string()
}

fn default_one() -> f32 {
    1.0
}

fn default_glow_driver() -> String {
    "off".to_string()
}

fn default_aurora_mode() -> String {
    "normal".to_string()
}

fn default_accent() -> String {
    "red".to_string()
}

fn default_tab() -> String {
    "lyrics".to_string()
}

fn default_view_mode() -> String {
    "list".to_string()
}

fn default_theme() -> String {
    "dark".to_string()
}

fn default_true() -> bool {
    true
}

fn default_last_scope() -> String {
    "all".to_string()
}

fn default_sort() -> String {
    "title:asc".to_string()
}

fn default_shuffle_insert() -> String {
    "insert".to_string()
}

fn default_import_mode() -> String {
    "copy".to_string()
}

fn default_eq_preset() -> String {
    "flat".to_string()
}

fn default_eq_gains() -> Vec<f32> {
    vec![0.0; 10]
}

fn default_dsp_mode() -> String {
    "off".to_string()
}

fn default_fx_preset() -> String {
    "off".to_string()
}

fn default_auto_gain() -> bool {
    true
}

fn default_list_mode() -> String {
    "infinite".to_string()
}

fn default_background_opacity() -> f32 {
    0.25
}

impl Default for Config {
    fn default() -> Self {
        Self {
            music_dir: paths::default_music_dir(),
            volume: 0.7,
            mode: "list".to_string(),
            accent: default_accent(),
            detail_tab: default_tab(),
            lyric_offset: 0.0,
            view_mode: default_view_mode(),
            theme: default_theme(),
            scale_with_window: false,
            reduce_aurora: false,
            nav_collapsed: false,
            resume: true,
            last_track: String::new(),
            last_position: 0.0,
            last_scope: default_last_scope(),
            last_queue: Vec::new(),
            online: true,
            sort: default_sort(),
            sorts: BTreeMap::new(),
            shuffle_insert: default_shuffle_insert(),
            shuffle_true_random: false,
            fade_playback: true,
            import_mode: default_import_mode(),
            eq_enabled: false,
            eq_preset: default_eq_preset(),
            eq_gains: default_eq_gains(),
            eq_preamp: 0.0,
            bass_boost: 0.0,
            reverb_mix: 0.0,
            stereo_width: 0.0,
            dsp_mode: default_dsp_mode(),
            fx_preset: default_fx_preset(),
            auto_gain: default_auto_gain(),
            eq_apo: Vec::new(),
            eq_apo_active: false,
            maximized: false,
            lyric_base_color: String::new(),
            lyric_sing_color: "auto".to_string(),
            lyric_font_scale: 1.0,
            lyric_bold: true,
            lyric_blur_others: false,
            lyric_blur_strength: 0.05,
            lyric_style: crate::core::lyric_style::LyricStyleConfig::default(),
            lyric_effect: crate::core::lyric_effect::LyricEffectConfig::default(),
            album_art: crate::core::album_art::AlbumArtConfig::default(),
            glow_driver: default_glow_driver(),
            aurora_mode: default_aurora_mode(),
            list_mode: default_list_mode(),
            page_size: 0,
            stats_playlist_duration: true,
            keymap: crate::keymap::default_bindings(),
            background_image: String::new(),
            background_opacity: default_background_opacity(),
            saved_root: Some(paths::app_root()),
            cache_dir: String::new(),
            cache_limit_mb: default_cache_limit_mb(),
        }
    }
}

impl Config {
    /// 解析派生缓存根目录：空串用默认 `data/cache`；相对路径按当前应用根解释。
    pub fn cache_root(&self) -> PathBuf {
        let raw = self.cache_dir.trim();
        if raw.is_empty() {
            return paths::default_cache_dir();
        }
        let path = PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            paths::app_root().join(path)
        }
    }

    pub fn path() -> PathBuf {
        paths::data_dir().join("config.toml")
    }

    pub fn load() -> Self {
        let path = Self::path();
        let Some(text) = crate::persist::read_text(&path) else {
            return Self::default();
        };
        let has_effect_section = toml::from_str::<toml::Value>(&text)
            .ok()
            .is_some_and(|v| v.get("lyric_effect").is_some());
        let mut config: Config = match toml::from_str(&text) {
            Ok(config) => config,
            Err(reason) => {
                tracing::error!(error = %reason, "config.toml 解析失败，使用默认配置");
                crate::persist::quarantine(&path);
                Self::default()
            }
        };
        config.migrate_legacy_lyric_effect(has_effect_section);
        config.relocate_to_current_root();
        config
    }

    /// 旧配置没有 `[lyric_effect]` 表时，把历史「非当前行模糊」设置迁移进新效果表。
    fn migrate_legacy_lyric_effect(&mut self, has_effect_section: bool) {
        if !has_effect_section && self.lyric_blur_others {
            self.lyric_effect.blur_enabled = true;
            self.lyric_effect.blur_strength = self.lyric_blur_strength.clamp(0.0, 1.0);
        }
    }

    /// 整个应用文件夹搬走后，把曲库与续播路径一起迁到当前根目录。
    fn relocate_to_current_root(&mut self) {
        let root = paths::app_root();
        let old = self.saved_root.clone();
        self.relocate_paths(old.as_deref(), &root);
    }

    /// 可独立测试的路径迁移：old 为写入配置时的应用根，root 为当前应用根。
    fn relocate_paths(&mut self, old: Option<&std::path::Path>, root: &std::path::Path) {
        match old.filter(|old| *old != root) {
            Some(old) => {
                self.music_dir = paths::relocate(&self.music_dir, old, root);
                self.last_track = paths::relocate_str(&self.last_track, old, root);
                self.last_queue = self
                    .last_queue
                    .iter()
                    .map(|entry| paths::relocate_str(entry, old, root))
                    .collect();
                self.cache_dir = paths::relocate_str(&self.cache_dir, old, root);
                tracing::info!(from = %old.display(), to = %root.display(), "配置路径已随应用目录迁移");
            }
            None => {
                if self.music_dir.is_relative() {
                    self.music_dir = root.join(&self.music_dir);
                } else if paths::looks_like_stale_build_path(&self.music_dir) {
                    tracing::info!(dir = %self.music_dir.display(), "旧配置指向开发目录，改用应用内曲库");
                    self.music_dir = root.join("music");
                    self.last_track.clear();
                    self.last_queue.clear();
                }
            }
        }
        // 无论是否搬迁，落盘为相对路径的续播记录都要解析回当前根目录下的绝对路径。
        self.last_track = paths::relocate_str(&self.last_track, root, root);
        self.last_queue = self
            .last_queue
            .iter()
            .map(|entry| paths::relocate_str(entry, root, root))
            .collect();
        self.cache_dir = paths::relocate_str(&self.cache_dir, root, root);
        self.saved_root = Some(root.to_path_buf());
    }

    pub fn save(&self) {
        let path = Self::path();
        // 内存里始终用绝对路径；落盘时应用内的压成相对路径，文件夹可直接整体搬走。
        let root = paths::app_root();
        let mut out = self.clone();
        out.music_dir = paths::portable(&self.music_dir, &root);
        out.last_track = paths::portable_str(&self.last_track, &root);
        out.last_queue = self
            .last_queue
            .iter()
            .map(|entry| paths::portable_str(entry, &root))
            .collect();
        out.cache_dir = paths::portable_str(&self.cache_dir, &root);
        out.saved_root = Some(root);
        match toml::to_string_pretty(&out) {
            Ok(text) => {
                if let Err(reason) = crate::persist::write_atomic(&path, &text) {
                    tracing::error!(error = %reason, "写入 config.toml 失败");
                }
            }
            Err(reason) => tracing::error!(error = %reason, "序列化 config.toml 失败"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_without_new_fields_loads() {
        // 旧版 config 只有三个字段，新增字段需带默认值，保证向后兼容
        let old = r#"
music_dir = "D:\\music"
volume = 0.5
mode = "one"
"#;
        let cfg: Config = toml::from_str(old).expect("旧配置应能解析");
        assert_eq!(cfg.accent, "red");
        assert_eq!(cfg.view_mode, "list");
        assert_eq!(cfg.mode, "one");
        assert_eq!(cfg.theme, "dark");
        assert!(!cfg.scale_with_window, "字体随窗口缩放默认关闭");
        assert!(cfg.resume, "启动恢复播放默认开启");
        assert!(!cfg.nav_collapsed, "侧栏默认展开");
        assert_eq!(cfg.sort, "title:asc", "默认按标题升序");
        assert_eq!(cfg.shuffle_insert, "insert", "默认立即插播");
        assert_eq!(cfg.import_mode, "copy", "默认复制导入");
        assert_eq!(cfg.last_scope, "all", "旧配置默认归属音乐库");
        assert_eq!(cfg.eq_gains.len(), 10);
        assert_eq!(cfg.lyric_font_scale, 1.0);
        assert!(cfg.lyric_bold);
        assert!(!cfg.lyric_blur_others);
        assert_eq!(cfg.lyric_blur_strength, 0.05);
        assert!(!cfg.lyric_effect.blur_enabled);
        assert_eq!(cfg.lyric_effect.blur_strength, 0.05);
        assert!(cfg.lyric_effect.fade_out_enabled);
        assert_eq!(
            cfg.lyric_effect.word_by_word_mode,
            crate::core::lyric_effect::WordByWordMode::Auto
        );
        assert!(cfg.lyric_base_color.is_empty());
        assert_eq!(cfg.glow_driver, "off", "旧配置的 off 现在表示正常呼吸");
        assert_eq!(cfg.aurora_mode, "normal", "旧配置默认正常极光");
        assert_eq!(cfg.list_mode, "infinite", "旧配置默认无限滚动");
        assert_eq!(cfg.page_size, 0, "旧配置页大小默认自适应");
        assert!(cfg.stats_playlist_duration, "旧配置默认统计歌单时长");
        assert_eq!(cfg.cache_dir, "", "旧配置缓存目录默认随应用根");
        assert_eq!(cfg.cache_limit_mb, 512, "旧配置缓存上限默认 512MB");
        assert_eq!(
            cfg.cache_root(),
            paths::default_cache_dir(),
            "空缓存目录解析为默认 data/cache"
        );
    }

    #[test]
    // 该测试刻意只改部分字段，其余走 Default 以顺带验证默认值也能序列化往返。
    #[allow(clippy::field_reassign_with_default)]
    fn save_then_load_round_trip() {
        let mut cfg = Config::default();
        cfg.accent = "blue".to_string();
        cfg.lyric_offset = 1.5;
        cfg.theme = "auto".to_string();
        cfg.scale_with_window = true;
        cfg.nav_collapsed = true;
        cfg.last_track = "track.flac".to_string();
        cfg.last_position = 42.5;
        cfg.last_scope = "playlist:2".to_string();
        cfg.last_queue = vec!["a.flac".to_string(), "b.flac".to_string()];
        cfg.sort = "artist:desc".to_string();
        cfg.sorts
            .insert("all".to_string(), "artist:desc".to_string());
        cfg.sorts
            .insert("liked".to_string(), "title:asc".to_string());
        cfg.sorts
            .insert("playlist:2".to_string(), "artist:asc".to_string());
        cfg.eq_enabled = true;
        cfg.eq_gains[3] = 4.5;
        cfg.lyric_base_color = "#8a8f9c".to_string();
        cfg.lyric_sing_color = "#ff4d6d".to_string();
        cfg.lyric_font_scale = 1.3;
        cfg.lyric_bold = false;
        cfg.lyric_blur_others = true;
        cfg.lyric_blur_strength = 0.8;
        cfg.glow_driver = "fft".to_string();
        cfg.aurora_mode = "reduced".to_string();
        cfg.list_mode = "paged".to_string();
        cfg.page_size = 26;
        cfg.stats_playlist_duration = false;
        cfg.cache_dir = r"D:\cache\rhythm".to_string();
        cfg.cache_limit_mb = 256;
        let text = toml::to_string_pretty(&cfg).unwrap();
        let loaded: Config = toml::from_str(&text).unwrap();
        assert_eq!(loaded.accent, "blue");
        assert_eq!(loaded.lyric_offset, 1.5);
        assert_eq!(loaded.theme, "auto");
        assert!(loaded.scale_with_window);
        assert!(loaded.nav_collapsed);
        assert_eq!(loaded.last_track, "track.flac");
        assert_eq!(loaded.last_position, 42.5);
        assert_eq!(loaded.last_scope, "playlist:2");
        assert_eq!(loaded.last_queue, vec!["a.flac", "b.flac"]);
        assert_eq!(loaded.sort, "artist:desc");
        assert_eq!(
            loaded.sorts.get("all").map(String::as_str),
            Some("artist:desc")
        );
        assert_eq!(
            loaded.sorts.get("liked").map(String::as_str),
            Some("title:asc")
        );
        assert_eq!(
            loaded.sorts.get("playlist:2").map(String::as_str),
            Some("artist:asc")
        );
        assert!(loaded.eq_enabled);
        assert_eq!(loaded.eq_gains[3], 4.5);
        assert_eq!(loaded.music_dir, cfg.music_dir);
        assert_eq!(loaded.lyric_base_color, "#8a8f9c");
        assert_eq!(loaded.lyric_sing_color, "#ff4d6d");
        assert_eq!(loaded.lyric_font_scale, 1.3);
        assert!(!loaded.lyric_bold);
        assert!(loaded.lyric_blur_others);
        assert_eq!(loaded.lyric_blur_strength, 0.8);
        assert_eq!(loaded.glow_driver, "fft");
        assert_eq!(loaded.aurora_mode, "reduced");
        assert_eq!(loaded.list_mode, "paged");
        assert_eq!(loaded.page_size, 26);
        assert!(!loaded.stats_playlist_duration);
        assert_eq!(loaded.cache_dir, r"D:\cache\rhythm");
        assert_eq!(loaded.cache_limit_mb, 256);
        assert_eq!(loaded.cache_root(), PathBuf::from(r"D:\cache\rhythm"));
    }

    #[test]
    // 逐字段改写是为了复用 Default 的默认值，顺带验证新字段的缺省行为。
    #[allow(clippy::field_reassign_with_default)]
    fn config_paths_follow_app_folder() {
        use std::path::Path;
        let old = Path::new(r"C:\OldApp");
        let new = Path::new(r"D:\NewApp");
        let mut cfg = Config::default();
        cfg.music_dir = old.join("music");
        cfg.last_track = old
            .join("music")
            .join("a.flac")
            .to_string_lossy()
            .into_owned();
        cfg.last_queue = vec![
            old.join("music")
                .join("b.flac")
                .to_string_lossy()
                .into_owned(),
        ];
        cfg.saved_root = Some(old.to_path_buf());

        cfg.relocate_paths(Some(old), new);
        assert_eq!(cfg.music_dir, new.join("music"));
        assert_eq!(
            cfg.last_track,
            new.join("music").join("a.flac").to_string_lossy()
        );
        assert_eq!(
            cfg.last_queue,
            vec![new.join("music").join("b.flac").to_string_lossy()]
        );
        assert_eq!(paths::portable(&cfg.music_dir, new), Path::new("music"));
        assert_eq!(cfg.saved_root, Some(new.to_path_buf()));
    }

    #[test]
    // 只关注路径字段，其余沿用 Default。
    #[allow(clippy::field_reassign_with_default)]
    fn relative_paths_resolve_on_normal_restart() {
        use std::path::Path;
        let root = Path::new(r"D:\NewApp");
        let mut cfg = Config::default();
        cfg.music_dir = Path::new("music").to_path_buf();
        cfg.last_track = "music/a.flac".into();
        cfg.last_queue = vec!["music/b.flac".into()];
        cfg.saved_root = Some(root.to_path_buf());

        cfg.relocate_paths(Some(root), root);
        assert_eq!(cfg.music_dir, root.join("music"));
        assert_eq!(
            cfg.last_track,
            root.join("music").join("a.flac").to_string_lossy()
        );
        assert_eq!(
            cfg.last_queue,
            vec![root.join("music").join("b.flac").to_string_lossy()]
        );
    }

    #[test]
    fn legacy_blur_flag_migrates_only_when_effect_section_absent() {
        let mut cfg = Config::default();
        cfg.lyric_blur_others = true;
        cfg.lyric_blur_strength = 0.8;
        cfg.migrate_legacy_lyric_effect(false);
        assert!(cfg.lyric_effect.blur_enabled);
        assert!((cfg.lyric_effect.blur_strength - 0.8).abs() < 1e-6);

        // 已显式写过 [lyric_effect]：尊重新配置，不被旧布尔值覆盖。
        let mut explicit = Config::default();
        explicit.lyric_blur_others = true;
        explicit.lyric_blur_strength = 0.8;
        explicit.lyric_effect.blur_enabled = false;
        explicit.migrate_legacy_lyric_effect(true);
        assert!(!explicit.lyric_effect.blur_enabled);
        assert_eq!(explicit.lyric_effect.blur_strength, 0.05);
    }
}
