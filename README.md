<p align="center">
  <a href="https://github.com/zys747526271/RustMusicPlayer"><strong>韵律Music · RustMusicPlayer</strong></a>
  <br>
  <a href="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License: MIT OR Apache-2.0"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Built with Rust"></a>
  <a href="https://github.com/zys747526271/RustMusicPlayer/releases"><img src="https://img.shields.io/badge/version-v0.10.0-green.svg" alt="Version v0.10.0"></a>
  <a href="https://www.microsoft.com/windows"><img src="https://img.shields.io/badge/platform-Windows-blue.svg" alt="Platform: Windows"></a>
</p>

# 韵律Music（RustMusicPlayer）· v0.10.0

一个**完全本地**的 Windows 音乐播放器：界面由 egui/eframe 逐像素手绘，音频由 rodio 播放，元数据交给 lofty。
不依赖浏览器内核与外部 UI 组件库，图标、渐变、极光与动效均为矢量绘制；内嵌 Noto Sans SC 字体，单个可执行文件即可运行。

## 界面预览

![播放页（v0.9.0 截图）](docs/screenshots/v0.9.0-playing-dark.png)

> 上图为 v0.9.0 播放页截图；当前版本为 v0.10.0。

## 功能亮点

- **逐字扫色歌词**：按每个字的真实时间轴精准染色，唱过的字变为强调色；视觉中心行放大，其余行统一字号并渐隐虚化，切换流畅不卡顿。
- **丰富的歌词效果**：支持呼吸脉动、长音节缩放、辉光、景深模糊、阴影、边缘羽化、间奏呼吸点、浮动、3D 倾斜与多种滚动缓动，横排 / 竖排均可用。
- **歌词与封面设置**：可调字号、字重、描边、间距、颜色、对齐、层顺序，以及专辑封面圆角、阴影、切换动画、视差与标题跑马灯。
- **从封面取色的视觉**：整窗极光、呼吸光晕与播放栏流光都从专辑封面取色，随主题与切歌平滑过渡。
- **完整音效链**：十段均衡器、前置增益、低音增强、混响、多组听感预设、原生参数滤波链，以及播放 / 暂停淡入淡出。
- **本地优先**：曲库、歌词、封面与设置全部保存在本地，不联网也能完整使用。

## 快速开始

