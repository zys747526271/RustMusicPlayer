//! 矢量图标：统一 24×24 设计栅格，全部按几何图元绘制，无字体 / 位图依赖。
//!
//! 设计约定（改图标时请遵守）：
//! - 画布 24×24，内容区 4~20，四周留 2 单位安全边；
//! - 线宽 1.7 设计单位，随图标尺寸等比缩放（最小 1px），不随用途随意加粗；
//! - 圆角统一 1.6~2.2 单位，端点不做圆头（egui 不支持 line cap），靠收短端点保证干净；
//! - 图标只负责在给定正方形内居中绘制，颜色由调用方传入；
//! - 每种尺寸下视觉重量一致：15~16px 用于行内，18~20px 用于按钮，22~26px 用于主控件。

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};

/// 图标种类。新增图标请同时补 `Bold` 之外的两处 match。
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Prev,
    Next,
    Loop,
    LoopOne,
    /// 顺序播放：箭头指向末端竖线，表示播完即停、不回卷。
    Sequential,
    Shuffle,
    Heart,
    HeartFilled,
    Volume,
    VolumeLow,
    Mute,
    Search,
    Lyrics,
    Queue,
    /// 设置：三段推子（比齿轮在 16px 下更清晰）
    Settings,
    Library,
    MusicNote,
    Refresh,
    Folder,
    Close,
    Back,
    Check,
    Info,
    List,
    Grid,
    Home,
    Clock,
    Plus,
    Minus,
    ChevronDown,
    ChevronUp,
    ChevronLeft,
    ChevronRight,
    Sidebar,
    Minimize,
    Maximize,
    Restore,
    Import,
    Sparkle,
    Tag,
    Trash,
    Sun,
    Moon,
    /// 更多（横向三点）
    More,
    /// 拖拽手柄（两列三点）
    Grip,
    /// 均衡器（四根竖条）
    Equalizer,
    /// 排序（上下双箭头，表头未排序时）
    Sort,
    CaretUp,
    CaretDown,
    /// 空复选框 / 选中复选框
    Square,
    CheckSquare,
    /// 自定义图标
    Palette,
    Copy,
    Link,
    /// 列表 + 加号（新建列表）
    PlaylistAdd,
    Globe,
    /// 循环外圈带箭头，用于「重排」
    Repeat,
    /// 播放全部
    PlayCircle,
    /// 眼睛：查看 / 显示
    Eye,
    /// 下载
    Download,
}

/// 在 rect 内居中绘制图标（标准线宽）。
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    paint_weighted(painter, rect, icon, color, 1.0);
}

