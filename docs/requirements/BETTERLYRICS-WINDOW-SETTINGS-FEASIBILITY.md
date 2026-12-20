# BetterLyrics 音效对比与歌词窗口设置复刻可行性报告

分析日期：2026-12-20
分析对象：`https://github.com/jayfunc/BetterLyrics`（`dev` 分支，commit `54896bb`）
分析方法：GitHub API 拉取完整文件树（1183 个文件）+ 逐文件读取核心源码（设置模型、枚举、ViewModel、音频服务）。
对比基线：本仓库 `RustMusicPlayer`（egui/eframe 0.38 + glow + rodio 0.23）。

---

## 任务1：BetterLyrics 是否用了我们这样的音效功能

**结论：没有。BetterLyrics 不具备我们项目里的「DSP 音效链 / 均衡器」这类改变声音本身的音效功能。**

### 证据

1. **文件树全库搜索**：`Equalizer` / `DSP` / `SoundEffect` / `Reverb` / `BassBoost` / `FX` 等关键词在 1183 个文件中**零命中**（`eq` 的命中全是 `Request`/`Navigate` 等单词的子串，非均衡器）。
2. **唯一的音频处理类 `AudioMixerService`**（`Interfaces/Services/IAudioMixerService.cs`）接口只有 6 个方法，全部是音量控制：
   - `SetApplicationVolume` / `GetApplicationVolume`（按进程或 AUMID）
   - `SetSystemVolume` / `GetSystemVolume`
   基于 NAudio `MMDeviceEnumerator` 的 WASAPI 音量端点，**只调音量，不做任何音效渲染**。
3. **`ISpectrumAnalyzerProvider`**（频谱分析）读取 `SmoothSpectrum` / `CurrentBassEnergy`，用于**可视化**（下方频谱叠层、封面呼吸），属于「读取分析声音」，不是「改变声音」。
4. **`PlaybackLibSettingsSection`** 枚举只有 `General / LyricsProcessing / Integration / RealtimeStatus` 四类，没有音效分区。
5. 依赖清单里的 NAudio 用途是「Audio playback and WASAPI loopback for spectrum visualization」（播放 + 环回取频谱），不是音效处理。
6. README Highlighted Features 里没有任何音效 / 均衡器 / 音质相关描述，主打的是歌词可视化、动态背景、多端同步、OBS/NDI 输出。

### 与我们的差异

| 维度 | BetterLyrics | 我们（RustMusicPlayer） |
| --- | --- | --- |
| DSP 音效预设 | 无 | 有（`media/fx_engine.rs`，vocal lift 等预设） |
| 十段均衡器 | 无 | 有（播放页常驻 EQ 面板，含附加音效、防爆音） |
| 音效作用方式 | 不涉及 | 实时作用于播放流，不改音频文件 |
| 音量控制 | 有（系统/应用音量） | 有 |
| 频谱可视化 | 有（WASAPI 环回） | 有（RMS/FFT 驱动封面光圈） |

**判断**：音效功能是我们项目的**优势项**，BetterLyrics 没有可借鉴之处；反过来它把精力全放在歌词窗口视觉上，这正是任务2要借鉴的部分。

---

## 任务2：完整复刻其歌词窗口管理设置的可行性报告

### 2.1 目标范围界定

用户点名的六项对应 BetterLyrics 歌词窗口管理的 7 个分区（`LyricsWindowManagerSettingsSection`：`Window / Layout / LyricsStyle / LyricsBackground / LyricsEffect / AlbumArt / VisualStyle`）中的六块。六大设置模型全部位于 `Models/Settings/`，每个都是 `ObservableObject + ICloneable`，字段以 JSON 持久化到 `AppSettings.WindowBoundsRecords`（多窗口，每窗口一套独立配置）。

### 2.2 逐模块功能清单与复刻难度

#### ① 歌词效果设置（LyricsEffectSettings，约 40 字段）

