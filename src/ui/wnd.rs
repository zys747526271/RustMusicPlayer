//! Windows 窗口润色：给无边框窗口加系统圆角。
//!
//! 去掉系统标题栏后，Win11 默认不再给窗口圆角（是有标题栏时才自动圆）。
//! 这里在启动后用 `DwmSetWindowAttribute(DWMWA_WINDOW_CORNER_PREFERENCE)` 补上，
//! 失败（Win10 等）就静默跳过，不影响使用。

#[cfg(windows)]
pub fn round_corners(title: &str) {
    use std::ffi::c_void;

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    }

    let desired: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    std::thread::spawn(move || {
        // 窗口在 eframe 初始化过程中创建，这里轮询等待它出现（最多 6 秒）
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let hwnd = unsafe { FindWindowW(std::ptr::null(), desired.as_ptr()) };
            if hwnd == 0 {
                continue;
            }
            // DWMWA_WINDOW_CORNER_PREFERENCE = 33，DWMWCP_ROUNDLARGE = 3
            // 用大圆角档，与全局统一圆角（theme::RADIUS = 16px，卡片/播放栏/预选框
            // / 控件底色共用）的视觉语言一致。DWM 只能取预设档、无法精确到像素，
            // ROUNDLARGE 是最接近 16px 的一档；小圆角档 DWMWCP_ROUND(2) 明显偏小。
            let preference: u32 = 3;
            let result = unsafe {
                DwmSetWindowAttribute(hwnd, 33, &preference as *const u32 as *const c_void, 4)
            };
            if result == 0 {
                tracing::debug!("已启用窗口圆角");
            } else {
                tracing::debug!(code = result, "DWM 圆角不可用（系统版本较早）");
            }
            return;
        }
        tracing::debug!("等待窗口句柄超时，跳过圆角设置");
    });
}

#[cfg(not(windows))]
pub fn round_corners(_title: &str) {}