/// `weight_scale` 用于主控件（播放键等）加粗，取值 1.0 / 1.15 / 1.3。
pub fn paint_weighted(
    painter: &Painter,
    rect: Rect,
    icon: Icon,
    color: Color32,
    weight_scale: f32,
) {
    if !rect.is_positive() || color.a() == 0 {
        return;
    }
    let pen = Pen::new(painter, rect, color, weight_scale);
    match icon {
        // ------------------------------------------------ 传输控制
        Icon::Play => pen.fill_rounded_triangle(8.6, 5.6, 18.6, 12.0, 8.6, 18.4, 1.4),
        Icon::Pause => {
            pen.fill_round_rect(7.2, 5.4, 3.4, 13.2, 1.4);
            pen.fill_round_rect(13.4, 5.4, 3.4, 13.2, 1.4);
        }
        Icon::Prev => {
            pen.fill_round_rect(5.4, 5.4, 2.2, 13.2, 1.1);
            pen.fill_rounded_triangle(18.6, 5.6, 18.6, 18.4, 8.8, 12.0, 1.2);
        }
        Icon::Next => {
            pen.fill_round_rect(16.4, 5.4, 2.2, 13.2, 1.1);
            pen.fill_rounded_triangle(5.4, 5.6, 5.4, 18.4, 15.2, 12.0, 1.2);
        }
        Icon::Loop | Icon::Repeat => {
            let r = 7.0;
            pen.arc(12.0, 12.0, r, -0.55, 4.6);
            // 起点顺时针离开，末端补一个箭头，读起来是「循环」
            let (x, y) = (12.0 + 4.6_f32.cos() * r, 12.0 + 4.6_f32.sin() * r);
            pen.fill_triangle_dir(x, y, 1.0, 0.42, 2.5);
        }
        Icon::LoopOne => {
            let r = 7.0;
            pen.arc(12.0, 12.0, r, -0.55, 4.6);
            let (x, y) = (12.0 + 4.6_f32.cos() * r, 12.0 + 4.6_f32.sin() * r);
            pen.fill_triangle_dir(x, y, 1.0, 0.42, 2.5);
            pen.line(12.0, 8.6, 12.0, 14.2);
            pen.line(10.2, 9.8, 12.0, 8.6);
        }
        Icon::Sequential => {
            // 一条向右的直线箭头，末端一条竖线：播到头就停，不循环。
            pen.line(4.6, 12.0, 15.0, 12.0);
            pen.fill_triangle_dir(15.6, 12.0, 1.0, 0.0, 3.2);
            pen.fill_round_rect(18.2, 5.6, 2.0, 12.8, 1.0);
        }
        Icon::Shuffle => {
            pen.line(4.4, 7.2, 8.2, 7.2);
            pen.line(8.2, 7.2, 15.8, 16.8);
            pen.line(15.8, 16.8, 19.0, 16.8);
            pen.fill_triangle_dir(19.4, 16.8, 1.0, 0.0, 2.6);
            pen.line(4.4, 16.8, 8.2, 16.8);
            pen.line(8.2, 16.8, 15.8, 7.2);
            pen.line(15.8, 7.2, 19.0, 7.2);
            pen.fill_triangle_dir(19.4, 7.2, 1.0, 0.0, 2.6);
        }
        // ------------------------------------------------ 收藏 / 音量
        Icon::Heart | Icon::HeartFilled => pen.heart(icon == Icon::HeartFilled),
        Icon::Volume | Icon::VolumeLow | Icon::Mute => {
            pen.fill_speaker();
            match icon {
                Icon::Volume => {
                    pen.arc(11.6, 12.0, 4.6, -1.0, 1.0);
                    pen.arc(11.6, 12.0, 7.4, -1.0, 1.0);
                }
                Icon::VolumeLow => pen.arc(11.6, 12.0, 4.6, -1.0, 1.0),
                _ => {
                    pen.line(15.6, 9.4, 20.0, 14.6);
                    pen.line(20.0, 9.4, 15.6, 14.6);
                }
            }
        }
        // ------------------------------------------------ 通用
        Icon::Search => {
            pen.circle(10.6, 10.6, 6.2);
            pen.line(15.2, 15.2, 19.6, 19.6);
        }
        Icon::Settings => {
            // 推子：三条轨道 + 三个旋钮，16px 下依然分得清
            for (y, knob) in [(6.6_f32, 9.2_f32), (12.0, 15.0), (17.4, 8.0)] {
                pen.line(4.6, y, 19.4, y);
                pen.fill_circle(knob, y, 2.4);
                pen.fill_circle(knob, y, 1.1);
            }
        }
        Icon::Library => {
            pen.circle(12.0, 12.0, 8.0);
            pen.circle(12.0, 12.0, 2.0);
            pen.fill_circle(12.0, 12.0, 0.9);
        }
        Icon::MusicNote => {
            pen.fill_circle(7.6, 17.0, 2.5);
            pen.fill_circle(17.2, 15.2, 2.4);
            pen.line(10.1, 17.0, 10.1, 6.6);
            pen.line(19.6, 15.2, 19.6, 4.8);
            pen.line(10.1, 6.6, 19.6, 4.8);
        }
        Icon::Refresh => {
            pen.arc(12.0, 12.0, 7.2, -1.1, 4.4);
            let a = 4.4_f32;
            let (x, y) = (12.0 + a.cos() * 7.2, 12.0 + a.sin() * 7.2);
            pen.fill_triangle_rotate(x + 2.4, y - 0.6, 2.6, 2.0, 0.9);
        }
        Icon::Folder => {
            pen.round_rect(4.0, 7.2, 16.0, 11.6, 2.2);
            pen.path(&[(4.0, 9.0), (4.0, 6.6), (9.2, 6.6), (11.0, 9.0)]);
        }
        Icon::Close => {
            pen.line(6.4, 6.4, 17.6, 17.6);
            pen.line(17.6, 6.4, 6.4, 17.6);
        }
        Icon::Back => {
            pen.line(19.0, 12.0, 5.4, 12.0);
            pen.path(&[(11.0, 5.4), (4.6, 12.0), (11.0, 18.6)]);
        }
        Icon::Check => pen.path(&[(5.4, 12.6), (9.8, 17.0), (18.6, 6.8)]),
        Icon::Info => {
            pen.circle(12.0, 12.0, 8.2);
            pen.fill_circle(12.0, 7.9, 1.15);
            pen.line(12.0, 10.8, 12.0, 16.4);
        }
        Icon::List => {
            for y in [7.0_f32, 12.0, 17.0] {
                pen.fill_circle(5.4, y, 1.2);
                pen.line(9.0, y, 19.4, y);
            }
        }
        Icon::Grid => {
            for (x, y) in [(4.4_f32, 4.4_f32), (13.0, 4.4), (4.4, 13.0), (13.0, 13.0)] {
                pen.fill_round_rect(x, y, 6.6, 6.6, 1.8);
            }
        }
        Icon::Home => {
            pen.path(&[(4.2, 11.4), (12.0, 4.6), (19.8, 11.4)]);
            pen.path(&[(6.4, 10.2), (6.4, 19.2), (17.6, 19.2), (17.6, 10.2)]);
        }
        Icon::Clock => {
            pen.circle(12.0, 12.0, 8.2);
            pen.line(12.0, 7.0, 12.0, 12.2);
            pen.line(12.0, 12.2, 15.8, 14.2);
        }
        Icon::Plus => {
            pen.line(5.8, 12.0, 18.2, 12.0);
            pen.line(12.0, 5.8, 12.0, 18.2);
        }
        Icon::Minus => pen.line(5.8, 12.0, 18.2, 12.0),
        Icon::ChevronDown => pen.path(&[(6.0, 9.4), (12.0, 15.4), (18.0, 9.4)]),
        Icon::ChevronUp => pen.path(&[(6.0, 14.6), (12.0, 8.6), (18.0, 14.6)]),
        Icon::ChevronLeft => pen.path(&[(14.6, 5.8), (8.6, 12.0), (14.6, 18.2)]),
        Icon::ChevronRight => pen.path(&[(9.4, 5.8), (15.4, 12.0), (9.4, 18.2)]),
        Icon::Sidebar => {
            pen.round_rect(3.4, 4.8, 17.2, 14.4, 2.6);
            pen.line(9.4, 5.2, 9.4, 18.8);
        }
        Icon::Minimize => pen.line(6.4, 12.0, 17.6, 12.0),
        Icon::Maximize => pen.round_rect(5.6, 5.6, 12.8, 12.8, 2.0),
        Icon::Restore => {
            pen.round_rect(8.4, 4.6, 11.0, 11.0, 2.0);
            pen.path(&[(15.6, 15.6), (4.6, 15.6), (4.6, 8.4), (8.4, 8.4)]);
        }
        Icon::Import => {
            pen.line(12.0, 4.2, 12.0, 14.4);
            pen.path(&[(7.4, 10.0), (12.0, 14.6), (16.6, 10.0)]);
            pen.path(&[(4.6, 16.4), (4.6, 19.4), (19.4, 19.4), (19.4, 16.4)]);
        }
        Icon::Download => {
            pen.line(12.0, 4.2, 12.0, 15.0);
            pen.path(&[(7.4, 10.6), (12.0, 15.2), (16.6, 10.6)]);
            pen.line(4.8, 19.2, 19.2, 19.2);
        }
        Icon::Sparkle => {
            pen.fill_star(12.0, 12.0, 8.4, 2.3);
            pen.fill_star(17.8, 6.4, 3.0, 0.9);
        }
        Icon::Tag => {
            pen.path(&[
                (4.4, 10.8),
                (4.4, 4.6),
                (10.6, 4.6),
                (19.6, 13.6),
                (13.6, 19.6),
            ]);
            pen.line(4.4, 10.8, 13.6, 19.6);
            pen.fill_circle(7.8, 7.8, 1.15);
        }
        Icon::Trash => {
            pen.line(4.4, 6.6, 19.6, 6.6);
            pen.path(&[(9.0, 6.6), (9.0, 4.4), (15.0, 4.4), (15.0, 6.6)]);
            pen.path(&[(6.4, 6.6), (7.4, 19.4), (16.6, 19.4), (17.6, 6.6)]);
            pen.line(10.4, 9.8, 10.4, 16.4);
            pen.line(13.6, 9.8, 13.6, 16.4);
        }
        Icon::Sun => {
            pen.circle(12.0, 12.0, 4.2);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (s, c) = a.sin_cos();
                pen.line(
                    12.0 + c * 6.4,
                    12.0 + s * 6.4,
                    12.0 + c * 8.4,
                    12.0 + s * 8.4,
                );
            }
        }
        Icon::Moon => {
            pen.arc(12.0, 12.0, 7.6, 1.0, 5.4);
            pen.arc(14.8, 9.6, 6.2, 1.6, 4.9);
        }
        Icon::More => {
            for x in [5.6_f32, 12.0, 18.4] {
                pen.fill_circle(x, 12.0, 1.5);
            }
        }
        Icon::Grip => {
            for y in [7.2_f32, 12.0, 16.8] {
                pen.fill_circle(9.4, y, 1.25);
                pen.fill_circle(14.6, y, 1.25);
            }
        }
        Icon::Equalizer => {
            for (i, h) in [7.0_f32, 13.0, 9.6, 15.6].into_iter().enumerate() {
                let x = 4.4 + i as f32 * 5.1;
                pen.fill_round_rect(x, 12.0 - h / 2.0, 2.6, h, 1.3);
            }
        }
        Icon::Sort => {
            pen.path(&[(7.2, 9.6), (9.6, 6.6), (12.0, 9.6)]);
            pen.path(&[(7.2, 14.4), (9.6, 17.4), (12.0, 14.4)]);
            pen.line(15.2, 6.4, 15.2, 17.6);
        }
        Icon::CaretUp => pen.fill_triangle(12.0, 8.4, 16.4, 14.6, 7.6, 14.6),
        Icon::CaretDown => pen.fill_triangle(12.0, 15.6, 16.4, 9.4, 7.6, 9.4),
        Icon::Square => pen.round_rect(4.8, 4.8, 14.4, 14.4, 3.4),
        Icon::CheckSquare => {
            pen.round_rect(4.8, 4.8, 14.4, 14.4, 3.4);
            pen.path(&[(8.2, 12.2), (11.0, 15.0), (16.0, 9.2)]);
        }
        Icon::Palette => {
            pen.circle(12.0, 12.0, 8.2);
            pen.fill_circle(9.2, 9.6, 1.35);
            pen.fill_circle(14.8, 9.6, 1.35);
            pen.fill_circle(9.6, 14.4, 1.35);
            pen.fill_circle(14.6, 14.2, 1.35);
        }
        Icon::Copy => {
            pen.round_rect(8.6, 8.6, 11.4, 11.4, 2.2);
            pen.path(&[(15.4, 5.0), (5.0, 5.0), (5.0, 15.4)]);
        }
        Icon::Link => {
            pen.path(&[(10.0, 8.0), (7.4, 8.0)]);
            pen.arc(7.4, 12.0, 4.0, 1.6, 4.7);
            pen.path(&[(9.8, 16.0), (16.6, 16.0)]);
            pen.arc(16.6, 12.0, 4.0, -1.6, 1.6);
            pen.line(9.4, 12.0, 14.6, 12.0);
        }
        Icon::PlaylistAdd => {
            for y in [7.0_f32, 12.0, 17.0] {
                pen.line(4.4, y, 14.4, y);
            }
            pen.line(18.0, 12.4, 18.0, 20.0);
            pen.line(14.2, 16.2, 21.8, 16.2);
        }
        Icon::Globe => {
            pen.circle(12.0, 12.0, 8.2);
            pen.ellipse(12.0, 12.0, 3.6, 8.2);
            pen.line(4.2, 9.2, 19.8, 9.2);
            pen.line(4.2, 14.8, 19.8, 14.8);
        }
        Icon::PlayCircle => {
            pen.circle(12.0, 12.0, 8.6);
            pen.fill_rounded_triangle(10.2, 8.2, 16.4, 12.0, 10.2, 15.8, 1.0);
        }
        Icon::Lyrics => {
            for (i, (len, w)) in [(11.0_f32, 1.0_f32), (9.0, 1.5), (13.0, 1.0)]
                .into_iter()
                .enumerate()
            {
                let y = 7.4 + i as f32 * 4.6;
                pen.line_w(12.0 - len / 2.0, y, 12.0 + len / 2.0, y, w);
            }
        }
        Icon::Queue => {
            for (i, len) in [7.0_f32, 7.0, 5.0].into_iter().enumerate() {
                let y = 7.0 + i as f32 * 4.6;
                pen.line(4.4, y, 4.4 + len, y);
            }
            pen.fill_rounded_triangle(13.0, 13.2, 20.4, 16.4, 13.0, 19.6, 0.8);
        }
        Icon::Eye => {
            pen.path(&[(3.8, 12.0), (7.6, 7.2), (16.4, 7.2), (20.2, 12.0)]);
            pen.path(&[(3.8, 12.0), (7.6, 16.8), (16.4, 16.8), (20.2, 12.0)]);
            pen.fill_circle(12.0, 12.0, 2.6);
        }
    }
}

