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
pub(crate) use core::{config, library, lyrics, paths, persist, shuffle, sort, store, text};
#[allow(unused_imports)]
pub(crate) use media::{artifacts, audio, cover, effects, embed, md5};
#[allow(unused_imports)]
pub(crate) use net::online;
#[allow(unused_imports)]
pub(crate) use ui::{fonts, icons, theme, widgets, wnd};

use eframe::egui;

fn main() -> eframe::Result<()> {
    // 先建好完整的应用目录（data / data/artwork / logs / music），再初始化日志；
    // 发布版全部落在 exe 所在目录，复制整个文件夹到任意位置即可独立运行。
    if let Err(reason) = paths::ensure_app_dirs() {
        eprintln!("创建应用目录失败：{reason}");
    }
    logging::init();
    tracing::info!(app_root = %paths::app_root().display(), "应用启动");

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default()
            // 默认尺寸保持在常见 1366×768 屏幕可用范围内；clamp 保证不会大过显示器
            .with_inner_size([1240.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_clamp_size_to_monitor_size(true)
            // 去掉系统标题栏，改用应用内自绘标题栏（缩放热区在 titlebar.rs 里实现）
            .with_decorations(false)
            .with_title(app::APP_TITLE),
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