| 子功能 | 关键字段 | 我们现状 | 难度 |
| --- | --- | --- | --- |
| 逐字扫色模式 | `WordByWordEffectMode`（Auto/Never/Always） | 已有逐字扫色，但没有 Auto/Never/Always 开关 | 低 |
| 模糊 / 渐隐 / 边缘羽化 / 出视野 | 4 个 bool | 已有非当前行模糊；渐隐已有；羽化/出视野缺 | 中 |
| 发光（含 HDR、长音节范围、自动强度） | `IsLyricsGlowEffectEnabled` / `LyricsGlowEffectScope` / `LongSyllableDuration` / `Amount` | 已有扫色发光，但无长音节范围与 HDR | 中 |
| 阴影 | `IsLyricsShadowEffectEnabled` / `Amount` | 缺 | 低 |
| 缩放（长音节放大、自动强度） | `IsLyricsScaleEffectEnabled` / `Amount`(115%) | 缺 | 中 |
| 浮动动画 | `IsLyricsFloatAnimationEnabled` / `Amount` / `Duration` | 缺 | 中 |
| 滚动缓动（Spring/各类 Easing + 上下 duration/delay） | `LyricsScrollEasingType/Mode` + 6 个时长字段 | 缺（当前固定滚动） | 中高 |
| 扇形歌词 / 3D 歌词（X/Y/Z 角度 + 深度 + 自动） | `IsFanLyricsEnabled` / `Is3DLyricsEnabled` 等 | 缺 | 高 |
| 呼吸效果 / 停顿圆点 | `IsLyricsBrethingEffectEnabled` / `GapDots` | 缺 | 中 |

#### ② 专辑封面设置（AlbumArtAreaStyleSettings + AlbumArtAreaEffectSettings）

- 样式：封面圆角（12%）、封面阴影、歌曲信息阴影 — 我们已有圆角 + 灰影，缺独立强度参数。
- 效果：歌曲信息自动滚动、切换动画（Slide 等）、淡出渐变（4 个方向坐标）、鼠标视差 — 基本都缺。
- 难度：中（视差在低帧率下要控制性能）。

#### ③ 歌词样式设置（LyricsStyleSettings，约 40 字段）

- 字号：拼音/原文/译文三档独立字号 + 动态字号 — 我们只有单一 `lyric_font_scale`。
- 透明度：拼音/已播/未播/译文四档 — 我们只有扫色/底色两色。
- 对齐：左/中/右、是否用内嵌对齐、横排/竖排、层顺序（Primary/Secondary/Tertiary 可拖拽排序）— 我们缺。
- 颜色：背景字/已播/未播/描边各 5 组，每组可选「自适应彩色 / 自适应灰度 / 自定义」— 我们已有底色/扫色 + 自动派生色，但没有描边与这么多组合。
- 字重 11 档、行距（整体/内部）、CJK/西文字体分离、当前行位置（50%）、固定行布局（行数/播放行位置/拼音译文比例）— 大部分缺。
- 难度：中高（布局模型要重写，但 egui 完全可做）。

#### ④ 叠层设置（LyricsBackgroundSettings，约 60 字段）

- 12 层可拖拽排序的叠层（`LyricsOverlayLayerOrder`）：纯色、桌面壁纸、封面叠层、流体、频谱、雪花、雾、雨滴、语义特效、歌词、专辑图、歌曲信息 — 我们缺「层排序」这个核心概念。
- 每层又有 opacity / 呼吸 / 视差 / 灵敏度等参数：频谱（曲线/柱状、数量 32、灵敏度、延迟）、雪花、雾、雨滴（速度/大小/密度/光角/阴影）、流体（速度/光波/抖动/色 dithering）等。
- 难度：**高**。流体背景用 ComputeSharp（HLSL compute shader），我们 egui+glow 无计算着色器，需用简化算法替代。

#### ⑤ 视觉风格设置（VisualStyleSettings，约 40 字段）

- 像素化、调色板量化（含 dithering）、扫描线、色差（径向）、胶片颗粒/灰尘/门抖、VHS 抖动、CRT 曲率、磷光遮罩、屏幕闪烁、圆角、暗角、调色（亮度/对比度/饱和度/色温）、Bloom — 约 17 类后处理滤镜。
- 难度：**高**。这些是 Win2D 的像素级后处理，egui 原生不支持，需要自定义 shader 或 CPU 处理，性能代价大。

#### ⑥ 窗口设置（LyricsWindowStatus，约 60 字段）

- 多窗口管理：`WindowBoundsRecords` 支持多个歌词窗口配置，每个有独立名称。
- 位置/状态：显示器绑定（EDID/DevicePath）、工作区、置顶（含轮询）、显示在切换器、壁纸模式、Wallpaper Engine 绑定、锁定（含无边框/隐藏解锁按钮）、任务栏停靠（左右）、全屏/最大化、窗口尺寸、Dock 高度。
- 播放条：自动隐藏/常驻、时间区/进度条/更多按钮开关、背景样式、时间轴歌词预览。
- 自动隐藏：暂停时隐藏、无会话时隐藏、延迟。
- 调色板：环境取色（窗口边缘/专辑图）、WuQuantizer 提取、色度/色调/population 权重阈值。
- 输出：Spout / NDI 广播输出。
- 难度：**很高**。壁纸模式、Wallpaper Engine 绑定、任务栏停靠、Spout/NDI 都是 Windows 平台深度集成，egui/eframe 无对应能力；置顶/锁定/取色可部分实现。

