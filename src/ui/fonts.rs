//! 字体：内置开源字体 Noto Sans SC（SIL Open Font License 1.1），常规 + 粗体两套字族。
//!
//! 为什么要两套字族：egui 的 `RichText::strong()` 只改颜色不改字重，真正的加粗必须
//! 绑定一个独立的 `FontFamily`。这里注册 `FontFamily::Name("ui-bold")`，界面里的标题、
//! 表头、当前曲目名用粗体族，正文用常规族。
//!
//! 字体在编译期用 `include_bytes!` 内嵌进可执行文件：只复制一个 exe 到用户目录也能
//! 正常显示中文与粗体，不依赖开发机上的 `assets/fonts/`。若 exe 同级放了
//! `assets/fonts/` 且文件有效，则用外部文件覆盖内嵌版本，方便临时替换字体。

use crate::paths;
use eframe::egui;

/// 常规字族名
pub const REGULAR: &str = "ui-regular";
/// 粗体字族名
pub const BOLD: &str = "ui-bold";

/// 随包分发的常规体与粗体（内嵌字节 + 文件名）。
const BUNDLED: [(&str, &str, &[u8]); 2] = [
    (
        REGULAR,
        "NotoSansSC-Regular.otf",
        include_bytes!("../../assets/fonts/NotoSansSC-Regular.otf"),
    ),
    (
        BOLD,
        "NotoSansSC-Bold.otf",
        include_bytes!("../../assets/fonts/NotoSansSC-Bold.otf"),
    ),
];

/// 取字族：`bold = true` 时用粗体族。
pub fn family(bold: bool) -> egui::FontFamily {
    if bold {
        egui::FontFamily::Name(BOLD.into())
    } else {
        egui::FontFamily::Proportional
    }
}

/// 取字体：`bold` 决定字重。
pub fn font(size: f32, bold: bool) -> egui::FontId {
    egui::FontId::new(size, family(bold))
}

/// 按 BetterLyrics 的 11 档字重取字族。
///
/// 项目内嵌 Noto Sans SC 只有 Regular / Bold 两档，无法渲染 11 个真实字重。
/// 这里用「系统字体 + 内嵌兜底」做最接近的映射：
/// - Thin / ExtraLight / Light / SemiLight（0~3）→ 系统细体 msyhl（雅黑 Light），兜底 Regular
/// - Normal / Medium / SemiLight（4~6）→ 常规族
/// - Bold / ExtraBold / Black / ExtraBlack（7~10）→ 粗体族（内嵌 Noto Bold）
/// 索引来自 `FontWeight::index()`（0..10）。
pub fn font_for_weight(size: f32, weight_index: usize) -> egui::FontId {
    match weight_index {
        0..=3 => egui::FontId::new(size, egui::FontFamily::Name(LIGHT.into())),
        4..=6 => egui::FontId::new(size, egui::FontFamily::Proportional),
        _ => egui::FontId::new(size, egui::FontFamily::Name(BOLD.into())),
    }
}

/// 细体字族名（映射 BetterLyrics 的 Thin~SemiLight）。
pub const LIGHT: &str = "ui-light";

