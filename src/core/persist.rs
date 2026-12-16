//! 小体积持久化文件（config.toml / library.toml / 匹配缓存）的安全读写。
//!
//! 目标：写入中途断电、强杀进程、杀毒软件占用时，不把用户资料变成空文件。
//!
//! - 写入：先写同目录 `xxx.toml.tmp` → `fs::rename` 原子替换目标；
//!   替换前把旧的有效文件复制一份到 `xxx.toml.bak`。
//! - 读取失败：先把损坏文件改名隔离成 `xxx.toml.bad-<时间戳>`，
//!   再降级到默认值，绝不让下一次保存直接覆盖掉可能可恢复的原文。

use std::io;
use std::path::{Path, PathBuf};

/// 写入用的临时文件路径（与目标同目录，保证 rename 是同一卷内的原子操作）。
fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// 备份文件路径：`config.toml` → `config.toml.bak`。
fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

/// 损坏文件隔离路径：`config.toml` → `config.toml.bad-20261216-161622-123`。
fn quarantine_path(path: &Path) -> PathBuf {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".bad-{now}-{}", std::process::id()));
    PathBuf::from(name)
}

/// 把文本安全地写入 `path`：tmp → 备份旧文件 → 原子替换。
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = temp_path(path);
    // 清掉上次异常退出残留的临时文件；即使失败也继续尝试覆盖写。
    let _ = std::fs::remove_file(&temp);
    std::fs::write(&temp, text)?;
    // 旧文件留一份可用备份。备份失败只告警，不阻断正常保存。
    if path.exists()
        && let Err(reason) = std::fs::copy(path, backup_path(path))
    {
        tracing::warn!(path = %path.display(), error = %reason, "备份旧配置失败");
    }
    if let Err(reason) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(reason);
    }
    Ok(())
}

/// 读取文本；不存在返回 `None`，其它读取错误同样按「无文件」处理并告警。
pub fn read_text(path: &Path) -> Option<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(reason) if reason.kind() == std::io::ErrorKind::NotFound => None,
        Err(reason) => {
            tracing::warn!(path = %path.display(), error = %reason, "读取持久化文件失败");
            None
        }
    }
}

/// 把解析失败的原文件改名保留（`.bad-<时间戳>`），避免下次保存悄悄覆盖，
/// 也方便用户事后找回收藏。隔离失败只告警。
pub fn quarantine(path: &Path) {
    if !path.exists() {
        return;
    }
    let target = quarantine_path(path);
    match std::fs::rename(path, &target) {
        Ok(()) => tracing::warn!(
            file = %path.display(),
            backup = %target.display(),
            "持久化文件解析失败，已隔离备份并使用默认值"
        ),
        Err(reason) => tracing::warn!(
            file = %path.display(),
            error = %reason,
            "隔离损坏的持久化文件失败（原文件保留）"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "rmp_persist_test_{}_{}_{}",
            std::process::id(),
            name,
            unique
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn write_atomic_replaces_and_keeps_backup() {
        let dir = scratch("atomic");
        let path = dir.join("nested").join("config.toml");
        write_atomic(&path, "first = 1\n").unwrap();
        assert_eq!(read_text(&path).as_deref(), Some("first = 1\n"));
        write_atomic(&path, "first = 2\n").unwrap();
        assert_eq!(read_text(&path).as_deref(), Some("first = 2\n"));
        assert_eq!(
            read_text(&backup_path(&path)).as_deref(),
            Some("first = 1\n"),
            "应保留上一份完好配置作为 .bak"
        );
        assert!(!temp_path(&path).exists(), "临时文件应在替换后消失");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quarantine_preserves_broken_file() {
        let dir = scratch("quarantine");
        let path = dir.join("library.toml");
        std::fs::write(&path, "broken = = =").unwrap();
        quarantine(&path);
        assert!(!path.exists(), "损坏文件应被移走");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        assert_eq!(leftovers.len(), 1, "损坏原文应保留一份");
        assert!(
            leftovers[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains(".bad-")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
