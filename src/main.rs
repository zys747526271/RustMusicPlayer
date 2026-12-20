// GUI 程序使用 windows 子系统：双击 exe 运行时不再额外弹出黑色命令行窗口。
// 日志仍写入 logs/ 目录，控制台输出丢失不影响使用；调试时可通过 RUST_LOG 与日志文件排查。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// 分层模块：core（领域）/ media（媒体资产）/ net（网络）/ ui（基础控件）/ app（界面）
mod app;
mod core;
mod logging;
mod media;
mod net;
mod ui;

// 兼容重导出：内部目录重组后，业务代码仍可用 crate::<module> 的短路径，
// 避免几十处调用点因目录调整而改动。
#[allow(unused_imports)]
pub(crate) use core::{
    cache, cache_layout, cache_store, config, greeting, heat, keymap, library, lyrics, marquee,
    paging, paths, persist, recommend, search, shuffle, sort, stats, store, text, word_lyrics,
};
#[allow(unused_imports)]
pub(crate) use media::{apo, artifacts, audio, cover, effects, embed, md5, smtc};
#[allow(unused_imports)]
pub(crate) use net::online;
#[allow(unused_imports)]
pub(crate) use ui::{fonts, icons, theme, widgets, wnd};

use eframe::egui;

/// 单实例守卫：持有期间阻止第二个实例启动，drop 时自动释放。
struct SingleInstance;

impl SingleInstance {
    fn acquire() -> Result<Self, String> {
        #[cfg(windows)]
        {
            // 具名 Mutex：进程退出（含强杀）由系统自动释放，比锁文件更可靠。
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn CreateMutexW(
                    attributes: *const std::ffi::c_void,
                    initial_owner: i32,
                    name: *const u16,
                ) -> isize;
                fn GetLastError() -> u32;
            }
            const ERROR_ALREADY_EXISTS: u32 = 183;
            let name: Vec<u16> = OsStr::new("RhythmMusicPlayer-SingleInstance")
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();
            let handle = unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) };
            if handle == 0 {
                return Err("创建单实例互斥体失败".to_string());
            }
            // 不关闭 handle：进程生命周期内一直持有，退出后系统自动回收。
            if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                return Err("已有实例正在运行".to_string());
            }
            Ok(Self)
        }
        #[cfg(not(windows))]
        {
            // 非 Windows：用独占创建的锁文件，进程退出后文件仍在但可由用户清除；
            // 本项目主平台是 Windows，这里只做基本兜底。
            let path = paths::data_dir().join("single-instance.lock");
            if path.exists() {
                return Err("已有实例正在运行".to_string());
            }
            std::fs::write(&path, std::process::id().to_string())
                .map_err(|reason| reason.to_string())?;
            Ok(Self)
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        #[cfg(not(windows))]
        {
            let _ = std::fs::remove_file(paths::data_dir().join("single-instance.lock"));
        }
    }
}

/// 生成一个 64×64 的窗口 / 任务栏图标：红色圆角底 + 白色音符，纯代码无需外部资源。
fn app_icon() -> egui::IconData {
    const S: usize = 64;
    let mut rgba = vec![0u8; S * S * 4];
    for y in 0..S {
        for x in 0..S {
            let i = (y * S + x) * 4;
            // 圆角矩形遮罩
            let edge = x.min(y).min(S - 1 - x).min(S - 1 - y);
            let corner = (x as i32 - 48).abs().min((y as i32 - 48).abs());
            let inside = edge >= 2 && (edge >= 10 || corner <= 10);
            if !inside {
                continue;
            }
            // 渐变红底
            let t = y as f32 / S as f32;
            rgba[i] = 232 - (t * 26.0) as u8;
            rgba[i + 1] = 54 + (t * 30.0) as u8;
            rgba[i + 2] = 84 + (t * 20.0) as u8;
            rgba[i + 3] = 255;
            // 白色音符：竖杆 + 椭圆符头
            let stem = (26..30).contains(&x) && (16..44).contains(&y);
            let head = ((x as f32 - 20.0) / 9.0).powi(2) + ((y as f32 - 43.0) / 6.0).powi(2) <= 1.0;
            let flag = (28..=38).contains(&x)
                && (16..24).contains(&y)
                && (y as f32) >= (18.0 + (x as f32 - 28.0) * 0.9);
            if stem || head || flag {
                rgba[i..i + 3].copy_from_slice(&[255, 255, 255]);
            }
        }
    }
    egui::IconData {
        rgba,
        width: S as u32,
        height: S as u32,
    }
}

fn main() -> eframe::Result<()> {
    // 先建好完整的应用目录（data / data/artwork / logs / music），再初始化日志；
    // 发布版全部落在 exe 所在目录，复制整个文件夹到任意位置即可独立运行。
    if let Err(reason) = paths::ensure_app_dirs() {
        eprintln!("创建应用目录失败：{reason}");
    }
    logging::init();
    // 发布版是 windows 子系统、没有控制台，panic 必须写进日志，否则崩溃信息完全丢失。
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "应用发生 panic");
        default_hook(info);
    }));
    tracing::info!(app_root = %paths::app_root().display(), "应用启动");

    // 单实例保护：双开会互踩 config.toml / library.toml。
    // 用应用根目录下的锁文件 + 文件锁，进程退出自动释放（含强杀）。
    let _single_instance_guard = match SingleInstance::acquire() {
        Ok(guard) => guard,
        Err(reason) => {
            tracing::error!(error = %reason, "已有实例正在运行");
            eprintln!("韵律Music 已在运行");
            return Ok(());
        }
    };

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            // 默认尺寸保持在常见 1366×768 屏幕可用范围内；clamp 保证不会大过显示器
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_clamp_size_to_monitor_size(true)
            // 去掉系统标题栏，改用应用内自绘标题栏（缩放热区在 titlebar.rs 里实现）
            .with_decorations(false)
            .with_title(app::APP_TITLE)
            .with_icon(app_icon()),
        ..Default::default()
    };

    // 无边框窗口补上系统圆角（Win11 生效）
    wnd::round_corners(app::APP_TITLE);

    eframe::run_native(
        app::APP_TITLE,
        options,
        Box::new(|cc| {
            app::setup_fonts(&cc.egui_ctx);
            Ok(Box::new(app::MusicApp::new(cc)))
        }),
    )
}