/// 注册字体。重复调用是幂等的（每帧都会走一次全局样式，但字体只设置一次）。
pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut loaded_regular = false;
    let mut loaded_bold = false;

    // 内嵌字体兜底：exe 单独复制到任何目录都有中文与粗体。
    // 外部 assets/fonts 只是可选覆盖，路径同样从 app_root() 推导，绝不回退到编译期项目根。
    let override_dir = paths::app_root().join("assets").join("fonts");
    for (key, file, embedded) in BUNDLED {
        let mut bytes = embedded.to_vec();
        let override_path = override_dir.join(file);
        if let Ok(external) = std::fs::read(&override_path) {
            if looks_like_font(&external) {
                tracing::info!(path = %override_path.display(), "使用外部字体覆盖内嵌版本");
                bytes = external;
            } else {
                tracing::warn!(path = %override_path.display(), "外部字体不完整，使用内嵌版本");
            }
        }
        if !looks_like_font(&bytes) {
            tracing::warn!(path = %file, len = bytes.len(), "内嵌字体异常，跳过");
            continue;
        }
        fonts
            .font_data
            .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
        match key {
            REGULAR => loaded_regular = true,
            BOLD => loaded_bold = true,
            _ => {}
        }
    }

    // 常规族：内置字体优先，其余字形（emoji 等）继续用 egui 自带字体兜底
    let mut regular_chain: Vec<String> = Vec::new();
    if loaded_regular {
        regular_chain.push(REGULAR.to_owned());
    }
    if let Some(fallback) = system_cjk_font(&mut fonts) {
        regular_chain.push(fallback);
    }

    let proportional = fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default();
    for (index, key) in regular_chain.iter().enumerate() {
        proportional.insert(index.min(proportional.len()), key.clone());
    }
    let proportional_chain = proportional.clone();
    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .extend(regular_chain.iter().cloned());

    // 粗体族：没有粗体文件时直接复用常规族，避免 `FontFamily::Name` 找不到字体时 panic
    let mut bold_chain: Vec<String> = Vec::new();
    if loaded_bold {
        bold_chain.push(BOLD.to_owned());
    }
    bold_chain.extend(proportional_chain.iter().cloned());
    if bold_chain.is_empty() {
        bold_chain.push("Ubuntu-Light".to_owned());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(BOLD.into()), bold_chain);

    // 细体族：优先用系统雅黑 Light（msyhl.ttc），缺失时回退到常规族。
    // 用于 BetterLyrics 11 档字重里的 Thin~SemiLight 四档。
    let mut light_chain: Vec<String> = Vec::new();
    if let Some(light) = system_light_font(&mut fonts) {
        light_chain.push(light);
    }
    light_chain.extend(proportional_chain.iter().cloned());
    if light_chain.is_empty() {
        light_chain.push("Ubuntu-Light".to_owned());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(LIGHT.into()), light_chain);

    ctx.set_fonts(fonts);
    tracing::info!(
        bundled_regular = loaded_regular,
        bundled_bold = loaded_bold,
        "字体已加载（Noto Sans SC / 系统回退）"
    );
}

/// 粗检字体文件是否完整：sfnt 魔数 + 表目录是否越界。
///
/// 下载中断产生的半截文件如果直接交给 egui，会在字体解析处 panic，
/// 所以在加载前先挡一道，缺失或不完整时自动退回系统字体。
fn looks_like_font(bytes: &[u8]) -> bool {
    if bytes.len() < 200_000 {
        return false;
    }
    let magic_ok = matches!(
        &bytes[..4],
        b"OTTO" | b"true" | b"ttcf" | [0x00, 0x01, 0x00, 0x00]
    );
    if !magic_ok {
        return false;
    }
    let read_u16 = |offset: usize| -> Option<usize> {
        let slice = bytes.get(offset..offset + 2)?;
        Some(u16::from_be_bytes([slice[0], slice[1]]) as usize)
    };
    let read_u32 = |offset: usize| -> Option<usize> {
        let slice = bytes.get(offset..offset + 4)?;
        Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize)
    };
    let Some(tables) = read_u16(4) else {
        return false;
    };
    let directory_end = 12 + tables * 16;
    if tables == 0 || directory_end > bytes.len() {
        return false;
    }
    for index in 0..tables {
        let record = 12 + index * 16;
        let Some(offset) = read_u32(record + 8) else {
            return false;
        };
        let Some(length) = read_u32(record + 12) else {
            return false;
        };
        if offset.saturating_add(length) > bytes.len() {
            return false;
        }
    }
    true
}

/// 细体字重候选：雅黑 Light。缺失时 `font_for_weight` 会回退到常规族。
fn system_light_font(fonts: &mut egui::FontDefinitions) -> Option<String> {
    let candidates = [
        ("system-light", r"C:\Windows\Fonts\msyhl.ttc"),
        ("system-light-deng", r"C:\Windows\Fonts\Dengl.ttf"),
    ];
    for (key, path) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if !looks_like_font(&bytes) {
            continue;
        }
        fonts
            .font_data
            .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
        return Some(key.to_owned());
    }
    None
}

/// 内置字体缺失时用系统中文兜底：雅黑 > 黑体。
fn system_cjk_font(fonts: &mut egui::FontDefinitions) -> Option<String> {
    let candidates = [
        ("system-cjk", r"C:\Windows\Fonts\msyh.ttc"),
        ("system-cjk-light", r"C:\Windows\Fonts\msyhl.ttc"),
        ("system-cjk-hei", r"C:\Windows\Fonts\simhei.ttf"),
    ];
    for (key, path) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        fonts
            .font_data
            .insert(key.to_owned(), egui::FontData::from_owned(bytes).into());
        return Some(key.to_owned());
    }
    None
}
