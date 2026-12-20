//! 专辑封面：按需解码 + 有上限的纹理缓存 + 取色。
//!
//! 封面字节在曲库扫描阶段读取（应用内存储的封面、内嵌标签、同目录 cover.jpg），
//! 这里只在界面需要显示时才解码为 GPU 纹理，避免启动时一次性解码所有封面。
//!
//! 取色分两路：
//! - `colors`：整张图的主色，供播放条极光使用；
//! - `edges`：封面四边各自的代表色，供播放页那圈「围着封面转」的光晕使用。
//!
//! 两路都按色相距离筛选，保证深浅主题下都有足够对比，不再是单一红色光斑。

use eframe::egui::{self, Color32};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// 纹理缓存上限。列表一屏可见封面通常不足 30 张，64 足够避免反复解码，
/// 同时把 GPU 显存占用压到原来的三分之一以下。
const MAX_CACHED: usize = 64;

/// 曲库扫描时常驻内存的封面字节上限（像素边长）。取色只缩到 48px，
/// 显示纹理再从这份字节生成，640 足够覆盖所有显示尺寸且留足 2x 高分屏余量。
pub const STORED_COVER_MAX: u32 = 640;
/// 上传到 GPU 的纹理上限（像素边长）。播放页大封面显示上限 540px，
/// 1024 覆盖 2x 高分屏；再大的原图对其缩放后上传，避免显存浪费。
const TEXTURE_MAX: u32 = 1024;

/// 曲目封面原始字节：优先应用内存储（在线匹配写入），其次内嵌标签，
/// 最后才是同目录的 cover.jpg / folder.jpg。
pub fn load_bytes(path: &Path) -> Option<Vec<u8>> {
    use lofty::file::TaggedFileExt;

    // 1) 新功能目录 `artwork/<曲目>/original.jpg` / 大档缩略，再退历史 artwork。
    if let Some(target) = crate::cache_store::get_artwork_for(path, 640)
        .or_else(|| crate::cache_store::get_artwork_for(path, 240))
        && let Ok(bytes) = std::fs::read(target)
    {
        return Some(bytes);
    }
    if let Some(bytes) = crate::artifacts::read_cover(path) {
        return Some(bytes);
    }

    // 2) 内嵌封面（同样只接受 JPEG / PNG，跳过旧版本误嵌入的 WebP）
    if let Ok(tagged) = lofty::read_from_path(path) {
        for tag in tagged.tags() {
            if let Some(picture) = tag.pictures().first() {
                let data = picture.data();
                if !data.is_empty() && crate::artifacts::cover_format_supported(data) {
                    return Some(data.to_vec());
                }
            }
        }
    }

    // 3) 外置封面文件：先找本曲目专属（旧版匹配写入的 `<stem>.cover.jpg`），
    //    再退到文件夹公共封面。
    if let Some(parent) = path.parent() {
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut candidates: Vec<PathBuf> = Vec::new();
        if !stem.is_empty() {
            for suffix in ["cover.jpg", "cover.png"] {
                candidates.push(parent.join(format!("{stem}.{suffix}")));
            }
        }
        for name in ["cover.jpg", "cover.png", "folder.jpg", "folder.png"] {
            candidates.push(parent.join(name));
        }
        for candidate in candidates {
            if let Ok(bytes) = std::fs::read(&candidate)
                && !bytes.is_empty()
                && crate::artifacts::cover_format_supported(&bytes)
            {
                tracing::debug!(path = %candidate.display(), "使用外置封面");
                return Some(bytes);
            }
        }
    }
    None
}

