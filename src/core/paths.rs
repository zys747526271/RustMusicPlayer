//! 运行期路径约定：**所有路径都从应用根目录推导，绝不在发布版里写死开发目录**。
//!
//! - 调试构建：应用根目录 = 仓库根（`CARGO_MANIFEST_DIR`），开发时直接看到 data/logs/music。
//! - 发布构建：应用根目录 = 可执行文件所在目录，免安装版复制整个文件夹到任何位置都自包含。
//!
//! 首次启动会一次性创建应用根、`data/`、`data/artwork/`、`logs/`、`music/`。
//! 配置里保存的应用内路径写成相对路径；老版本留下的绝对路径按「写入时的应用根」
//! 重定位到当前根目录，避免整个文件夹搬走后仍指向开发机上的旧位置。
//!
//! 应用根可被环境变量 `MP_APP_ROOT` 覆盖（便携部署 / 单元测试隔离）；
//! 测试构建默认落到进程专属临时目录，绝不污染仓库里真实的 logs/ 与 data/artwork/。

use std::path::{Path, PathBuf};

/// 编译期项目根，仅用于识别老配置里遗留的开发路径（**只读比较，不用于任何写盘**）。
const LEGACY_BUILD_ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 应用根目录覆盖变量。设置后 logs/、data/、music/ 全部落到指定目录。
pub const APP_ROOT_ENV: &str = "MP_APP_ROOT";

/// 把「显式的根目录覆盖值」解析成路径：空白视为未设置。
///
/// 抽成纯函数是为了能在单测里覆盖分支，而不去改动进程级环境变量
/// （并行测试同时 set/remove env 会互相踩，edition 2024 下还是 unsafe）。
pub(crate) fn override_root(explicit: Option<&str>) -> Option<PathBuf> {
    explicit
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// 应用根目录。
///
/// 优先级：`MP_APP_ROOT` 环境变量 > 测试构建临时根 > 调试版项目根 / 发布版 exe 所在目录。
pub fn app_root() -> PathBuf {
    if let Ok(value) = std::env::var(APP_ROOT_ENV)
        && let Some(root) = override_root(Some(&value))
    {
        return root;
    }
    default_app_root()
}

/// 没有环境变量覆盖时的默认根目录（测试 / 调试 / 发布三种构建各自隔离）。
#[cfg(test)]
fn default_app_root() -> PathBuf {
    // 所有单元测试共享一个进程级临时根，互不干扰也不污染仓库。
    static TEST_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    TEST_ROOT
        .get_or_init(|| {
            std::env::temp_dir().join(format!("rhythm_music_test_{}", std::process::id()))
        })
        .clone()
}

#[cfg(not(test))]
fn default_app_root() -> PathBuf {
    #[cfg(debug_assertions)]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }
    #[cfg(not(debug_assertions))]
    {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// 配置 / 缓存 / 资料库所在目录。
pub fn data_dir() -> PathBuf {
    app_root().join("data")
}

/// 在线同步的链接曲目附属资产目录（历史 data，不随缓存目录迁移）。
pub fn artwork_dir() -> PathBuf {
    data_dir().join("artwork")
}

/// 派生缓存默认目录：`data/cache`。
///
/// 歌词解析结果、三档封面、推荐结果、随机权重等可重建的数据都落在这里。
/// 用户可在设置里改到其它目录；历史 `data/artwork`、`match_cache.toml`、
/// `library.toml` 仍留在原处，改目录时不迁移。
pub fn default_cache_dir() -> PathBuf {
    data_dir().join("cache")
}

/// 日志目录（跟随应用，不能写回编译期项目根）。
pub fn log_dir() -> PathBuf {
    app_root().join("logs")
}

/// 默认曲库目录：应用根目录下的 `music`。
pub fn default_music_dir() -> PathBuf {
    app_root().join("music")
}

/// 在指定根目录下一口气创建应用需要的全部目录。
pub fn ensure_app_dirs_in(root: &Path) -> std::io::Result<()> {
    for dir in [
        root.to_path_buf(),
        root.join("data"),
        root.join("data").join("index"),
        artwork_dir_in(root),
        root.join("logs"),
        root.join("music"),
    ] {
        std::fs::create_dir_all(dir)?;
    }
    // 功能优先缓存骨架：新布局随应用目录一起初始化，不迁移历史 data。
    crate::cache_layout::ensure_layout(&root.join("data").join("cache"));
    Ok(())
}

fn artwork_dir_in(root: &Path) -> PathBuf {
    root.join("data").join("artwork")
}

/// 在当前应用根下创建完整目录结构，返回根目录。
pub fn ensure_app_dirs() -> std::io::Result<PathBuf> {
    let root = app_root();
    ensure_app_dirs_in(&root)?;
    Ok(root)
}

/// 确保曲库目录存在，返回其路径。
pub fn ensure_music_dir(dir: &Path) -> PathBuf {
    if !dir.exists() {
        if let Err(reason) = std::fs::create_dir_all(dir) {
            tracing::warn!(dir = %dir.display(), error = %reason, "创建音乐目录失败");
        } else {
            tracing::info!(dir = %dir.display(), "已创建音乐目录");
        }
    }
    dir.to_path_buf()
}

/// 老配置里指向编译目录或 `target/{debug,release}` 的路径：搬到别处后应丢弃。
pub fn looks_like_stale_build_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    if path.starts_with(Path::new(LEGACY_BUILD_ROOT)) {
        return true;
    }
    path.components()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| {
            pair[0].as_os_str() == "target"
                && matches!(pair[1].as_os_str().to_str(), Some("debug" | "release"))
        })
}

/// 把「旧应用根下的绝对路径」搬到新应用根；应用外的路径（用户自己选的曲库）原样保留。
///
/// 相对路径总是相对当前根目录解释；空路径保持空，避免误生成根目录本身。
pub fn relocate(path: &Path, old_root: &Path, new_root: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }
    if path.is_relative() {
        return new_root.join(path);
    }
    match path.strip_prefix(old_root) {
        Ok(relative) if !relative.as_os_str().is_empty() => new_root.join(relative),
        Ok(_) => new_root.to_path_buf(),
        Err(_) => path.to_path_buf(),
    }
}