**下载使用**：前往 [Releases](https://github.com/zys747526271/RustMusicPlayer/releases) 下载 `rust_music_player.exe`，Windows 10/11 直接运行。首次启动会在同级目录自动创建 `music/`、`data/` 与 `logs/`。

**从源码运行（开发环境）：**

```bat
dev.bat run              :: 编译并运行
dev.bat test             :: 运行全部单元测试
dev.bat build --release  :: 构建发布版
```

`dev.bat` 会自动注入可移植 Rust 工具链路径，无需另装 Rust。发布版位于 `target\release\rust_music_player.exe`。

## 功能一览

### 播放与歌词
- 全屏播放页：封面从播放条放大铺满，歌曲信息与歌词整组滑入；歌词支持点击跳转与拖拽预览。
- 播放条：显示歌词或歌名歌手、进度、播放模式、音量、均衡器与队列；切歌极光带方向性过渡。
- 单一播放队列：从哪个列表点播，就以该列表为本轮范围，一轮内不重复；支持列表内插播策略、随机 / 真随机模式与启动续播。

### 曲库与列表
- 递归扫描曲库并读取内嵌标签，支持 mp3 / flac / ogg / wav / m4a（含 ALAC 与 Ogg-Opus）。
- 列表 / 网格视图、表头排序、多关键词搜索、歌手 / 专辑分类页、封面缩略图快捷播放、批量管理。
- 音乐库、最近播放、我的喜欢与自建列表；支持列表拖拽排序、自定义图标、右键编辑歌曲信息。

### 音效
- 十段均衡器与前置增益，多组预设可一键切换并持久化；支持导入 APO 参数滤波链。
- 低音增强、混响、智能音效、超重低音、全景环绕、外放环绕、现场律动、虚拟音乐厅、清澈人声等预设，接入真峰值 Limiter 与响度对齐。

### 窗口、主题与字体
- 无系统标题栏：自绘标题栏、拖拽移动、双击最大化、四边四角缩放与 Win11 圆角。
- 夜晚 / 白天 / 跟随时间三档主题，多档强调色；支持「减弱流光效果」与窗口比例缩放开关。
- 内嵌 Noto Sans SC 常规与粗体（SIL OFL 1.1），全部图标按 24×24 矢量绘制。

## 常见问题

- **需要联网吗？** 不需要。曲库、歌词、封面与音效全部本地可用。
- **支持哪些格式？** mp3 / flac / ogg / wav / m4a，元数据由 lofty 读取。
- **会修改原始音乐文件吗？** 默认复制模式只复制文件；链接模式只登记路径，不改外部文件。应用内编辑的歌曲信息仅写入应用侧数据。
- **支持 macOS / Linux 吗？** 目前仅支持 Windows，Win11 圆角、系统媒体控制与网络层依赖 Windows API。
- **为什么用 glow 渲染？** 本机 wgpu 初始化会崩溃，glow 渲染后端可稳定运行，因此固定使用 glow。

## 数据目录

运行时目录均从应用根目录推导（调试构建为仓库根，发布构建为 exe 所在目录）：

| 路径 | 内容 |
| --- | --- |
| `data/config.toml` | 界面偏好、音效、歌词设置与上次播放进度 |
| `data/library.toml` | 喜欢、最近播放、自建列表、播放热度与歌曲信息覆盖 |
| `data/artwork/` | 应用侧封面与本地缓存资产 |
| `music/` | 默认曲库目录，新导入歌曲平铺存放 |
| `logs/` | 按天滚动的运行日志 |

## 文档

- 需求与迭代记录：[docs/requirements/CHANGELOG.md](docs/requirements/CHANGELOG.md)
- 界面改进计划：[docs/requirements/REQ-001-ui-improvement.md](docs/requirements/REQ-001-ui-improvement.md)
- 性能报告：[docs/PERFORMANCE_REPORT.md](docs/PERFORMANCE_REPORT.md)
- 文档索引与维护规范：[docs/README.md](docs/README.md)

## 致谢

感谢以下项目、资源与设计参考：

- [egui / eframe](https://github.com/emilk/egui)（MIT OR Apache-2.0）与 [epaint](https://github.com/emilk/egui)（MIT OR Apache-2.0）——立即模式 GUI、文本排版与矢量绘制基础。
- [rodio](https://github.com/RustAudio/rodio)（MIT OR Apache-2.0）——音频解码与播放；[lofty](https://github.com/Serial-ATA/lofty-rs)（MIT OR Apache-2.0）——音频标签读写；[opus-pure](https://crates.io/crates/opus-pure)——纯 Rust Ogg-Opus 解码。
- [rustfft](https://github.com/ejmahler/RustFFT)（MIT OR Apache-2.0）——音频频谱分析；[image](https://github.com/image-rs/image)（MIT OR Apache-2.0）——封面解码与缩放；`windows`（MIT OR Apache-2.0）——Win32 / WinRT 系统集成。
- [BetterLyrics](https://github.com/jayfunc/BetterLyrics)——歌词窗口设置布局、歌词动画与逐字扫色体验的参考。
- [Lyricify-Lyrics-Helper](https://github.com/WXRIW/Lyricify-Lyrics-Helper)（Apache-2.0）——KRC / QRC 逐字歌词解密算法的参考。
- Salt Player 与 QQ 音乐——音效、随机播放、队列与界面交互设计的参考。
- [Noto Sans SC](https://github.com/notofonts/noto-cjk)——界面字体，采用 [SIL Open Font License 1.1](https://openfontlicense.org/)（OFL-1.1），字体文件编译期内嵌进 exe；字体版权归 Google、Adobe 及 Noto 贡献者所有。
- 图标、渐变、极光与动效均为本项目自绘，未使用第三方图标库或 UI 组件库。

## 许可

Copyright (c) 2026 zhou9 (zys747526271)

本项目采用 **MIT OR Apache-2.0** 双许可，你可以任选其一使用：

- [MIT License](LICENSE-MIT) — 宽松、简洁，适合绝大多数场景；
- [Apache License 2.0](LICENSE-APACHE) — 包含明确的专利授权条款。

详见仓库根目录的 `LICENSE-MIT` 与 `LICENSE-APACHE` 文件。内嵌字体 Noto Sans SC 另遵循 SIL OFL 1.1，见「致谢」章节。