/// 把封面字节等比缩到不超过 `max_side`，返回重新编码的 JPEG。
/// 已是小图（含非 JPEG 小图）时返回原字节，避免无谓重编码；解码失败也返回原字节。
/// 这样曲库只驻留显示所需的尺寸，而不是动辄几千像素的原图。
pub fn downscale_bytes(bytes: Vec<u8>, max_side: u32) -> Vec<u8> {
    let Ok(image) = image::load_from_memory(&bytes) else {
        return bytes;
    };
    let (w, h) = (image.width(), image.height());
    if w <= max_side && h <= max_side {
        return bytes;
    }
    let scaled = image.thumbnail(max_side, max_side);
    let mut buffer = std::io::Cursor::new(Vec::new());
    if scaled
        .write_to(&mut buffer, image::ImageFormat::Jpeg)
        .is_err()
    {
        return bytes;
    }
    buffer.into_inner()
}

/// 封面取色结果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DominantColors {
    /// 主色（供极光 / 背景使用）
    pub colors: [Color32; 3],
    /// 四边代表色，顺序为 上 / 右 / 下 / 左
    pub edges: [Color32; 4],
}

/// 封面取色的落盘快照。egui 的 Color32 不直接带 serde，这里用 RGBA 数组中转。
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct CoverColorSnapshot {
    colors: [[u8; 4]; 3],
    edges: [[u8; 4]; 4],
}

impl CoverColorSnapshot {
    fn from(colors: DominantColors) -> Self {
        let rgba = |c: Color32| [c.r(), c.g(), c.b(), c.a()];
        Self {
            colors: colors.colors.map(rgba),
            edges: colors.edges.map(rgba),
        }
    }

    fn into_colors(self) -> DominantColors {
        DominantColors {
            colors: self
                .colors
                .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)),
            edges: self
                .edges
                .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a)),
        }
    }
}

/// 适配明暗主题后的实际用色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeColors {
    pub aurora: [Color32; 3],
    pub glow: [Color32; 4],
}

impl DominantColors {
    /// 深色界面提亮提饱和，浅色界面压暗，保证与背景的对比度。
    pub fn for_theme(self, dark: bool) -> ThemeColors {
        let map = |c: Color32, floor: f32, ceil: f32| {
            let [h, s, l] = rgb_to_hsl(c);
            if dark {
                hsl_to_rgb(h, (s * 1.18).min(1.0), (l * 0.92 + 0.10).clamp(floor, ceil))
            } else {
                hsl_to_rgb(h, (s * 0.92).min(1.0), (l * 0.80).clamp(floor, ceil))
            }
        };
        ThemeColors {
            aurora: [
                map(self.colors[0], 0.24, 0.70),
                map(self.colors[1], 0.22, 0.68),
                map(self.colors[2], 0.26, 0.72),
            ],
            glow: [
                map(self.edges[0], 0.28, 0.66),
                map(self.edges[1], 0.28, 0.66),
                map(self.edges[2], 0.28, 0.66),
                map(self.edges[3], 0.28, 0.66),
            ],
        }
    }
}

