//! 列表加载与分页（UI-116）。
//!
//! 两种全局模式：无限滚动（虚拟行，维持现有体验）与分页（每页固定条数）。
//! 页大小既能由用户固定，也能按窗口可用高度在 20~30 之间自适应，
//! 保证一屏既能看到足够内容，又不会因为单页过大拖慢绘制。
//! 纯计算，不依赖 UI / IO，可独立单测。

/// 每页最小条数
pub const PAGE_MIN: usize = 20;
/// 每页最大条数
pub const PAGE_MAX: usize = 30;

/// 列表加载模式
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMode {
    /// 无限滚动：虚拟行渲染全部可见曲目
    Infinite,
    /// 分页：一次只渲染一页
    Paged,
}

impl ListMode {
    pub fn parse(value: &str) -> Self {
        if value == "paged" {
            Self::Paged
        } else {
            Self::Infinite
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Infinite => "infinite",
            Self::Paged => "paged",
        }
    }

    /// 由分段控件下标（0 / 1）构造，越界回落到无限滚动。
    pub fn from_index(index: usize) -> Self {
        if index == 1 {
            Self::Paged
        } else {
            Self::Infinite
        }
    }
}

/// 按窗口可用高度计算页大小，钳制到 20~30。
/// `configured >= PAGE_MIN` 时视为用户固定值（仍钳制上限）；否则按高度自适应。
pub fn page_size_for_height(available_height: f32, row_height: f32, configured: usize) -> usize {
    if configured >= PAGE_MIN {
        return configured.clamp(PAGE_MIN, PAGE_MAX);
    }
    if !available_height.is_finite() || available_height <= 0.0 || row_height <= 0.0 {
        return PAGE_MIN;
    }
    let fit = (available_height / row_height).floor() as usize;
    fit.clamp(PAGE_MIN, PAGE_MAX)
}

/// 一页的渲染窗口。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageView {
    /// 起始行（含）
    pub start: usize,
    /// 结束行（不含）
    pub end: usize,
    /// 规范化后的当前页（从 0 起）
    pub page: usize,
    /// 总页数（空列表也至少为 1，便于显示「第 1/1 页」）
    pub pages: usize,
}

/// 计算当前页切片。页码越界时钳制到末页；空列表返回 0..0 / 第 1 页。
pub fn page_view(total: usize, page_size: usize, page: usize) -> PageView {
    let size = page_size.clamp(PAGE_MIN, PAGE_MAX);
    let pages = if total == 0 { 1 } else { total.div_ceil(size) };
    let page = page.min(pages.saturating_sub(1));
    let start = page * size;
    let end = (start + size).min(total);
    PageView {
        start,
        end,
        page,
        pages,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_mode_round_trip() {
        assert_eq!(ListMode::parse("paged"), ListMode::Paged);
        assert_eq!(ListMode::parse("infinite"), ListMode::Infinite);
        assert_eq!(ListMode::parse("garbage"), ListMode::Infinite);
        assert_eq!(ListMode::Paged.key(), "paged");
        assert_eq!(ListMode::Infinite.key(), "infinite");
        assert_eq!(ListMode::from_index(1), ListMode::Paged);
        assert_eq!(ListMode::from_index(0), ListMode::Infinite);
        assert_eq!(ListMode::from_index(9), ListMode::Infinite);
    }

    #[test]
    fn page_size_adapts_to_window_and_clamps() {
        // 一屏放得下 40 行 → 钳制到上限 30
        assert_eq!(page_size_for_height(40.0 * 54.0, 54.0, 0), PAGE_MAX);
        // 一屏只能放 8 行 → 抬到下限 20，保证不会一页只有几首
        assert_eq!(page_size_for_height(8.0 * 54.0, 54.0, 0), PAGE_MIN);
        // 一屏 25 行 → 落在自适应区间
        assert_eq!(page_size_for_height(25.0 * 54.0, 54.0, 0), 25);
        // 用户固定值优先，但仍钳制
        assert_eq!(page_size_for_height(1000.0, 54.0, 26), 26);
        assert_eq!(page_size_for_height(1000.0, 54.0, 99), PAGE_MAX);
        // 非法高度回落到下限
        assert_eq!(page_size_for_height(0.0, 54.0, 0), PAGE_MIN);
        assert_eq!(page_size_for_height(f32::NAN, 54.0, 0), PAGE_MIN);
    }

    #[test]
    fn page_view_slices_and_clamps() {
        let v = page_view(95, 20, 0);
        assert_eq!(
            v,
            PageView {
                start: 0,
                end: 20,
                page: 0,
                pages: 5
            }
        );
        let v = page_view(95, 20, 4);
        assert_eq!(
            v,
            PageView {
                start: 80,
                end: 95,
                page: 4,
                pages: 5
            }
        );
        // 越界页码钳制到末页
        let v = page_view(95, 20, 99);
        assert_eq!(v.page, 4);
        assert_eq!(v.start, 80);
        // 空列表
        let v = page_view(0, 20, 0);
        assert_eq!(
            v,
            PageView {
                start: 0,
                end: 0,
                page: 0,
                pages: 1
            }
        );
    }
}