/// 保存时把应用内路径压成相对路径；应用外路径仍写绝对路径。
pub fn portable(path: &Path, root: &Path) -> PathBuf {
    if path.as_os_str().is_empty() {
        return PathBuf::new();
    }
    match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.to_path_buf(),
        Ok(_) => PathBuf::from("."),
        Err(_) => path.to_path_buf(),
    }
}

/// 统一路径字符串分隔符，避免配置里出现 `D:\app\music/a.flac` 这种混合写法。
fn normalize_separators(value: &str) -> String {
    if cfg!(windows) {
        value.replace('/', "\\")
    } else {
        value.to_string()
    }
}

/// 字符串形式的 [`relocate`]：相对项按新根目录解析，应用外的绝对路径原样保留。
///
/// 传 `old_root == new_root` 就是「普通启动时把保存的相对路径解析回绝对路径」。
pub fn relocate_str(value: &str, old_root: &Path, new_root: &Path) -> String {
    if value.is_empty() {
        return String::new();
    }
    let normalized = normalize_separators(value);
    relocate(Path::new(&normalized), old_root, new_root)
        .to_string_lossy()
        .into_owned()
}

/// 字符串形式的 [`portable`]。
pub fn portable_str(value: &str, root: &Path) -> String {
    if value.is_empty() {
        return String::new();
    }
    let normalized = normalize_separators(value);
    let path = Path::new(&normalized);
    if path.is_absolute() {
        portable(path, root).to_string_lossy().into_owned()
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_root_parses_only_nonblank_values() {
        assert_eq!(
            override_root(Some(r"D:\tmp\rmp")),
            Some(PathBuf::from(r"D:\tmp\rmp"))
        );
        assert_eq!(override_root(Some("   ")), None);
        assert_eq!(override_root(Some("")), None);
        assert_eq!(override_root(None), None);
        // 首尾空白应被去掉，避免路径末尾多出空格导致找不到目录。
        assert_eq!(
            override_root(Some("  /tmp/rmp  ")),
            Some(PathBuf::from("/tmp/rmp"))
        );
    }

    #[test]
    fn test_build_root_is_isolated_from_repo() {
        // 外部显式设置 MP_APP_ROOT 时以它为准，跳过隔离断言。
        if std::env::var(APP_ROOT_ENV).is_ok() {
            return;
        }
        // 测试构建下 app_root 必须是临时目录，绝不落在编译期项目根。
        let root = app_root();
        assert!(
            !root.starts_with(LEGACY_BUILD_ROOT),
            "测试根不应污染仓库目录：{}",
            root.display()
        );
        assert!(
            root.starts_with(std::env::temp_dir()),
            "测试根应位于系统临时目录：{}",
            root.display()
        );
    }

    #[test]
    fn default_music_dir_named_music() {
        assert_eq!(
            default_music_dir().file_name().and_then(|n| n.to_str()),
            Some("music")
        );
    }

    #[test]
    fn data_dir_under_app_root() {
        assert_eq!(data_dir(), app_root().join("data"));
        assert_eq!(log_dir(), app_root().join("logs"));
        assert_eq!(artwork_dir(), data_dir().join("artwork"));
    }

    #[test]
    fn ensure_app_dirs_creates_full_layout() {
        let base = std::env::temp_dir().join(format!(
            "rmp_paths_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&base);
        ensure_app_dirs_in(&base).unwrap();
        for dir in ["data", "data/artwork", "logs", "music"] {
            assert!(base.join(dir).is_dir(), "缺少目录 {dir}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn relocate_app_internal_but_keep_external() {
        let old = Path::new(r"C:\apps\OldPlayer");
        let new = Path::new(r"D:\apps\NewPlayer");
        assert_eq!(
            relocate(&old.join("music").join("a.mp3"), old, new),
            new.join("music").join("a.mp3")
        );
        assert_eq!(
            relocate(Path::new(r"E:\shared\songs"), old, new),
            Path::new(r"E:\shared\songs")
        );
        assert_eq!(
            relocate(Path::new("music/a.mp3"), old, new),
            new.join("music/a.mp3")
        );
    }

    #[test]
    fn portable_round_trip() {
        let root = Path::new(r"D:\apps\NewPlayer");
        let absolute = root.join("music").join("a.mp3");
        let relative = portable(&absolute, root);
        assert_eq!(relative, Path::new("music/a.mp3"));
        assert_eq!(relocate(&relative, root, root), absolute);
        assert_eq!(
            portable(Path::new(r"E:\shared\songs"), root),
            Path::new(r"E:\shared\songs")
        );
    }

    #[test]
    fn detect_stale_build_paths() {
        assert!(looks_like_stale_build_path(
            &Path::new(LEGACY_BUILD_ROOT).join("music")
        ));
        assert!(looks_like_stale_build_path(Path::new(
            r"C:\project\target\release\music"
        )));
        assert!(!looks_like_stale_build_path(Path::new(
            r"D:\apps\Player\music"
        )));
        assert!(!looks_like_stale_build_path(Path::new("music")));
    }
}