### 2.3 总体可行性结论

**技术上可行，但「完整复刻」的代价极高，建议分级取舍，不建议一次性全做。**

按可行性分三档：

- **A 档（可直接做，1-2 周量级）**：歌词效果里的开关类（模糊/渐隐/发光/阴影/缩放/浮动）、歌词样式里的字号/透明度/对齐/字重/行距/字体分离、封面圆角/阴影强度、窗口置顶/锁定/自动隐藏/多窗口配置。这些在 egui 里都是参数化重绘 + 配置落盘，我们已有歌词绘制、配置持久化、封面处理基础。
- **B 档（要写新渲染管线，1-2 月量级）**：滚动缓动系统、固定行布局、层排序与叠层参数（频谱/雪花/雾/雨滴用 CPU 或简化 shader）、3D/扇形歌词、取色调色板权重。需要引入新的渲染抽象，但仍在 Rust+egui 能力范围内。
- **C 档（平台能力缺失，不建议复刻）**：流体背景 ComputeSharp 计算着色器、17 类视觉后处理滤镜（需 wgpu 自定义 shader 重写）、桌面壁纸模式、Wallpaper Engine 绑定、任务栏停靠、Spout/NDI 输出。这些要么依赖 Windows 专属 API，要么要更换渲染后端（egui→wgpu 直绘），投入产出比低。

### 2.4 实现路线建议（若决定做）

1. **数据模型先行**：在 `core/config.rs` 增加 `LyricVisualConfig` 结构（对应 6 个模型），全部 serde 落盘，兼容默认值。这一步可独立验证，不影响现有 UI。
2. **A 档通过设置页落地**：在 `lyric_settings_view.rs` 现有窗口里分区加控件，改动可控。
3. **渲染层解耦**：把 `playing_view.rs` 的歌词绘制抽成接受配置参数的函数，避免每加一个效果就改一处绘制代码。
4. **B 档分批**：先滚动缓动 + 固定行布局，再叠层排序，最后 3D/扇形。
5. **C 档明确不做**，在文档里标记为非目标。

### 2.5 风险提示

- **性能**：egui 每帧重绘，17 类滤镜 + 12 层叠层同时开会把帧率压垮；BetterLyrics 靠 Win2D GPU 硬件加速才撑住。
- **架构差异**：BetterLyrics 是「独立歌词窗口 + 多窗口管理」应用，我们是「单窗口音乐播放器 + 内嵌歌词页」；窗口管理那一整套（多窗口/壁纸/任务栏）复刻的前提是产品形态改变，这超出了设置项本身。
- **配置复杂度**：单个歌词窗口配置约 200 个字段，若不做好分组与搜索（`SettingSearchItem`），用户会迷失；我们当前设置页是「一次一类」导航，可借鉴其分区思路。

---

## 附：分析所依据的关键源码文件

| 用途 | 文件路径（BetterLyrics 仓库） |
| --- | --- |
| 分区枚举 | `Core/Enums/LyricsWindowManagerSettingsSection.cs`（7 分区） |
| 歌词效果 | `Core/Models/Settings/LyricsEffectSettings.cs`（约 40 字段） |
| 歌词样式 | `Core/Models/Settings/LyricsStyleSettings.cs`（约 40 字段） |
| 视觉风格 | `Core/Models/Settings/VisualStyleSettings.cs`（约 40 字段） |
| 背景叠层 | `Core/Models/Settings/LyricsBackgroundSettings.cs`（约 60 字段） |
| 封面区样式/效果 | `Core/Models/Settings/AlbumArtAreaStyleSettings.cs`、`AlbumArtAreaEffectSettings.cs` |
| 窗口配置 | `Core/Models/Settings/LyricsWindowStatus.cs`（约 60 字段） |
| 窗口设置逻辑 | `Core/ViewModels/WindowSettingsControlViewModel.cs` |
| 聚合配置 | `Core/Models/Settings/AppSettings.cs` |
| 音量服务（非音效） | `Core/Interfaces/Services/IAudioMixerService.cs` |
| 频谱分析（非音效） | `Core/Interfaces/Providers/ISpectrumAnalyzerProvider.cs` |