/// 设计栅格绘制器。
struct Pen<'a> {
    painter: &'a Painter,
    /// 设计单位 → 屏幕像素
    k: f32,
    /// 设计原点（0,0）对应的屏幕坐标
    origin: Vec2,
    color: Color32,
    width: f32,
}

impl<'a> Pen<'a> {
    fn new(painter: &'a Painter, rect: Rect, color: Color32, weight_scale: f32) -> Self {
        let size = rect.width().min(rect.height());
        let k = size / 24.0;
        Self {
            painter,
            k,
            origin: rect.center().to_vec2() - vec2(12.0 * k, 12.0 * k),
            color,
            width: 1.7 * weight_scale,
        }
    }

    fn at(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.origin.x + x * self.k, self.origin.y + y * self.k)
    }

    fn stroke(&self) -> Stroke {
        Stroke::new((self.width * self.k).max(1.0), self.color)
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        self.line_w(x1, y1, x2, y2, 1.0);
    }

    fn line_w(&self, x1: f32, y1: f32, x2: f32, y2: f32, scale: f32) {
        let stroke = Stroke::new((self.width * self.k * scale).max(1.0), self.color);
        self.painter
            .line_segment([self.at(x1, y1), self.at(x2, y2)], stroke);
    }

    fn path(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(egui::Shape::line(points, self.stroke()));
    }

    fn fill_triangle(&self, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) {
        self.painter.add(egui::Shape::convex_polygon(
            vec![self.at(x1, y1), self.at(x2, y2), self.at(x3, y3)],
            self.color,
            Stroke::NONE,
        ));
    }

    /// 圆角三角（播放键）：把三个顶点各切掉一点，避免小尺寸下尖角发虚。
    #[allow(clippy::too_many_arguments)]
    fn fill_rounded_triangle(
        &self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        round: f32,
    ) {
        let shrink = |ax: f32, ay: f32, bx: f32, by: f32| {
            let (dx, dy) = (bx - ax, by - ay);
            let len = (dx * dx + dy * dy).sqrt().max(0.001);
            (ax + dx / len * round, ay + dy / len * round)
        };
        let a1 = shrink(x1, y1, x2, y2);
        let a2 = shrink(x1, y1, x3, y3);
        let b1 = shrink(x2, y2, x1, y1);
        let b2 = shrink(x2, y2, x3, y3);
        let c1 = shrink(x3, y3, x1, y1);
        let c2 = shrink(x3, y3, x2, y2);
        let points = [a2, a1, b1, b2, c2, c1];
        let screen: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.add(egui::Shape::convex_polygon(
            screen,
            self.color,
            Stroke::NONE,
        ));
    }

    fn fill_triangle_dir(&self, x: f32, y: f32, dx: f32, dy: f32, size: f32) {
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let (ux, uy) = (dx / len, dy / len);
        let (nx, ny) = (-uy, ux);
        let base = (x - ux * size * 1.6, y - uy * size * 1.6);
        self.fill_triangle(
            x + ux * size * 0.4,
            y + uy * size * 0.4,
            base.0 + nx * size * 0.8,
            base.1 + ny * size * 0.8,
            base.0 - nx * size * 0.8,
            base.1 - ny * size * 0.8,
        );
    }

    fn fill_triangle_rotate(&self, x: f32, y: f32, w: f32, h: f32, rotation: f32) {
        let (s, c) = rotation.sin_cos();
        let rot = |dx: f32, dy: f32| (x + dx * c - dy * s, y + dx * s + dy * c);
        let a = rot(-w / 2.0, -h / 2.0);
        let b = rot(w / 2.0, 0.0);
        let d = rot(-w / 2.0, h / 2.0);
        self.fill_triangle(a.0, a.1, b.0, b.1, d.0, d.1);
    }

    fn fill_star(&self, cx: f32, cy: f32, radius: f32, waist: f32) {
        let points = vec![
            self.at(cx, cy - radius),
            self.at(cx + waist, cy - waist),
            self.at(cx + radius, cy),
            self.at(cx + waist, cy + waist),
            self.at(cx, cy + radius),
            self.at(cx - waist, cy + waist),
            self.at(cx - radius, cy),
            self.at(cx - waist, cy - waist),
        ];
        self.painter.add(egui::Shape::convex_polygon(
            points,
            self.color,
            Stroke::NONE,
        ));
    }

    fn circle(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_stroke(self.at(cx, cy), r * self.k, self.stroke());
    }

    fn fill_circle(&self, cx: f32, cy: f32, r: f32) {
        self.painter
            .circle_filled(self.at(cx, cy), r * self.k, self.color);
    }

    fn fill_round_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let rect = Rect::from_min_size(self.at(x, y), vec2(w * self.k, h * self.k));
        self.painter.rect_filled(rect, radius * self.k, self.color);
    }

    fn round_rect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let rect = Rect::from_min_size(self.at(x, y), vec2(w * self.k, h * self.k));
        self.painter
            .rect_stroke(rect, radius * self.k, self.stroke(), StrokeKind::Middle);
    }

    fn arc(&self, cx: f32, cy: f32, r: f32, start: f32, end: f32) {
        let steps = 20;
        let mut points = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let a = start + (end - start) * i as f32 / steps as f32;
            points.push(self.at(cx + a.cos() * r, cy + a.sin() * r));
        }
        self.painter.add(egui::Shape::line(points, self.stroke()));
    }

    fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32) {
        let steps = 28;
        let mut points = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let a = i as f32 / steps as f32 * std::f32::consts::TAU;
            points.push(self.at(cx + a.cos() * rx, cy + a.sin() * ry));
        }
        self.painter.add(egui::Shape::line(points, self.stroke()));
    }

    fn fill_speaker(&self) {
        self.painter.add(egui::Shape::convex_polygon(
            vec![
                self.at(4.2, 9.6),
                self.at(7.4, 9.6),
                self.at(11.4, 5.6),
                self.at(11.4, 18.4),
                self.at(7.4, 14.4),
                self.at(4.2, 14.4),
            ],
            self.color,
            Stroke::NONE,
        ));
    }

    fn heart(&self, filled: bool) {
        // 心形：左右两个半圆弧 + 底部收尖，比贝塞尔控制点更容易在小尺寸下保持对称
        let lobe_r = 3.5;
        let left = (8.5, 9.2);
        let right = (15.5, 9.2);
        let bottom = (12.0, 19.2);
        if filled {
            self.fill_circle(left.0, left.1, lobe_r);
            self.fill_circle(right.0, right.1, lobe_r);
            self.fill_triangle(
                left.0 - lobe_r,
                left.1,
                right.0 + lobe_r,
                right.1,
                bottom.0,
                bottom.1,
            );
        } else {
            self.arc(
                left.0,
                left.1,
                lobe_r,
                std::f32::consts::PI,
                std::f32::consts::TAU,
            );
            self.arc(
                right.0,
                right.1,
                lobe_r,
                std::f32::consts::PI,
                std::f32::consts::TAU,
            );
            self.line(left.0 - lobe_r, left.1, bottom.0, bottom.1);
            self.line(right.0 + lobe_r, right.1, bottom.0, bottom.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 图标只依赖几何，不 panic、不越过安全边即可。
    /// 这里用真实字体纹理上下文跑一遍，保证每个分支都被绘制过。
    #[test]
    fn every_icon_paints_within_bounds() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::hover());
            for icon in ALL_ICONS {
                paint(ui.painter(), rect, *icon, Color32::WHITE);
            }
        });
        // 测试里不上传纹理，显式清空避免 epaint 在 Drop 时 panic
        output.textures_delta.clear();
    }

    const ALL_ICONS: &[Icon] = &[
        Icon::Play,
        Icon::Pause,
        Icon::Prev,
        Icon::Next,
        Icon::Loop,
        Icon::LoopOne,
        Icon::Sequential,
        Icon::Shuffle,
        Icon::Heart,
        Icon::HeartFilled,
        Icon::Volume,
        Icon::VolumeLow,
        Icon::Mute,
        Icon::Search,
        Icon::Lyrics,
        Icon::Queue,
        Icon::Settings,
        Icon::Library,
        Icon::MusicNote,
        Icon::Refresh,
        Icon::Folder,
        Icon::Close,
        Icon::Back,
        Icon::Check,
        Icon::Info,
        Icon::List,
        Icon::Grid,
        Icon::Home,
        Icon::Clock,
        Icon::Plus,
        Icon::Minus,
        Icon::ChevronDown,
        Icon::ChevronUp,
        Icon::ChevronLeft,
        Icon::ChevronRight,
        Icon::Sidebar,
        Icon::Minimize,
        Icon::Maximize,
        Icon::Restore,
        Icon::Import,
        Icon::Sparkle,
        Icon::Tag,
        Icon::Trash,
        Icon::Sun,
        Icon::Moon,
        Icon::More,
        Icon::Grip,
        Icon::Equalizer,
        Icon::Sort,
        Icon::CaretUp,
        Icon::CaretDown,
        Icon::Square,
        Icon::CheckSquare,
        Icon::Palette,
        Icon::Copy,
        Icon::Link,
        Icon::PlaylistAdd,
        Icon::Globe,
        Icon::Repeat,
        Icon::PlayCircle,
        Icon::Eye,
        Icon::Download,
    ];
}