/// 从封面字节提取主色与四边色。解码失败返回 None（调用方回退到强调色）。
pub fn dominant_colors(bytes: &[u8]) -> Option<DominantColors> {
    let image = image::load_from_memory(bytes).ok()?;
    let small = image.thumbnail(48, 48).to_rgba8();
    let (w, h) = (small.width().max(1), small.height().max(1));

    // ---------------- 四边取色：每边取内 22% 厚度的一条，去掉两端 18% 避开圆角
    let band = ((w.min(h) as f32 * 0.22) as u32).max(1);
    let margin_x = (w as f32 * 0.18) as u32;
    let margin_y = (h as f32 * 0.18) as u32;
    let strip = |x0: u32, x1: u32, y0: u32, y1: u32| -> Option<Color32> {
        let mut acc = (0u64, 0u64, 0u64, 0u64);
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                let [r, g, b, a] = small.get_pixel(x, y).0;
                if a < 40 {
                    continue;
                }
                acc.0 += r as u64;
                acc.1 += g as u64;
                acc.2 += b as u64;
                acc.3 += 1;
            }
        }
        if acc.3 < 4 {
            return None;
        }
        let n = acc.3;
        Some(Color32::from_rgb(
            (acc.0 / n) as u8,
            (acc.1 / n) as u8,
            (acc.2 / n) as u8,
        ))
    };
    let top = strip(margin_x, w - margin_x, 0, band);
    let bottom = strip(margin_x, w - margin_x, h.saturating_sub(band), h);
    let left = strip(0, band, margin_y, h - margin_y);
    let right = strip(w.saturating_sub(band), w, margin_y, h - margin_y);

    // ---------------- 主色：4bit 分桶 + 饱和度加权
    // 每个 4bit 颜色桶累计：像素数、R/G/B 通道和
    type ColorBucket = (u32, u64, u64, u64);
    let mut buckets: HashMap<(u8, u8, u8), ColorBucket> = HashMap::new();
    for pixel in small.pixels() {
        let [r, g, b, a] = pixel.0;
        if a < 40 {
            continue;
        }
        let key = (r >> 4, g >> 4, b >> 4);
        let entry = buckets.entry(key).or_insert((0, 0, 0, 0));
        entry.0 += 1;
        entry.1 += r as u64;
        entry.2 += g as u64;
        entry.3 += b as u64;
    }
    let mut candidates: Vec<(f32, Color32)> = buckets
        .values()
        .filter(|(count, ..)| *count >= 3)
        .map(|(count, r, g, b)| {
            let n = *count as u64;
            let color = Color32::from_rgb((r / n) as u8, (g / n) as u8, (b / n) as u8);
            let [_, s, l] = rgb_to_hsl(color);
            // 过黑 / 过白 / 灰扑扑的颜色对光效没有意义
            let useful = if l < 0.07 || l > 0.95 { 0.12 } else { 1.0 };
            let gray = if s < 0.06 { 0.25 } else { 1.0 };
            let score = *count as f32 * (0.25 + s) * useful * gray;
            (score, color)
        })
        .collect();
    if candidates.is_empty() {
        return None;
    }
    // 必须给得分相同的桶一个确定性次序：buckets 是每次新建的 HashMap，
    // values() 迭代顺序随随机种子变化。切页导致颜色缓存被淘汰后重算时，
    // 若只看得分，同分桶的先后会漂移、主色跳变，猜你想听大卡就会「闪一下」。
    // 以颜色本身作次级键，保证同一张图永远得到同一组主色。
    let color_key = |c: Color32| ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32;
    candidates.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| color_key(b.1).cmp(&color_key(a.1)))
    });

    // 选主色时优先拉开色相，避免三个桶其实是同一片颜色
    let mut picked: Vec<Color32> = vec![candidates[0].1];
    for (_, color) in candidates.iter().skip(1) {
        if picked.len() >= 3 {
            break;
        }
        let [h, _, _] = rgb_to_hsl(*color);
        let distinct = picked.iter().all(|existing| {
            let [eh, _, _] = rgb_to_hsl(*existing);
            let dh = (h - eh).abs();
            let dh = dh.min(1.0 - dh);
            dh > 0.06
        });
        let far_enough = picked
            .iter()
            .all(|existing| distance(*existing, *color) > 2200.0);
        if distinct || far_enough {
            picked.push(*color);
        }
    }
    while picked.len() < 3 {
        let base = picked[picked.len() % picked.len().max(1)];
        let [h, s, l] = rgb_to_hsl(base);
        picked.push(hsl_to_rgb(
            (h + 0.10 * picked.len() as f32) % 1.0,
            s,
            (l + 0.10).min(0.9),
        ));
    }

    // 四边缺失时用主色顶替，保证调用方永远拿到 4 个可用颜色
    let mut edges = [
        top.unwrap_or(picked[1]),
        right.unwrap_or(picked[2]),
        bottom.unwrap_or(picked[0]),
        left.unwrap_or(picked[1]),
    ];
    // 相邻两边过于接近时轻微偏移色相，让光晕能看出方向差异
    for index in 0..4 {
        let next = (index + 1) % 4;
        if distance(edges[index], edges[next]) < 900.0 {
            let [h, s, l] = rgb_to_hsl(edges[next]);
            edges[next] = hsl_to_rgb((h + 0.055) % 1.0, (s * 1.05).min(1.0), (l + 0.06).min(0.86));
        }
    }

    Some(DominantColors {
        colors: [picked[0], picked[1], picked[2]],
        edges,
    })
}

