//! 框选判定（UI-123）：矩形选区覆盖哪些行，纯几何计算，可单测。
//! 只处理「行区间」这一维：给定每行在容器中的纵向范围与选区矩形，
//! 返回被选中的行序号。列表行等高，因此用起止 Y 计算即可。

/// 判断一行（纵向 `[top, bottom)`）是否与选区 `[sel_top, sel_bottom)` 相交。
#[allow(dead_code)] // 公共几何工具，selected_rows 的区间算法已覆盖其用途
pub fn row_intersects(top: f32, bottom: f32, sel_top: f32, sel_bottom: f32) -> bool {
    let (a, b) = if sel_top <= sel_bottom {
        (sel_top, sel_bottom)
    } else {
        (sel_bottom, sel_top)
    };
    top < b && bottom > a
}

/// 行高固定时，返回选区覆盖的 `[start, end)` 行序号区间（左闭右开）。
/// `first_top` 是第 0 行的顶部 Y，`row_h` 是行高，所有序号相对容器起点。
pub fn selected_rows(first_top: f32, row_h: f32, sel_top: f32, sel_bottom: f32) -> Vec<usize> {
    if row_h <= 0.0 {
        return Vec::new();
    }
    let (a, b) = if sel_top <= sel_bottom {
        (sel_top, sel_bottom)
    } else {
        (sel_bottom, sel_top)
    };
    let start = ((a - first_top) / row_h).floor() as isize;
    let end = ((b - first_top) / row_h).ceil() as isize;
    if start < 0 && end < 0 {
        return Vec::new();
    }
    let start = start.max(0) as usize;
    let end = end.max(0) as usize;
    (start..end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_intersects_handles_reversed_selection() {
        assert!(row_intersects(40.0, 80.0, 50.0, 30.0));
        assert!(!row_intersects(40.0, 80.0, 20.0, 39.0));
        assert!(!row_intersects(40.0, 80.0, 80.0, 100.0));
    }

    #[test]
    fn selected_rows_covers_expected_range() {
        // 行高 20，选区 [45, 86] → 第 2、3、4 行（40-60 / 60-80 / 80-100）
        assert_eq!(selected_rows(0.0, 20.0, 45.0, 86.0), vec![2, 3, 4]);
        // 反向拖拽同样结果
        assert_eq!(selected_rows(0.0, 20.0, 86.0, 45.0), vec![2, 3, 4]);
        // 选区在首行之前
        assert!(selected_rows(0.0, 20.0, -50.0, -10.0).is_empty());
    }
}
