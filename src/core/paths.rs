//! 运行期路径约定：**所有路径都从应用根目录推导，绝不在发布版里写死开发目录**。
//!
//! - 调试构建：应用根目录 = 仓库根（`CARGO_MANIFEST_DIR`），开发时直接看到 data/logs/music。
//! - 发布构建：应用根目录 = 可执行文件所在目录，免安装版复制整个文件夹到任何位置都自包含。
//!
//! 首次启动会一次性创建应用根、`data/`、`data/artwork/`、`logs/`、`music/`。
//! 配置里保存的应用内路径写成相对路径；老版本留下的绝对路径按「写入时的应用根」
//! 重定位到当前根目录，避免整个文件夹搬走后仍指向开发机上的旧位置。

use std::path::{Path, PathBuf};

/// 编译期项目根，仅用于识别老配置里遗留的开发路径（**只读比较，不用于任何写盘**）。
const LEGACY_BUILD_ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// 应用根目录。
pub fn app_root() -> PathBuf {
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

/// 在线同步的链接曲目附属资产目录。
pub fn artwork_dir() -> PathBuf {
    data_dir().join("artwork")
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
        artwork_dir_in(root),
        root.join("logs"),
        root.join("music"),
    ] {
        std::fs::create_dir_all(dir)?;
    }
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