fn distance(a: Color32, b: Color32) -> f32 {
    let dr = a.r() as i32 - b.r() as i32;
    let dg = a.g() as i32 - b.g() as i32;
    let db = a.b() as i32 - b.b() as i32;
    (dr * dr + dg * dg + db * db) as f32
}

fn rgb_to_hsl(c: Color32) -> [f32; 3] {
    let r = c.r() as f32 / 255.0;
    let g = c.g() as f32 / 255.0;
    let b = c.b() as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < f32::EPSILON {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < f32::EPSILON {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    [h, s, l]
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color32 {
    if s <= f32::EPSILON {
        let v = (l.clamp(0.0, 1.0) * 255.0) as u8;
        return Color32::from_rgb(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f32| {
        let t = if t < 0.0 {
            t + 1.0
        } else if t > 1.0 {
            t - 1.0
        } else {
            t
        };
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v.clamp(0.0, 1.0) * 255.0) as u8
    };
    Color32::from_rgb(channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

/// 封面纹理缓存。key 为（曲目路径，尺寸档），value 为已上传的 GPU 纹理。
/// 同一首歌在列表里用 60 档、播放页用 640 档，各自只解码一次。
pub struct CoverCache {
    textures: HashMap<(PathBuf, u32), egui::TextureHandle>,
    /// 在线匹配候选图：没有本地文件，只在内存里按 URL key 缓存，不落盘。
    inline: HashMap<String, egui::TextureHandle>,
    colors: HashMap<PathBuf, DominantColors>,
    insertion_order: Vec<(PathBuf, u32)>,
}

impl Default for CoverCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CoverCache {
    pub fn new() -> Self {
        Self {
            textures: HashMap::new(),
            inline: HashMap::new(),
            colors: HashMap::new(),
            insertion_order: Vec::new(),
        }
    }

    /// 取得曲目封面纹理，按显示边长选尺寸档（60 / 240 / 640）。
    ///
    /// 优先读派生缓存里已落盘的同档图片；未命中则用传入的封面字节缩放后落盘，
    /// 下次启动（甚至同一进程换视图）都不必再从原始大图重复解码。
    pub fn get_or_load(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        bytes: Option<&[u8]>,
        max_side: f32,
    ) -> Option<egui::TextureHandle> {
        let tier = crate::cache::cover_tier_for(max_side);
        let key = (path.to_path_buf(), tier);
        if let Some(texture) = self.textures.get(&key) {
            return Some(texture.clone());
        }
        let tier_bytes = self.load_or_build_tier(path, bytes, tier)?;
        let texture = decode_texture(ctx, path, &tier_bytes)?;

        self.evict_if_needed();
        self.insertion_order.push(key.clone());
        self.textures.insert(key, texture.clone());
        Some(texture)
    }

    /// 在线匹配候选缩略图：按 URL key 做内存缓存，不写派生目录。
    pub fn get_or_load_inline(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        bytes: &[u8],
    ) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.inline.get(key) {
            return Some(texture.clone());
        }
        let texture = decode_texture(ctx, Path::new(key), bytes)?;
        self.inline.insert(key.to_string(), texture.clone());
        Some(texture)
    }

    /// 读 / 生成某档封面的磁盘字节。
    fn load_or_build_tier(&self, path: &Path, bytes: Option<&[u8]>, tier: u32) -> Option<Vec<u8>> {
        let root = crate::cache::root();
        let art_key = crate::artifacts::key(path);
        let tier_path = crate::cache::cover_tier_path(&root, tier, &art_key);
        if let Ok(bytes) = std::fs::read(&tier_path)
            && !bytes.is_empty()
        {
            return Some(bytes);
        }
        // 列表小档可以直接从已驻留的 640 字节缩放；没有源字节就放弃（画占位图）。
        let source = bytes?;
        let scaled = downscale_bytes(source.to_vec(), tier);
        if let Some(parent) = tier_path.parent()
            && std::fs::create_dir_all(parent).is_ok()
        {
            let _ = std::fs::write(&tier_path, &scaled);
        }
        Some(scaled)
    }

    /// 取得封面取色结果（供极光 / 光晕 / 猜你想听大卡渐变）。
    /// 三级命中：内存 → 落盘快照 → 从封面字节重算。
    /// 取色只依赖封面字节、结果恒定，落盘后切页 / 重启都直接读盘，
    /// 不再反复解码大图，也避免内存缓存被淘汰后主色跳变导致大卡闪一下。
    pub fn colors_for(&mut self, path: &Path, bytes: Option<&[u8]>) -> Option<DominantColors> {
        if let Some(colors) = self.colors.get(path) {
            return Some(*colors);
        }
        // 落盘快照：已登记曲目进新布局 artwork/<曲目>/colors.json，未登记回退历史路径。
        let snapshot_path = crate::cache_store::colors_path_for(path);
        if let Some(snapshot) = crate::cache::read_snapshot::<CoverColorSnapshot>(&snapshot_path) {
            let colors = snapshot.into_colors();
            self.colors.insert(path.to_path_buf(), colors);
            return Some(colors);
        }
        // 快照缺失（首次 / 换封面）才从字节重算，并立即落盘。
        let colors = dominant_colors(bytes?)?;
        crate::cache::write_snapshot(&snapshot_path, &CoverColorSnapshot::from(colors));
        self.colors.insert(path.to_path_buf(), colors);
        Some(colors)
    }

    /// 换封面后清掉旧缓存（含所有尺寸档），下一帧会重新解码。
    pub fn invalidate(&mut self, path: &Path) {
        self.textures.retain(|(p, _), _| p != path);
        self.inline.clear();
        self.colors.remove(path);
        self.insertion_order.retain(|(p, _)| p != path);
        // 同步删除派生缓存里已落盘的三档 + 取色快照，避免旧图 / 旧色被重新读回。
        let root = crate::cache::root();
        let art_key = crate::artifacts::key(path);
        for tier in crate::cache::COVER_TIERS {
            let _ = std::fs::remove_file(crate::cache::cover_tier_path(&root, tier, &art_key));
        }
        let _ = std::fs::remove_file(crate::cache_store::colors_path_for(path));
    }

    fn evict_if_needed(&mut self) {
        for oldest in eviction_plan(self.textures.len(), &self.insertion_order) {
            self.textures.remove(&oldest);
            // 取色缓存必须与纹理同步淘汰，否则它无上限增长，抵消纹理缓存的收益。
            self.colors.remove(&oldest.0);
            self.insertion_order.retain(|key| key != &oldest);
        }
    }
}

/// 加载自定义背景图（UI-124）：从磁盘读取并解码为纹理，供应用背景平铺显示。
/// 与封面解码共用同一套缩放与显存约束；失败时返回 None，由调用方退回默认背景。
pub fn load_background(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let bytes = load_bytes(path)?;
    decode_texture(ctx, path, &bytes)
}

fn decode_texture(ctx: &egui::Context, path: &Path, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let mut image = match image::load_from_memory(bytes) {
        Ok(image) => image,
        Err(reason) => {
            tracing::warn!(path = %path.display(), error = %reason, "封面解码失败");
            return None;
        }
    };
    // 历史曲库里可能还有旧的大图字节；上传 GPU 前再缩一次，
    // 保证纹理显存与显示尺寸匹配，而不是按原图分辨率占用。
    if image.width() > TEXTURE_MAX || image.height() > TEXTURE_MAX {
        image = image.thumbnail(TEXTURE_MAX, TEXTURE_MAX);
    }
    let rgba = image.to_rgba8();
    let resolution = [rgba.width() as usize, rgba.height() as usize];
    let color =
        egui::ColorImage::from_rgba_unmultiplied(resolution, rgba.as_flat_samples().as_slice());
    Some(ctx.load_texture(
        path.to_string_lossy().into_owned(),
        color,
        egui::TextureOptions::LINEAR,
    ))
}

/// 纯函数：给定当前缓存数量与插入顺序，返回应淘汰的 key 列表。
/// 当数量达到上限时，淘汰最早的项，为新项腾出位置。
fn eviction_plan(current_len: usize, order: &[(PathBuf, u32)]) -> Vec<(PathBuf, u32)> {
    let mut to_evict = Vec::new();
    let mut count = current_len;
    let mut index = 0;
    while count >= MAX_CACHED && index < order.len() {
        to_evict.push(order[index].clone());
        count -= 1;
        index += 1;
    }
    to_evict
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_plan_removes_oldest_when_full() {
        let order: Vec<(PathBuf, u32)> = (0..MAX_CACHED)
            .map(|i| (PathBuf::from(format!("t{i}")), 240))
            .collect();
        let plan = eviction_plan(MAX_CACHED, &order);
        assert_eq!(plan, vec![(PathBuf::from("t0"), 240)]);
    }

    #[test]
    fn eviction_plan_noop_below_limit() {
        let order: Vec<(PathBuf, u32)> = (0..3)
            .map(|i| (PathBuf::from(format!("t{i}")), 60))
            .collect();
        assert!(eviction_plan(3, &order).is_empty());
    }

    #[test]
    fn eviction_plan_keeps_cache_bounded() {
        let order: Vec<(PathBuf, u32)> = (0..MAX_CACHED + 5)
            .map(|i| (PathBuf::from(format!("t{i}")), 640))
            .collect();
        let plan = eviction_plan(MAX_CACHED, &order);
        assert_eq!(plan.len(), 1, "达到上限时只淘汰一项，腾出一个位置");
    }

    #[test]
    fn hsl_round_trip_keeps_color_close() {
        for color in [
            Color32::from_rgb(200, 40, 60),
            Color32::from_rgb(30, 120, 220),
            Color32::from_rgb(240, 240, 240),
        ] {
            let [h, s, l] = rgb_to_hsl(color);
            let back = hsl_to_rgb(h, s, l);
            assert!((back.r() as i16 - color.r() as i16).abs() <= 2);
            assert!((back.g() as i16 - color.g() as i16).abs() <= 2);
            assert!((back.b() as i16 - color.b() as i16).abs() <= 2);
        }
    }

    fn png_with<F: FnMut(u32, u32) -> [u8; 4]>(w: u32, h: u32, mut f: F) -> Vec<u8> {
        let mut img = image::RgbaImage::new(w, h);
        for (x, y, pixel) in img.enumerate_pixels_mut() {
            *pixel = image::Rgba(f(x, y));
        }
        let mut buffer = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut buffer, image::ImageFormat::Png)
            .unwrap();
        buffer.into_inner()
    }

    #[test]
    fn dominant_colors_from_flat_image() {
        let bytes = png_with(64, 64, |_, _| [180, 60, 90, 255]);
        let colors = dominant_colors(&bytes).expect("应能提取主色");
        assert!(colors.colors[0].r() > 120, "红色分量应保留");
        assert!(colors.colors[0].g() < 120, "绿蓝分量应偏低");
    }

    #[test]
    fn dominant_colors_is_deterministic_across_calls() {
        // 多块等面积、得分相同的色块：若同分桶的先后依赖 HashMap 随机迭代序，
        // 主色会在重算时跳变，猜你想听大卡切页返回就会闪一下。
        let bytes = png_with(60, 60, |x, y| match (x / 20, y / 20) {
            (0, _) => [220, 40, 40, 255],
            (1, _) => [40, 220, 40, 255],
            _ => [40, 40, 220, 255],
        });
        let first = dominant_colors(&bytes).expect("应能提取主色");
        for _ in 0..32 {
            let again = dominant_colors(&bytes).expect("应能提取主色");
            assert_eq!(first, again, "同一张图反复取色必须稳定，否则切页会闪色");
        }
    }

    #[test]
    fn cover_color_snapshot_roundtrip() {
        // 落盘快照往返必须无损，否则读盘后的大卡渐变会和首次取色不一致。
        let bytes = png_with(64, 64, |x, y| match (x / 16, y / 16) {
            (0, _) => [210, 50, 60, 255],
            (1, _) => [50, 190, 70, 255],
            (2, _) => [60, 70, 210, 255],
            _ => [200, 190, 50, 255],
        });
        let original = dominant_colors(&bytes).expect("应能提取主色");
        let snapshot = CoverColorSnapshot::from(original);
        let json = serde_json::to_string(&snapshot).expect("快照应能序列化");
        let decoded: CoverColorSnapshot = serde_json::from_str(&json).expect("快照应能反序列化");
        assert_eq!(original, decoded.into_colors(), "落盘往返取色必须无损");
    }

    #[test]
    fn edge_colors_follow_each_side() {
        // 上蓝、下橙、左绿、右紫的测试图，四边取色应该分别落到对应色系
        let bytes = png_with(48, 48, |x, y| {
            let (cx, cy) = (x as i32 - 24, y as i32 - 24);
            if cy.abs() > cx.abs() {
                if cy < 0 {
                    [30, 90, 220, 255]
                } else {
                    [235, 140, 40, 255]
                }
            } else if cx < 0 {
                [40, 180, 90, 255]
            } else {
                [150, 70, 210, 255]
            }
        });
        let colors = dominant_colors(&bytes).expect("应能提取四边色");
        let [top, right, bottom, left] = colors.edges;
        assert!(top.b() > top.r(), "上边应是蓝色系：{top:?}");
        assert!(bottom.r() > bottom.b(), "下边应是暖色系：{bottom:?}");
        assert!(left.g() > left.r(), "左边应是绿色系：{left:?}");
        assert!(right.b() > right.g(), "右边应是紫色系：{right:?}");
    }

    #[test]
    fn theme_variant_stays_in_usable_range() {
        let bytes = png_with(40, 40, |_, _| [10, 12, 14, 255]);
        let colors = dominant_colors(&bytes).expect("深色封面也要能取色");
        let dark = colors.for_theme(true);
        let light = colors.for_theme(false);
        for color in dark.glow.iter().chain(light.glow.iter()) {
            let [_, _, l] = rgb_to_hsl(*color);
            assert!((0.2..=0.75).contains(&l), "亮度应落在可用区间：{color:?}");
        }
    }

    #[test]
    fn dominant_colors_rejects_garbage() {
        assert!(dominant_colors(b"not an image").is_none());
    }

    #[test]
    fn downscale_shrinks_large_cover_and_keeps_small_one() {
        let big = png_with(1600, 1600, |_, _| [180, 60, 90, 255]);
        let small = downscale_bytes(big.clone(), 640);
        assert!(small.len() < big.len(), "大图应被缩小重新编码");
        let image = image::load_from_memory(&small).unwrap();
        assert!(image.width() <= 640 && image.height() <= 640);

        // 已是小图时原样返回，避免无谓重编码。
        let tiny = png_with(200, 200, |_, _| [40, 90, 180, 255]);
        let same = downscale_bytes(tiny.clone(), 640);
        assert_eq!(same, tiny, "小图应原样返回");
    }
}
