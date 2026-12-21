# 需求变更记录

按版本倒序记录。每条包含：版本、日期、变更需求、变更类型、原因。

## v3.8.4 — 2026-12-21

四十三轮｜README 精简并彻底移除在线匹配介绍。

- 变更类型：文档重构。
- 原因：用户反馈主页 README 中仍保留在线匹配（曲目信息 / 封面）与「在线匹配与资产同步」介绍，界面预览截图过多，且介绍内容冗长、版本信息未统一到 v0.10.0。
- 改动：重写 `README.md`，只保留界面预览（单张 v0.9.0 播放页截图并注明当前版本为 v0.10.0）、功能亮点、快速开始、功能一览、常见问题、数据目录、文档链接、致谢与许可；彻底删除在线匹配相关章节、截图与关键词；徽章、标题与下载说明统一为 v0.10.0；补充 GitHub Releases 下载入口。
- 验证：全文检索确认 README 无「在线匹配」残留，功能说明不含其他项目名（致谢清单除外）。

## v3.8.3 — 2026-12-21

四十二轮｜清理功能说明中的外部项目名 + GitHub 介绍文档整理与致谢补充。

- 变更类型：文案清理 + 文档更新。
- 原因：用户要求功能说明中「逐项对应 BetterLyrics」这类外部项目名引用全部去掉，项目内不再以其他项目名描述功能；同时优化 GitHub 介绍文档，去掉在线匹配歌词的介绍，并补充本项目引用 / 参考项目的致谢。
- 改动：
  1. **界面文案**：`lyric_settings_view.rs` 中歌词样式、歌词效果、叠层、视觉风格四处说明去掉外部项目名与设置类名，改为纯功能描述；分组标题注释同步中性化。
  2. **源码注释**：清理 `src/` 中歌词样式 / 效果 / 字体 / 主题 / 逐字扫色 / 匹配与解密封装等文件注释里的外部项目名与字段对照名，保留功能语义；测试名 `default_matches_betterlyrics` 改为 `default_matches_recommended`；QQ 音乐作为实际匹配服务来源的显示名保留。
  3. **GitHub 介绍文档（README）**：功能描述中移除对其他播放器设计 / 队列 / 音效的引用；删除「在线匹配（歌词）」截图与在线匹配歌词的来源、接口、缓存与设置说明，在线匹配部分仅保留封面与曲目信息补齐及资产嵌入；新增「致谢」清单，列明参考项目（BetterLyrics、Lyricify-Lyrics-Helper、Salt Player、QQ 音乐）与引用依赖（egui/eframe、epaint、rodio、lofty、rustfft、image、windows、Noto Sans SC 等）及许可。
- 验证：`dev.bat check --all-targets` 通过；`dev.bat test` 全量通过。

## v3.8.2 — 2026-12-21

四十一轮｜默认歌词设置对齐当前参数 + 歌词渲染性能优化。

- 变更类型：默认值同步 + 性能优化。
- 原因：用户要求以当前「播放页 / 歌词设置」参数作为新用户默认，并解决听歌/切换音效后内存翻倍（约 200→460MB）、暂停仍 GPU 50% 的问题。
- 改动：
  1. **默认值对齐当前释放配置**：`LyricStyleConfig` 原本已一致；`LyricEffectConfig::default()` 将阴影 / 辉光 / HDR 辉光 / 长音节缩放默认关闭，3D 自动倾斜默认开启且 `d3_x_deg = 16`；`AlbumArtConfig::default()` 将封面阴影与歌曲信息阴影默认改为 0；其余字段（模糊、呼吸、浮动、3D 开关、间奏点、滚动手感等）与当前配置一致。
  2. **呼吸动画改为字形网格缩放**：`playing_view` 不再用 `breath_scale` 乘以字号，而是对已缓存的固定字号绘制结果做 `Ui::with_visual_transform` 整体缩放（绕行中心），不产生新字号 / 新字形，动效仍逐帧连续。
  3. **长音节缩放改为字形网格缩放**：横排逐字路径不再用 `font_for_weight(size * s)` 重新排字栅格化，统一复用基础字号 galley，通过 `TextShape::transform` 绕字中心按倍率缩放（含阴影 / 描边 / 扫色裁剪 / 辉光范围按缩放后尺寸计算），动画平滑且字体图集字号种类恒定；竖排路径缩放倍率量化到 0.05 档限制字号种类，竖排单列适配字号取整。
  4. **暂停冻结动效与重绘**：`App` 新增只在播放时累加的 `lyric_anim_time`，播放页呼吸 / 浮动 / 3D / 间奏点使用该时钟；`request_repaint()` 仅在播放中请求，暂停后歌词动效冻结、GPU 不再按刷新率持续重绘。
- 验证：`dev.bat check --all-targets` 零错误；`dev.bat test` 全量通过；`dev.bat build --release` 重新构建。

## v3.8.1 — 2026-12-21

四十轮｜软件产品版本号更新（0.9.0 → 0.10.0）。

- 变更类型：版本维护。
- 原因：软件产品版本自 v0.9.0 起一直未随播放体验、歌词效果与音效 DSP 多轮迭代递增，界面与构建产物仍显示 v0.9.0。
- 改动：`Cargo.toml` 的包版本由 `0.9.0` 升至 `0.10.0`（`Cargo.lock` 同步）；界面 `VERSION`、窗口/设置版本文字、缓存歌词文件头 `[ve:RustMusicPlayer …]` 与嵌入标签均通过 `CARGO_PKG_VERSION` 自动跟随；README 徽章/标题/项目结构版本与 `docs/README.md` 版本约定同步更新。历史截图与旧 CHANGELOG 中记录的 v0.9.0 保持不变。
- 验证：`dev.bat check --all-targets` 零警告；`dev.bat test` 全绿；`dev.bat build --release` 通过且 release 已更新为 v0.10.0。

## v3.8.0 — 2026-12-21

三十九轮｜音效 DSP 深度重构与全预设听感修复（接续「音效算法优化与提升」未完成项 + 实听反馈复检）。

- 变更类型：Bug 修复 + 算法/听感优化 + 功能完善。
- 原因：Qwen 在「音效算法优化与提升」中留下 4 项测试失败与大量未提交改动；修复测试后用户实听反馈各预设存在杂音/底噪、全景与外放无立体空间感、音乐厅无空间感、超重低音嘈杂且鼓点不清、人声像收音机、现场律动有噪音无临场感、智能音效平庸等问题，逐项定位重做并复检。
- 改动：
  1. **确定性 Bug 与一致性**：修复 seek 后左右声道互换、EQ 双重衰减；用全通相位去相关替换会产生梳状凹口的交叉延迟；多声道旁路不再被单声道处理污染；移除设置页已失效的「附加音效」低音增强/混响/声场展宽三滑块；自动增益补偿关闭时改用补偿式前置增益预留限幅余量。
  2. **APO 原生参数滤波链**：`EqProcessor` 直接按 `ApoFilter`（Pk / LS / HS，LSC/HSC 映射到架式，保留 Fc/Gain/Q）渲染，十段滑块只作为整链中心频率响应近似显示，拖动频段滑块/选预设/重置退出原生模式（前置增益仍作用于原生链）；`Config` 新增 `eq_apo` / `eq_apo_active` 持久化；拖入 `.apo` 或可解析的 `.txt` 自动识别，解析器只接受紧跟在键后的有限数值（拒绝 NaN/Inf），原生链在 active 状态下被替换时重新 apply 并复位滤波器状态。
  3. **真峰值 Limiter 与 K 加权 AGC**：Limiter 改为 2ms lookahead + 4× 16-tap Blackman sinc 真峰值检测（读取最新逐样本历史）与平滑增益，attack 时间常数取 lookahead/5（约 5τ 收敛 99.3%，降低突发瞬态的 ISP 残留过冲）；`Agc` 改为 BS.1770 K 加权（HP 38.135Hz Q0.5 + HighShelf 1681.97Hz Q0.707 +4dB）相对响度对齐，带 -50dBFS 静音门限。
  4. **谐波列 / 瞬态 / de-esser**：低频谐波列改为 2~5 次切比雪夫谐波并收小权重，避免强失真；瞬态设计器改为 RMS 快/慢双包络差值调增益，消除持续高频上的 2f 增益纹波；`DynBand` 提供可选低通动态低频控制与高通侧链 de-esser。
  5. **FDN 音乐厅混响**：8×8 Hadamard 反馈矩阵修正为正交归一 ±1/√8；前 4 条线对应左声道、后 4 条对应右声道，早期反射左右交替抽头，左右全通扩散延迟分开；混响输入加 150Hz 高通并将输出改为固定宽带增益，避免按 DC 归一化把中高频尾音压到几乎听不见，RT60 1.2s、干湿约 68/32。
  6. **全预设听感重调**：
     - 智能音效：115Hz +4dB 低架（60~100Hz 实际提升约 +2.5~+3.7dB，修正原 65Hz 低架在 100Hz 仅 +0.62dB 导致低音体感偏弱的问题）+ 9kHz +2.5dB 高架 + 2.8kHz +1.5dB 存在感 + Side×1.2，动态低频 -12dBFS 起控，去掉全带压缩；
     - 超重低音：75Hz +3dB 低架、55Hz +3.5dB、95Hz +1.8dB，100Hz 实测约 +4.2dB，谐波仅 8% 点缀，去全带压缩；
     - 全景环绕 / 外放环绕：Side×1.35 + 全通去相关 + 6/4 tap 左右交替早期反射 + 短混响（RT60 0.65s / 0.5s），实测侧向能量约 -3.6dB / -1.5dB；
     - 现场律动：瞬态增强 1.35×、4 tap 早期反射 + RT60 0.45s 短混响，去全带压缩；
     - 清澈人声：HP45、3kHz +1.6dB、250Hz -1dB、8kHz +1.2dB、Mid +0.5dB，de-esser 阈值 -18dBFS 最多压 4dB、压缩 1.6:1，保留低频厚度与高频空气感；
     - 虚拟音乐厅：6 tap 早期反射 + FDN 湿声提升到约 -1.3dB、左右相关性约 0.02，尾音清晰且不轰不闷。
  7. **离线验收测试**：新增 `presets_are_clean_and_spatial` 检查所有预设 1kHz 稳态 THD+N < -45dB、环绕/外放/音乐厅侧向宽度及 FDN 湿声电平与左右去相关；新增 `thdn_db` 稳态失真测量助手与 `bass_preset_100hz_distortion_is_low`（超重低音 100Hz 实测 THD+N 约 -55.5dB）；修正 ISP/Limiter 的 fs/4 测试信号与断言、K 加权衰减断言、FDN 湿声测试；新增 APO 非有限数值解析测试。
  8. **提交后算法复检**：逐项核对 Limiter / AGC / ReverbTail / FxProcessor / EqProcessor / EffectChain / APO 解析与发布链路，落地上述 115Hz 低架修正、Limiter 收敛加速、APO 有限数值与链替换复位修复；确认 FDN 湿声约 -1.3dB、左右相关 0.02，全景/外放侧向能量约 -3.6/-1.5dB，超重低音 100Hz 失真约 -55.5dB、提升约 +4.2dB，各预设无新增失真或越限。
- 验证：`dev.bat check --all-targets` 零警告；`dev.bat test`（376 passed / 0 failed / 3 ignored）；`dev.bat build --release` 通过且 release 已更新。

## v3.7.0 — 2026-12-20

三十八轮｜「播放页/歌词设置」歌词效果全量实现（对齐 BetterLyrics）+ 三轮验收反馈修复 + 删除扇形 + 新默认参数。

- 变更类型：功能新增 + 多轮 Bug 修复与视觉打磨 + 默认参数调整。
- 原因：按 BetterLyrics `LyricsEffectSettings` 补齐歌词效果设置页全部效果，并连续根据用户截图验收反馈修复间奏呼吸点、边缘羽化、辉光、景深模糊、长音节缩放、3D 歌词、滚动缓动与恢复默认等问题；最终按用户要求删除扇形歌词、修改分组标题，并把用户当前「播放页/歌词设置」参数设为新用户默认值。
- 改动：
  1. **配置模型与设置页**：新增 `core/lyric_effect.rs`（`LyricEffectConfig`、`EffectGroup`、`WordByWordMode`、`EffectScope`、`ScrollEasing` 及分组恢复）；`lyric_settings_view.rs` 的「歌词效果」页实现逐字与动态、景深与边缘、光影、缩放与浮动、3D 歌词、滚动动画等 Apple 风折叠分组，含开关 / 滑块 / 分段控件与每组独立「恢复」；底部「恢复默认」改为只重置当前所在标签页，其余页面保持不变。
  2. **逐字与间奏呼吸点**：间奏呼吸点改为通过 `lyrics::build_display_rows` 插入独立显示行，参与行距、滚动居中、点击命中与横竖排布局；边缘羽化补上可见效果，横竖排均适配。
  3. **景深模糊**：按行距 `smoothstep` 计算强度，新增连续 40 点高斯螺旋采样云（σ 随强度连续扩大）与 `layer_alpha` 归一，阴影与文字共用同一模糊核；修复 `with_alpha` 按预乘 `Color32` 二次预乘导致半透明模糊行变暗、透出背景青绿/紫蓝偏色的问题，改为还原非预乘 RGB 并让模糊层使用不透明基色 + 独立 alpha。
  4. **辉光**：去掉中心实心拷贝，改为 SDR 48 点 / HDR 64 点高斯采样云，按字边向外自然过渡；逐字缓存与连续裁剪使辉光随扫色逐字平滑扫过，不再半个字跳变或影响左侧区域；横竖排适配。
  5. **长音节缩放**：只缩放有拖音的音节（按逐字时间轴定位），包络改为非线性 `scale_pulse`（约前中段快速达峰、随后平滑回落、不在峰值停留），节奏随当前字时长变化；普通 LRC 无逐字轴时不缩放；横竖排适配。
  6. **3D 歌词**：补齐 3D 倾斜留白避免上下/左右裁切，加入鼠标位置互动与持续平滑重绘，改善动画卡顿；横竖排适配。
  7. **删除扇形歌词**：彻底移除设置页扇形开关/角度滑块、`fan_enabled`/`fan_angle` 配置字段、`fan_tilt_deg` 及播放页扇形旋转绘制逻辑，原「扇形与 3D」分组标题改为「3D 歌词」，摘要与分组重置仅保留 3D 项；旧配置中的 fan 字段反序列化时自动忽略。
  8. **滚动缓动**：提供弹簧、线性、平滑、利落、轻盈、丝滑、迅捷、柔和、微弹 9 个不重复预设；除弹簧/线性外采用连续三次贝塞尔曲线，修复缓动按钮重复标签与区域显示问题。
  9. **新用户默认参数**：按用户当前配置更新 `LyricStyleConfig`（未唱字不透明度 100%、关闭自动换行等）、`LyricEffectConfig`（模糊强度 0.05、关闭边缘羽化、阴影 20、开启间奏呼吸点、开启 SDR/HDR 辉光、开启长音节缩放 130%、浮动周期 2000ms 等）、`AlbumArtConfig`（封面圆角 20%、阴影 50%、歌曲信息阴影 50%、开启长标题滚动等）及 `Config` 旧字段默认值（扫色 `auto`、模糊强度 0.05）。
- 验证：`cargo check --all-targets` 通过，`cargo test`（368 passed / 0 failed / 3 ignored）通过，`cargo build --release` 完成且 release 已更新。

## v3.6.3 — 2026-12-20

三十七轮｜音效 DSP 全面审查修复：确定性 Bug + 算法/听感优化 + 并发/性能加固。

- 变更类型：Bug 修复 + 算法优化 + 并发/性能优化。
- 原因：用户要求检查音效算法是否存在 Bug 与可优化点，并确认「Bug、算法与听感优化、并发与性能」全部落地。
- 改动：
  1. **seek 后 EQ 失效修复**：`EqProcessor` 新增 `reset_state()`（只清滤波/AGC/Limiter 历史状态，保留系数与 version）；`EffectChain::try_seek` 改用它，不再把 EQ 重置成 0dB 并吞掉下一次调节；补回归测试。
  2. **连续调参不再重置 DSP 状态**：`Biquad` 新增 `update_coefficients()` 保留滤波器历史；`EqProcessor::configure` 连续拖动只更新系数，不重置 AGC/Limiter，切回 EQ 或 seek 时才清一次状态；FX 模式切换「自动增益补偿」只调用 `set_agc_enabled`，不截断混响尾音与延迟线。
  3. **AGC 相对响度 + 静音门限**：重做 `Agc` 为「参考干声 RMS / 处理输出 RMS」相对对齐并带 -50dBFS 静音门限（静音时保持增益），attack 15ms / release 1.5s；解决长静音后增益冲到 +3dB 的抽动，以及开/关音效整体音量差 1~4dB 的问题；新增长静音保持测试。
  4. **自动增益补偿接线**：`AudioEngine::set_eq` 在 EQ 模式传入 `settings.compensated_preamp_db()`，让「按净增益反向补偿前置增益」真正生效。
  5. **混响湿声归一化**：`ReverbTail` 按 `4 / Σ(1/(1-feedback_i))` 计算 `input_gain`，使高 RT60 下 comb 湿声稳态增益约 1，修复虚拟音乐厅湿声被放大 ~6 倍导致发浑/泵动/限幅失真；新增湿声稳态增益测试。
  6. **Limiter 改造**：改为 2ms lookahead 延迟线 + 瞬时峰值捕获/120ms 峰值保持 + 平滑增益 + 末端硬天花板兜底，去掉逐采样硬削与失效的 attack 平滑；新增延迟/直通与天花板测试。
  7. **立体声联动压缩**：`Compressor` 新增 `process_stereo()`，左右共用检测器与增益，保持声像/声道比例；新增联动测试。
  8. **低音谐波激励改进**：`dsp::cubic_harmonic` 生成不含线性基频的三次奇次谐波，超重低音改用 `harm_drive × 2` 驱动，小喇叭谐波补偿更明确且不直接抬升原基频。
  9. **高采样率早期反射修复**：`EarlyReflections` 缓冲容量提升到 32768（覆盖 137ms@192k），改为原地 `reconfigure` 并只遍历有效抽头；修复 >48k 时多个抽头钳到同一延迟的问题；新增 192k 长抽头测试。
  10. **参数快照并发安全**：`FxControl` 改为 seqlock（写开始/结束 version 变奇/偶，快照前后 version 一致才采用），杜绝 mode/增益撕裂读；新增并发一致性测试。
  11. **音频回调性能与一致性**：`EffectChain::sync` 缓存 `active_mode`，`process_frame` 不再每采样读原子快照，也不存在「新 mode 已见但处理器未配置」窗口；同步计数改为按帧 512；`FxProcessor` 预存 `bypass` 去掉每采样字符串比较。
- 验证：`cargo fmt` + `cargo check --all-targets`（零警告）+ `cargo test`（359 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。
- 工作区：v3.6.3 连同 v3.6.0~v3.6.2 一并提交。

## v3.6.2 — 2026-12-20

三十六轮收尾｜播放栏歌曲信息阴影展示位收敛。

- 变更类型：Bug 修复 / 视觉收敛。
- 原因：用户实测反馈播放栏左下角及主页底部播放栏的歌曲信息仍带阴影，明确要求删除播放栏阴影，仅保留播放页歌词上方信息头阴影。
- 改动：
  1. `player_bar.rs::draw_info_text` 增加 `with_shadow` 参数；主页底栏歌名 / 歌手 / 播放副行与播放页底栏左下角歌名 / 歌手均传 `false`，不再绘制任何投影，长标题滚动逻辑保持不变。
  2. 播放页歌词上方歌曲信息头继续使用「歌曲信息阴影」设置。
- 验证：`cargo test`（350 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.6.1 — 2026-12-20

三十六轮｜浅色主题下歌曲信息阴影与歌词描边适配。

- 变更类型：Bug 修复（主题适配）。
- 原因：用户浅色主题截图反馈——歌曲信息阴影为纯黑叠加，深墨色文字被糊成粗黑脏边；歌词自适应描边固定纯白，贴在近白背景上呈灰白毛边不协调。
- 改动：
  1. **歌曲信息阴影深浅适配**：`playing_view.rs::draw_stage` 与 `player_bar.rs::draw_info_text` 按 `self.dark()` 区分：深色主题保留纯黑多层柔化投影；浅色主题改用主题阴影色（冷灰蓝 `Palette::shadow`）+ 更低透明度 + 更小偏移，避免文字发脏。
  2. **歌词描边主题自适应**：`ui/theme.rs::LyricVisual::resolve` 的 `resolve_stroke` 对「自适应灰度」改为深色主题白色描边、浅色主题冷墨灰（70,78,96）描边，自定义 / 彩色描边语义不变。
  3. **非当前行描边淡出**：`playing_view.rs` 非当前行 `stroke_alpha` 改为随未播透明度联动，浅色主题深描边不会比正文更抢眼。
- 验证：`cargo test`（350 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.6.0 — 2026-12-20

三十五轮｜专辑封面设置功能补全（参考 BetterLyrics）+ 多轮视觉修复。

- 变更类型：功能新增 + 视觉打磨 + Bug 修复。
- 原因：用户要求按 BetterLyrics 补全「专辑封面」设置功能，沿用现有歌词样式设置页的折叠卡片 / 摘要 / 分组恢复 / Apple 风格控件布局；随后逐轮反馈圆角不圆、示例预览多余、歌曲信息阴影与长标题滚动无效果等问题。
- 改动：
  1. **数据模型**：新增 `core/album_art.rs`，`AlbumArtConfig` 覆盖封面圆角百分比、阴影强度、列表封面圆角联动、切歌动画（无 / 淡入淡出 / 滑动）、鼠标视差及强度、淡出遮罩及起止坐标/方向、歌曲信息阴影、长标题自动滚动及速度；提供三组（封面样式 / 封面动效 / 歌曲信息）`reset_group` / `group_is_default` 与单元测试；`Config` 增加带 serde 默认值的 `album_art` 字段。
  2. **设置页**：`lyric_settings_view.rs::draw_tab_album_art` 从占位改为真实设置页，三组折叠卡片沿用 `style_group` / `style_slider` / `style_toggle` / `style_enum`，每组独立恢复，底部全局恢复联动重置 `album_art` 与切歌 / 视差过渡状态；按反馈删除顶部「示例歌曲」静态预览卡片。
  3. **封面绘制**：`ui/theme.rs` 新增 `paint_album_art`（高分段自适应圆角网格 + 1px 透明羽化、方向性透明遮罩、3D 视差、透明度）、`soft_shadow_f32`、`album_fade_factor`；修正 egui `CornerRadius` 的 u8 上限 / 多边形棱角问题；播放页 `draw_stage_cover` 接入切歌淡入淡出 / 滑动 / 鼠标视差 / 淡出遮罩 / 阴影，列表小封面按同比例联动圆角。
  4. **歌曲信息**：`player_bar.rs::draw_info_text` 与 `playing_view.rs::draw_stage` 支持「歌曲信息阴影」多层投影与「长标题自动滚动」跑马灯，覆盖播放页信息头、底部播放栏、播放页左下角三个展示位（后续按 v3.6.2 收敛阴影范围）；仅当文字实际超出可用宽度时触发滚动。
- 验证：`cargo test`（350 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。
- 工作区：v3.6.0 ~ v3.6.2 一并提交。

## v3.5.8 — 2026-12-20

三十五轮｜竖排行间距 / 排版方式语义适配 + 换行按独立行适配 + 竖排对齐四选项。

- 变更类型：Bug 修复 + 功能适配。
- 原因：用户实测反馈——竖排时「整体行间距 / 行内间距」没有适配；竖排下连续滚动的播放位置、固定行数没有按纵向列语义生效；横排自动换行后行间距不随设置适配，行距调小会遮盖续行；竖排应对齐方式自动切换为「顶部对齐 / 居中 / 底部对齐 / 上下交替」四选项（取代 v3.5.6 的置灰方案）。
- 改动：
  1. **竖排行间距语义**：整体行间距改为句与句的左右列距 `字号 × (1 + 整体行间距)`（保底 1.05×字号）；行内间距改为每个字上下的字格倍率 `字号 × (1 + 行内间距)`（下限 0.7×，默认 0.1 约为 1.1×字号，0 紧贴、2.0 约为 3×）。设置页竖排标签对应切换为「整体列间距（每句左右）」「字间距（每字上下）」。
  2. **竖排排版方式**：连续模式下「播放行垂直位置」切换为「播放行纵向位置」，控制当前歌词列在歌词区左右方向的位置（50% 居中）；固定行模式改为按纵线（列）数等分宽度，控件变为「固定列数」「播放行所在列」，分组摘要显示「固定 N 列」。
  3. **换行按独立行/列适配**：新增 `theme::wrap_lyric_rows` 按真实字形宽度均衡拆行；横排自动换行不再整段交给多行文本框，每个续行作为独立行槽占用 `line_h`（随整体行间距变化），后续歌词整体下移，行距调小不再被下一句遮盖；滚动、拖拽、点击命中、扫色进度均改为按「累计行槽 / 累计列槽」映射（复用 `line_pos_to_col` / `col_to_line_pos`）。竖排续列同理占独立列槽，列距跟随整体行间距。移除被取代的 `theme::lyric_wrapped_height` 与自动换行 2.2 倍行高硬撑。
  4. **竖排对齐方式自动切换**：`LyricVisual` / `LyricStyleConfig` 新增 `vertical_alignment`（`VerticalAlign`：顶部对齐 / 居中 / 底部对齐 / 上下交替，serde 默认 Top 兼容旧配置）；设置页对齐控件随排版方向自动切换选项，切换方向时按相对语义自动映射（左→顶部、居中→居中、右→底部、左右交替→上下交替，反向同理）；绘制层竖排支持顶部 / 居中 / 底部定位，「上下交替」按行号奇偶分别顶部 / 底部对齐；分组重置一并恢复。
- 验证：`cargo check` 零警告 + `cargo test`（347 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.5.7 — 2026-12-20

三十四轮｜竖排字号 / 字距逻辑与横排统一 + 竖排自动换行生效。

- 变更类型：Bug 修复。
- 原因：用户截图反馈——竖排短歌词字号被单独放大、字与字间隔也变了（与横排逻辑混乱）；「长歌词自动换行」在竖排下不生效。
- 改动：
  1. **字号 / 字距统一**：竖排不再按每句长度单独缩放字号，改为与横排一致使用焦点 / 非焦点字号规则；字格恢复按行内间距设定换算，不再按字形盒高额外撑大间隔。
  2. **竖排自动换行**：开启自动换行时，一列放不下的长句拆成多个竖列并向左侧续排（各列尽量均分字数），字号不压缩；关闭自动换行时仍走单列缩放适配（`vertical_lyric_fit_size`）。
  3. **跨列交互与扫色**：同一句的多列作为一个可点击整行块；扫色进度按字符区间分摊到各列跨列连续推进；平滑滚动、拖拽、当前行居中改按累计列坐标计算，新增 `line_pos_to_col` / `col_to_line_pos` 及其单元测试。
- 验证：`cargo check` 零警告 + `cargo test`（346 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.5.6 — 2026-12-20

三十三轮｜竖排顶端对齐 + 对齐控件联动 + 竖排扫色重写（对齐置灰方案后续由 v3.5.8 升级为竖排专用四选项，见 v3.5.8）。

- 变更类型：Bug 修复。
- 原因：用户实测反馈——竖排应按顶端对齐；竖排扫色不正常；竖排时对齐方式不应可用（本轮按「置灰」处理）。
- 改动：
  1. **竖排顶端对齐**：竖排每列从歌词区顶部向下排，不再垂直居中；新增 `theme::vertical_lyric_fit_size` 按整句长度适配单列字号。
  2. **对齐方式联动**：`widgets::segmented_apple_ex` 支持禁用态（置灰、不可点、悬停提示）；竖排时对齐控件置灰并提示（v3.5.8 已改为自动切换竖排四选项，不再置灰）。
  3. **竖排扫色重写**：改为两遍绘制——先画完整列未播底色（含描边），再叠加已唱整字与当前字按字内进度自上而下裁剪，避免后画底字覆盖前字扫色；字格一度按真实字形盒高放大以防重叠（v3.5.7 起间距语义回归行内间距设置）。
- 验证：`cargo check` 零警告 + `cargo test`（345 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.5.5 — 2026-12-20

三十二轮｜歌词样式设置：每个功能分组增加独立「恢复」按钮。

- 变更类型：功能新增 + UI 打磨。
- 原因：歌词样式设置页原本只能整体恢复默认配置，用户希望每个功能单独恢复默认参数，且不破坏现有分组页面结构。
- 改动：
  1. `core/lyric_style.rs` 新增 `StyleGroup` 枚举与 `LyricStyleConfig::reset_group` / `group_is_default`：只重置指定分组字段，其余分组已调参数不受影响，并补充分组重置单元测试。
  2. `lyric_settings_view.rs::style_group` 标题行在折叠箭头左侧加入「恢复」胶囊按钮（顺序：折叠箭头 → 恢复按钮 → 当前值摘要 → 标题），摘要宽度相应让位；点击恢复不触发整行折叠/展开；分组已为默认值时按钮置灰并提示「已是默认参数」，悬停可点击时提示「恢复「分组名」的默认参数」。
  3. 8 个分组全部接入：字号、字体不透明度、对齐与排版、排版方式、行间距、字体与描边、字体颜色、歌词层顺序；「字体颜色」恢复时同步清理旧的底色/扫色兼容字段（`base` 清空、`sing` 置 `auto`），避免旧色值残留覆盖默认配色；底部整体「恢复默认」保留。
- 验证：`cargo check` 零警告 + `cargo test`（344 passed / 0 failed / 3 ignored）+ `cargo build --release` 通过，release 已更新。

## v3.5.4 — 2026-12-20

三十一轮｜歌词设置面板布局与功能逐项修复（用户第三轮反馈）。

- 变更类型：Bug 修复 + UI 打磨。
- 原因：用户逐项反馈——子功能展开卡片布局不规则；字号过大显示不全；滑条长短不一且撑大窗体；「两端对齐」应为 BetterLyrics 的左右交替；竖排扫色不全且滚动方向应向右（竖排从右往左读）。
- 改动：
  1. **分组卡片连续化**：`style_group` 标题行与展开内容合并为一张卡片（展开时标题只圆上角、内容只圆下角），新增语义图标参数（8 组：Lyrics/Eye/Sort/List/Equalizer/Sparkle/Palette/Queue）；摘要先 `elided` 量宽再右对齐（上限 52% 宽），不再截断。
  2. **控件宽度统一**：滑条/字重滑条/颜色圆点标签行改定宽两栏绘制，去掉 `add_space(available)` 撑宽写法；`segmented_apple` 去掉 180px 兜底、严格按可用宽度，窄段标签字号 `fitted_size` 自适应；颜色编辑器与 `plan_group` 改同宽直接 Frame。
  3. **大字号裁切**：新增 `theme::lyric_wrapped_height` 实测折行高度，播放页行高按焦点行真实折行数预留；设置页预览块字号按可用宽度自适应（min_ratio 0.4）。
  4. **左右交替对齐**：`TextAlign::Justify` 语义改为左右交替（序列化变体名不变，配置兼容），绘制层按行号奇偶逐行左/右贴边、竖排按左；预览按交替首行（左）显示。
  5. **竖排扫色与方向**：扫色裁剪改按真实字形高（`g.size().y`）并留描边余量，字形在字格内垂直居中（原按字格高裁剪导致字底扫不到）；横排扫色裁剪补描边余量。竖排列布局翻转为旧句在右、新句从左进入（`cx = center - delta*col_w`），播放推进向右移动；拖拽改内容跟手；滑入动画回归竖直方向；可见行范围竖排按列宽横向展开。
  6. **落盘去抖**：设置窗口不再每帧 `config.save()`，样式/底色/扫色变化才打 `config_dirty_at` 脏标记，主循环停手 500ms 统一落盘；点浮层外关闭时兜底打脏。
- 验证：`cargo check` + `cargo test`（343 passed / 0 failed / 3 ignored）通过。GUI 复验留用户在播放器确认。
- 工作区：v3.5.0~v3.5.4 一并提交。

## v3.5.3 — 2026-12-20

三十轮｜回归修复：歌词整页消失。

- 变更类型：Bug 修复（紧急回归）。
- 原因：v3.5.2 竖排重构时把横排/竖排的可见性剔除合并成统一的 `cross/cross_span` 判断，但统一用了 `visible.left()/right()`（X 边界）。横排时 `cross = cy + slide_dy` 实为 Y 坐标，与 X 边界比较时恒小于左边界，导致每一行都被 `continue` 剔除——宽屏布局下歌词整页消失（用户截图：播放页只剩封面与标题，歌词区全空）。
- 改动：
  1. `playing_view.rs` 可见性剔除按坐标系拆分：竖排 `cx` 比 `visible.left()/right()`，横排 `vy=cy+slide_dy` 比 `visible.top()/bottom()`，删除原来后半段重复的 `!vertical` 判断；杜绝 X/Y 坐标混用。
- 验证：`cargo fmt` + `cargo check`（零警告）+ `cargo test`（343 passed / 0 failed / 3 ignored）+ `cargo build --release`（零警告）全部通过。修复后 release 已重启供用户复验。
- 工作区：v3.5.0 / v3.5.1 / v3.5.2 / v3.5.3 未提交。

## v3.5.2 — 2026-12-20

二十九轮｜GUI 第二轮反馈修复：扫字平滑 / 换行行距裁切 / 竖排重构 / 描边 / 设置页折叠面板。

- 变更类型：Bug 修复 + UI 重构。
- 原因：用户第二轮逐项截图反馈——自动换行显示不全、整体行距最小显示不全、没有字体大小调节、扫字一卡一卡不能逐字扫描、设置页布局丑陋过大、页内调节宽窄不一、单页信息量过小、竖排排版仍有问题、描边有差距；并给出 BetterLyrics 的折叠面板布局参照。
- 改动：
  1. **扫字平滑**：`theme.rs::paint_lyric_galley` 原来 `filled=floor(progress*total)` 整字跳变且只填半字宽，改为 `filled_f` 带小数、按「整字数 + 当前字内进度」求像素级边界，字内平滑扫色；竖排同样改为逐字按进度小数裁剪字高，消除卡顿感。
  2. **行距 / 换行裁切**：`playing_view.rs` 行高语义改为 `字号 × (1 + 整体行距)`，行距 0 时行高刚好容纳字号；自动换行时行高至少容纳两行；全局保底行高 ≥ 焦点字号，杜绝行距最小 / 折行时文字被裁。
  3. **竖排重构**：从「每行仍按垂直 line_h 堆叠、只是字竖排」改为水平列布局——每句一列沿水平方向排列、垂直居中，拖拽改横向（`lyric_drag_last_x`），命中/淡出/region 全部按列宽计算；竖排字号按可用高度适配整句，避免长句溢出被裁。
  4. **描边**：默认描边色原绑定「自适应灰度」，浅色主题解析成深墨色 → 黑边毛刺；`LyricVisual::resolve` 中描边单独解析，「自适应灰度」描边改为始终白色轮廓；描边采样从 16 点单圈改为 24 点双圈（内外各半宽），边缘连续无毛刺。
  5. **设置页折叠面板**：`style_group` 改为 BetterLyrics 式折叠行（左侧图标 + 名称 + 右侧当前值摘要 + 展开箭头，点击整行展开/收起，展开状态存 egui `data`）；8 个分组（字号 / 字体不透明度 / 对齐与排版 / 排版方式 / 行间距 / 字体与描边 / 字体颜色 / 歌词层顺序）默认收起 7 个、字号默认展开，单页信息密度大幅提升且各行宽度统一。新增「原文字号」滑块（12~72px），动态字号关闭时真正生效，解决「没有字体大小调节」。
- 验证：`cargo fmt` + `cargo test`（343 passed / 0 failed / 3 ignored）+ `cargo check` + `cargo build --release` 全部零警告通过。GUI 逐项复验留用户在播放器确认。
- 工作区：v3.5.0 / v3.5.1 / v3.5.2 未提交。

## v3.5.1 — 2026-12-20

二十八轮｜歌词样式设置 GUI 逐项验收修复 + 全页 Apple 风格重构。

- 变更类型：Bug 修复 + UI 视觉打磨。
- 原因：用户逐项实测 v3.5.0 的 16 张截图反馈——内嵌对齐开关无效果、自动换行没效果、整行间距只是放大、行间距无效、固定行混乱、当前行设置布局丑且标题不明确、字重「粗」之后无效果、描边大了有问题、字体颜色布局混乱、预设配色可删；并要求页面布局/按钮/滑块/点击弹窗全部仿 Apple。
- 改动：
  1. **无效果功能接线**：`LyricVisual` 新增 `letter_spacing` / `auto_wrap`，`theme.rs` 新增 `lyric_galley`（`TextWrapping{max_width,break_anywhere}`）与 `paint_lyric_galley`（多行扫色/描边），自动换行开启时跳过 `fitted_size` 压缩；行内间距按字号缩放 `letter_spacing*size*0.12` 接入 `extra_letter_spacing`。内嵌对齐因 LRC 无分层数据，明确禁用并标注「待接入」。
  2. **行距语义修正**：`playing_view.rs` 整体行距只改行间距——动态字号基准改用未乘行距的 `base_line_h`，`spacing` 只作用于 `line_h`；「行内间距」标题改「行内间距（字间距）」。
  3. **固定行重做**：歌词区等分为 N 槽位、播放行落到指定槽位、滚动位置锁整数行避免漂移；删除「含译文行/拼音比例/译文比例」等混乱辅助滑块，只留固定行数与播放行位置；连续模式标题改「播放行垂直位置」。
  4. **字体修复**：`fake_bold_passes` 对 8/9/10 档加假粗叠加（原 7~10 档都映射同一 Bold 字族、视觉无差异）；描边改 16 点圆周采样、半径=描边宽度/2（原 8 方向、半径=宽度导致毛刺），范围收敛到 0~6px。
  5. **颜色区重做**：`style_color_row` 统一为「标签 + 生效色圆点 + 三模式分段 + 自定义时内联展开 Apple 色板」，5 组颜色布局一致；删除「预设配色」整块（`PRESETS` 常量一并移除）；修复色板点击被同帧 RGB 滑块回写覆盖（收集 picked，命中即 return）。
  6. **Apple 风格**：`lyric_settings_view.rs` 新增 `style_group`（分组卡片）/ `style_sep`（细分隔线）/ `style_slider`（浅轨浮起滑块）/ `style_slider_named`（字重档位名）/ `apple_color_editor`（内联色板+RGB 滑块），`style_toggle` 增加 `enabled` 支持；`draw_tab_lyric_style` 整体重排为 Apple 分组布局；底部「恢复默认/完成」改 `widgets::button` 浅底样式。
- 验证：`cargo fmt` + `cargo test`（343 passed / 0 failed / 3 ignored）+ `cargo check` + `cargo build --release` 全部零警告通过。GUI 逐项复验留用户在播放器确认。
- 工作区：v3.5.0 / v3.5.1 未提交（v3.1.0~v3.3.1 为 72738aa，v3.4.0~v3.4.2 为 a048cd8）。

## v3.5.0 — 2026-12-20

二十七轮｜按 BetterLyrics 重做「歌词样式设置」全部功能。

- 变更类型：数据模型 + 渲染接线 + 设置 UI 重建。
- 原因：用户要求把「歌词样式设置」子卡片按 BetterLyrics `LyricsStyleSettings`（约 40 字段）真实重做。经确认：拼音 / 译文照做 UI 但标注「待接入」（LRC 无分层）；横排 / 竖排、连续 / 固定行、11 档字重、CJK / 西文字体分离全做并保留拖拽交互；配色融合（保留自动配色与预设，补齐 5 组颜色 × 3 模式）。
- 改动：
  1. 新增 `core/lyric_style.rs`：`LyricStyleConfig`（40 字段，serde 全默认值，兼容旧配置）+ 5 组枚举（对齐 / 方向 / 布局 / 字重 11 档 / 颜色模式 / 层类型）。
  2. `theme.rs` 新增 `LyricVisual::resolve` 统一解析颜色三模式、字号、字重、透明度、对齐、行距、布局，作为播放页绘制的唯一数据源；保留旧 `LyricStyle` 兼容。
  3. `theme.rs` 新增 `draw_lyric_line`：支持 11 档字重、描边、对齐、横排 / 竖排、逐字扫色、景深虚化；`fonts.rs` 注册细体族（系统雅黑 Light）+ `font_for_weight` 三档映射。
  4. `playing_view.rs` 播放页改用 `LyricVisual`，行高接入行距倍率、当前行位置百分比、固定行槽位，透明度接入已播 / 未播档位，拖拽 / 点击跳播 / 右键菜单交互全部保留。
  5. `lyric_settings_view.rs` 歌词样式卡片重建为真实控件：字号 / 透明度 / 对齐 / 方向 / 布局 / 行距 / 字重 / 描边 / 5 组颜色、层顺序、预设配色（融合旧字段）；拼音 / 译文相关项标注「待接入」。
  6. `segmented_apple` 增加 `id_salt` 参数（多实例同帧不冲突），7 处调用点同步。
- 验证：cargo test 343 passed / 0 failed / 3 ignored（新增 3 个数据模型测试）；check --all-targets 与 build --release 零警告。

## v3.4.2 — 2026-12-20

二十六轮｜修复关闭按钮偏移 + Apple 分段控件统一五页面。

- 变更类型：UI 样式统一 + bug 修复。
- 原因：用户反馈「播放页/歌词设置」浮层的关闭按钮位置偏左（红框标出），并表示喜欢该页的 Apple 风格，要求统一到曲目匹配、音效/均衡器、听歌统计、全局设置。
- 改动：
  1. 修复 `lyric_settings_view.rs` 标题行 `add_space(available_width - 88)` 导致关闭按钮左边多留 60px 的偏移，改为 `- 28`（与其他浮层一致），按钮贴回右上角。
  2. `widgets.rs` 新增公共 `segmented_apple`（浅灰轨道 + 选中段浮起白底/高亮底 + 单行居中文字，明暗自适应），统一各页切换控件，避免重复实现。
  3. 五个页面切换控件全部替换为该公共实现：播放页/歌词设置、音效/均衡器双 Tab、在线匹配来源、全局设置 8 分类、听歌统计 5 维度。原先用 `widgets::button`（Primary/Ghost）或自绘 accent 淡底，现统一为分段控件。
- 验证：340 passed / 0 failed / 3 ignored；check --all-targets 与 build --release 零警告。

## v3.4.1 — 2026-12-20

二十五轮｜按钮浅底色统一（仿 Apple）+ 子卡片导航重做。

- 变更类型：UI 视觉打磨。
- 原因：用户反馈顶部五个子卡片按钮里的「设置」二字多余、页名未居中、按钮缺少浅底色看不出是按钮，要求仿 Apple 风格美化，并检查在线匹配 / 全局设置等其他页面的按钮，注意明暗两套外观。
- 改动：
  1. `theme.rs` 新增 `button_fill` / `button_fill_hover` / `button_fill_active`：从 `Palette` 派生的按钮浅底色（浅色为卡片与激活态之间的中间灰、深色为稍亮的深灰），明暗主题自动适配，取 `card`→`card_active` 中间值避免与分段选中色撞色。
  2. 全局 `visuals.widgets.inactive/hovered/active` 的 `weak_bg_fill` 切到新底色（egui 0.38 原生按钮走该字段），`bg_fill` 保持原值供 checkbox / slider 使用——所有原生 `ui.button`（在线匹配「重试当前源 / 取消」等）自动获得浅底。
  3. `widgets::button` 的 Secondary / Ghost 改用新底色（Ghost 从"仅 hover 显底"改为常驻浅底 + hover 加深），文字色统一为 `p.text`；Primary 强调色实心不变。
  4. `lyric_settings_view.rs` 顶部五个子卡片去掉「设置」二字（TABS 改短名），重做为仿 Apple 分段控件：浅灰轨道容器 + 选中段浮起白底/高亮底 + 单行居中文字，去掉一道分隔线改善留白。
- 验证：340 passed / 0 failed / 3 ignored；check --all-targets 与 build --release 零警告。

## v3.4.0 — 2026-12-20

二十四轮｜播放页/歌词设置框架：五子卡片分区。

- 变更类型：UI 框架改造（按 BetterLyrics 歌词窗口管理分区规划）。
- 原因：用户要求把播放页右键的「歌词样式」设置改名为「播放页/歌词设置」，内部增加五个子卡片（专辑封面 / 歌词样式 / 歌词效果 / 叠层 / 视觉风格），原配色移入「歌词样式」，旧排版的字号 / 加粗 / 虚化撤掉重做，按 BetterLyrics 效果先搭框架。
- 改动：
  1. 右键菜单项「歌词样式设置」→「播放页/歌词设置」（设置页「歌词」卡片按钮同步改名）；`MusicApp` 新增 `lyric_settings_tab` 记录当前子卡片，默认选中「歌词样式」。
  2. `lyric_settings_view.rs` 重写：窗口加宽到 560，顶部五张可切换子卡片（选中高亮 + 描边），内容区按选中项渲染；底部恢复默认 / 完成保留。
  3. 「歌词样式」卡片：配色（底色 / 扫色 / 调色盘 / 预设）迁入并真实生效，预览固定字号；旧字号 / 加粗 / 虚化控件撤除，config 字段保留兼容（绘制层继续读，原样回写不改动）。
  4. 其余四卡片按 `BETTERLYRICS-WINDOW-SETTINGS-FEASIBILITY.md` 的对应分区列出规划骨架（分组标题 + 条目 + "规划中"标注），不放可交互的假开关，不新增落盘配置。
  5. `depth_blur_style` 因设置窗口撤掉虚化预览而失去生产调用方，加 `#[allow(dead_code)]` 保留给重做中的景深效果。
- 说明：本轮只搭框架 + 迁移已生效的配色；四张新卡片的设置项尚未接入渲染，属规划预览。窗口圆角经诊断确认 DWM 已生效（Win11 预设半径约 8px，不可精确到自定义值），用户接受现状不做自绘。
- 验证：`cargo fmt` + `cargo test`（340 passed / 0 failed / 3 ignored）+ `cargo check --all-targets` 零警告；`cargo build --release` 零警告。

## v3.3.1 — 2026-12-20

二十三轮｜全局圆角统一到 16px。

- 变更类型：视觉规范统一。
- 原因：用户反馈卡片、播放栏、预选框、软件窗口等圆角弧度各自为政（卡片 14 / 播放栏 18 / 控件 10 / 小标签 8 / 搜索框 13 / 窗口 14），视觉语言不一致，要求统一弧度。
- 改动：
  1. `theme.rs` 新增权威常量 `RADIUS = 16.0`，`RADIUS_CARD` / `RADIUS_CTRL` / `RADIUS_SM` / `RADIUS_BAR` 全部改为它的别名——所有引用语义常量的地方（全应用卡片、播放栏、预选框、菜单、控件底色）一次切到 16，无需逐处改。
  2. `theme.rs` 的 `window_corner_radius` / `menu_corner_radius` 与 `WidgetVisuals`（原硬编码 8）统一引用 `RADIUS`；`widgets.rs` 的通用按钮、分段控件、卡片容器（原 8 / 9 / 7 / 12）与 `titlebar.rs` 的按钮 hover 底色（原 6 / 8 / 7）全部改为 `theme::RADIUS`。
  3. `wnd.rs` 系统 DWM 圆角保持 `DWMWCP_ROUNDLARGE` 预设（Win11 只能取预设档，无法精确到像素，大圆角档最接近 16px），更新注释说明与全局统一圆角对齐。
- 保持不动：`draw_cover` 的封面缩略图圆角（6/7/8/10 及播放页动态放大动画）属内容图片层、按尺寸自适应，其 hover 遮罩与封面逐一配对；进度条/细线胶囊（2/3/5px）、开关胶囊（10.5）、圆形播放按钮与品牌标记、全屏遮罩（0）均为语义形状，不参与统一。
- 验证：`cargo fmt` + `cargo test`（340 passed / 0 failed / 3 ignored）+ `cargo check --all-targets` + `cargo build --release` 零警告。GUI 肉眼验收留用户在播放器确认。

## v3.3.0 — 2026-12-20

二十二轮｜音效系统三批修复：全局响度、两个空间 DSP bug、四个音色预设。

- 变更类型：Bug 修复 + 音色调校。
- 原因：用户全量试听七个音效后反馈——所有音效音量变小、部分预设时大时小；全景环绕左耳比右耳响、现场律动无临场感、超重低音下潜不足、清澈人声鼓声突出、外放环绕立体声不明显、虚拟音乐厅时大时小。用户确认调整方向后授权全权实施，明确不做「低频强度/下潜」可调 UI 参数（不扩展 FxParams）。
- 改动：
  1. **批次一 · 全局响度**：`dsp.rs` 的 AGC 目标 -16→-13dBFS、增益范围 ±6→-6/+3dB、检测窗 300→1000ms；Limiter 的 desired 改由峰值包络驱动（快 attack / 300ms release）并保留瞬时峰值硬天花板兜底，消除跟鼓点呼吸。`FxControl` / `DspSnapshot` 新增 `agc_enabled`，设置页「自动增益补偿」开关首次真正接入音效链（此前只写旧链、新链不读）；`FxProcessor` / `EqProcessor` 的 configure 接收该开关。
  2. **批次二 · 两个 DSP bug**：全景环绕的交叉延迟从「只有一条线且只作用于右声道」改为左右各一条、互质延迟（8ms/7ms）对称去相关，消除右耳 62.5Hz 反相相消导致的低频衰减；虚拟音乐厅的预延迟从单条（左右读到同一左声道样本）改为左右各一条，`ReverbTail.feedback` 从单值改为 `[f32;4]` 按 comb 分别计算，统一 RT60。
  3. **批次三 · 四个音色预设**：现场律动加 3 tap 早期反射 + RT60 0.4s 短混响、100Hz 宽低架改 70Hz 峰值 + 40Hz 高通；超重低音 HP25→32、80Hz 低架 +6→+3dB、新增 55Hz +4dB 峰值与 60~120Hz 带限谐波（mix 0.12）补下潜；清澈人声 HP120→80 保男声厚度、新增 200Hz -3dB 宽峰压居中鼓声；外放环绕交叉混合 0.22→0.55 + 2 tap 早期反射。
- 验证：`cargo test` 340 passed / 0 failed / 3 ignored；`cargo check --all-targets`、`cargo build --release` 零警告。专项指标：超重低音 100Hz 提升 5.79dB、环绕相关性 1.000→0.609、清澈人声 1-4kHz 占比 +139.2%、音乐厅混响高频衰减（早期 0.3449→后期 0.1237）、七预设 AGC 响度跨度 2.40dB（≤3dB）。
- 说明：新增「静音后响音不被 AGC 冲高」测试的响度对齐基准改用接近真实母带的粉噪电平，信号时长 4 秒待 AGC 收敛；AGC 下限放宽到 -6dB 以压住空间类预设的能量抬升。未做 GUI 肉眼试听验收。

## v3.2.1 — 2026-12-19

二十一轮续｜消除 `data/artwork` 双写残留：在线匹配写入统一到新布局。

- 变更类型：Bug 修复（缓存双写）。
- 原因：用户发现 `data/artwork/<哈希>/` 与 `data/cache/artwork/<曲目>/` 同时存在且都在更新。诊断：v3.2.0 只把读取侧切到新布局，写入侧仍双写——`app/matching.rs` 的封面 / 歌词先调 `artifacts::write_cover` / `write_lyrics_with_meta` 写历史 `data/artwork/<哈希>/`，再调 `cache_store::put_*` 写新布局；历史目录对读取已无价值，纯冗余。
- 改动：
  1. `core/cache_store.rs`：`put_artwork` 改为只写新布局并返回 `Result<PathBuf,_>`；新增 `put_lyrics_source`（原文 + 解析轴只写 `lyrics/<曲目>/`，带自有文件头）、`has_cached_lyrics` / `has_cached_artwork`（新布局命中判定）、`remove_track`（删除曲目时清理新布局并移出 catalog）。
  2. `app/matching.rs`：4 处封面写入、2 处歌词写入全部去掉 `artifacts::write_*` 历史调用，只走 `cache_store`；`is_already_matched` 增加新布局命中判定。
  3. `app/mod.rs`：删除音频时同时清 `cache_store::remove_track`，避免新布局孤儿目录。
  4. `media/artifacts.rs`：`write_cover` 标 `#[allow(dead_code)]`，保留仅供旧路径兼容与测试。
- 验证：`cargo test` 340 passed / 0 failed / 3 ignored（新增「原文只落新布局」单测）；`cargo check --all-targets`、`cargo build --release` 零警告。
- 说明：旧 `data/artwork/<哈希>/` 目录不再被写入，用户按原计划手动删除整个 `data/artwork` 即可；读取侧仍保留历史路径兼容，删掉不影响新布局命中。

## v3.2.0 — 2026-12-19

二十一轮续｜缓存体系全量重构：功能优先目录 + 按曲目分文件 + 派生快照一功能一文件 + 统一缓存服务层。

- 变更类型：落盘架构重构 + 清理分类重做 + 数据格式升级。
- 原因：用户决定跳过旧哈希目录物理迁移与 `library.toml` 拆分（改由手动删目录重置应用），其余 P0/P1 全部实施；缓存清理分类必须按即将完成的新缓存管理重做。
- 改动：
  1. **功能优先目录**（`core/cache_layout.rs` 新增）：`<缓存根>/info|lyrics|artwork|search|recom|ranking|stats/<曲目>/`，文件名按类型后缀；`catalog.json` 保存可读名 ↔ 曲目路径；同名冲突才追加短哈希；写 `CACHE-MANIFEST.md`。`source.md5` 去重基准移到资料区 `data/index/`。
  2. **匹配记忆方案 B**（`net/online/cache.rs`）：全局 `match_cache.toml` 改为按曲目 `info/<曲目>/match-hits.json` + `mapping.json`，旧文件只读兼容；每次只写当前曲目文件。
  3. **派生快照拆分**（`core/cache.rs` + `app/mod.rs` + `app/stats_view.rs`）：推荐四卡一卡一文件；热度拆 `ranking/taste.json` + `ranked.json` + 每曲 `factors.json`；统计拆 `stats/overview|songs|artists|albums|playlists.json`；均带自然日 + 曲库指纹失效，消除双重落盘。
  4. **统一缓存服务层**（`core/cache_store.rs` 新增）：`get_lyrics` / `put_lyrics` / `get_info` / `put_info` / `get_artwork` / `get_match_memory` / `get_factors` / `get_ranking` / `get_stats` / `get_recommend` 统一「内存 → 新缓存 → 历史路径 → 在线」链路；曲库扫描、匹配应用、统计页、推荐页均已接入。
  5. **歌词文件头**（`media/artifacts.rs`）：缓存原件写 `[re:韵律Music]` / `[ve:RustMusicPlayer 0.9.0]` / `[by:仓库]` / `[length:]`，不写回用户曲库；删除 `favorites.txt` 迁移代码。
  6. **清理分类重做**（`core/cache.rs` + `settings_view.rs`）：从老 7 类（含过期最近播放 / 无效数据）改为与新目录一一对应的 8 类，明细行显示对应文件夹；清理只动可重建缓存，不再删用户资料。
- 验证：`cargo test` 339 passed / 0 failed / 3 ignored；`cargo check --all-targets`、`cargo build --release` 零警告。
- 未做（用户明确跳过）：旧哈希 artwork 目录物理迁移与 `library.toml` 的 history/plays 拆分；P2（GUI 截图验收、旧三项动态验收、旧文档状态同步）按用户指示不做。

## v3.1.0 — 2026-12-19

二十一轮｜逐字扫色改用 BetterLyrics 直接均分算法 + 缓存清理页卡顿修复 + 派生缓存"一股脑乱塞"拆分（第一批）。

- 变更类型：核心算法替换 + UI 性能修复 + 缓存数据结构调整。
- 原因：用户要求① 学 BetterLyrics 的扫色方法（其逐字 LRC 存储格式我们已一致，差异在算法）；② 对落盘缓存"一股脑乱塞"的地方立即改；③ 缓存清理页点开卡顿、CPU 飙升、帧数低，要求缓存明细"进入算一次落盘、刷新重算、关闭销毁"。诊断：`section_cache` 是 egui 立即模式渲染函数，每帧（60fps）都递归跑 `scan_disk`+`scan_derived`+`derived_bytes` 三轮磁盘扫描。
- 改动：
  1. **扫色算法替换**（`core/lyrics.rs`）：删除 `CharRun`/`char_runs`/`run_at`/`previous_word_span` 末字收敛启发式，改为 BetterLyrics 的"字符区间=[char_times[i], char_times[i+1])，共享时间戳音节内均分、忠实时间戳不收敛"；`word_progress` 按已完成字符+当前字进度成正比；`word_span` 保留为区间探针。更新 6 个收敛测试为"忠实时间戳/字内均分"断言。风险（历史末字吞停顿问题可能复现）已记入方案 §1.4。
  2. **缓存页卡顿修复**（`core/cache.rs` + `settings_view.rs` + `mod.rs`）：新增可序列化 `CacheDetailSnapshot`（一次扫描结果 + 时间戳），落盘到 `data/cache-detail.json`；进入缓存页首帧计算一次并存内存，停留期间只读内存零扫盘；加"刷新明细"按钮按用户触发重算；离开 tab / 离开设置页时销毁内存快照 + 删临时文件；超过 5 分钟的残留快照（异常退出）自动失效重算。清理后立即重算明细。
  3. **派生缓存一股脑拆分（第一批）**：`sorts` 从"仅内存 + 只有音乐库写 config.sort"改为全集合落盘 `config.sorts`（BTreeMap，兼容旧 `config.sort`）；`recommend_cache` 从 `library.toml` 迁出（`#[serde(skip)]`，消除与 `cache/recommend.json` 的双重落盘），启动时整体从派生快照恢复，不再用内存空值覆盖 most_played。
- 验证：`cargo test` 332 passed / 0 failed / 3 ignored（新增 cache 快照 2 测试、扫色测试改写、config sorts 往返）；`cargo check --all-targets`、`cargo build --release` 零警告。
- 待办（方案 §2.11/§2.10，需用户拍板后单独做）：60+ 哈希 artwork 目录迁移到可读功能目录（info/lyrics/artwork/search + recom/ranking/stats 分文件）+ catalog.json 索引；`library.toml` 写放大处理（history/plays 是否按曲目拆分）。GUI 截图验收未做。

## v3.0.11 — 2026-12-19

二十轮｜在线匹配精简（去纯音乐 / 清除记忆）+ 普通歌词可预览（网易云 / iTunes）。

- 变更类型：功能裁剪 + 歌词预览行为修正。
- 原因：用户反馈在线匹配窗口里的「纯音乐」「清除记忆」两个按钮没用，要求关闭；并反馈看不到网易云和苹果（iTunes）的歌词，认为「没有逐字就应该显示普通歌词」。诊断：① `search_info` 只给 `accepted` 高置信度候选拉歌词，而网易云榜首常是翻唱 / 标注版（如「晴天 (原唱 周杰伦) RyaVocal」）评分不达标，被整条跳过 → 预览全无歌词；② iTunes 的 `provides_lyrics()` 为 false、`lyrics()` 直接返回 `Ok(None)`，根本没有歌词来源。自动匹配 `run_match` 的「逐字优先、无逐字用普通兜底」逻辑本身正确，未改动。
- 改动：
  1. **删除纯音乐 / 清除记忆**：`match_view.rs` 去掉两个按钮、状态变量与事件处理；`matching.rs` 删除 `mark_match_pure_music` / `forget_match_mapping`；`online/mod.rs` 删除对应包装函数；cache 层保留底层能力与历史纯音乐标记兼容（`#[allow(dead_code)]`）；设置页文案去掉相关提示。
  2. **低分候选也预览歌词**：`search_info` 去掉 `accepted` 门槛，按匹配度顺序逐条尝试拉歌词，取到 2 条即停（控制风控）；逐字仍标 `word_lyric`，普通 LRC 一样写入 `text` 供预览。
  3. **iTunes 歌词兜底**：`RealProviders::lyrics` 的 iTunes 分支改为用候选标题 / 歌手经 lrclib 拉普通歌词；`Source::provides_lyrics()` 纳入 iTunes。实测 lrclib 按「晴天 / 周杰伦」返回带行级时间戳的歌词（无逐字标签，正确归类为普通 LRC）。
  4. 新增回归测试 `search_info_previews_lyrics_even_for_low_score_candidates`。
- 验证：`cargo test` 330 passed / 0 failed / 3 ignored；`cargo check --all-targets` 与 `cargo build --release` 零警告。GUI 截图验收未做（需用户肉眼确认）。

## v3.0.10 — 2026-12-19

十九轮｜匹配窗口信息与歌词合并为一次搜索（去掉双标签，歌词随候选一起返回并显示在封面下方）。

- 变更类型：交互流程合并 + 数据结构简化 + 缓存目录收敛。
- 原因：用户反馈在线匹配没必要把「获取歌词」和「获取歌曲信息」分开，应统一为获取歌曲信息；曲目信息候选预览图下方有空位可放歌词正文，还能省掉再单独搜索一遍歌词的请求。
- 改动：
  1. **一次搜索带歌词**：`TrackInfo` 增加 `text`/`word_lyric`；`search_info` 搜到候选后复用同一候选顺带拉歌词（高置信度前 3 条、取到 2 条即停，控制风控），不再单独发歌词搜索请求；`MatchItem::from_info` 带上歌词；歌词类型仍区分逐字 / 普通 / 无。
  2. **匹配窗口去双标签**：删除「曲目信息 / 歌词」标签与 `tab` 维度（cache/pending/searched 的 key 从 `(tab, source)` 收敛为 `source`），来源统一为 `Source::ALL`；预览区封面下始终显示歌词类型与歌词正文；「应用所选」一次写入信息 + 封面 + 歌词，并同时记忆映射与歌词缓存。
  3. **落盘缓存收敛**：`search_cache` 去掉 `info`/`lyric` 分类目录，改为每首歌一个文件夹、按来源分目录存候选（含歌词），重新搜索仍只清当前来源。
  4. 保留独立 `search_lyrics` 能力（诊断测试在用）并标注 `#[allow(dead_code)]`；自动匹配逐字优先逻辑不变。
- 验证：`cargo test` 通过（含新增回归测试 `search_info_brings_lyrics_without_second_search`：一次搜索、歌词随候选返回、取 2 条即停、逐字识别）；`cargo check --all-targets` 与 `cargo build --release` 零警告。

## v3.0.9 — 2026-12-19

十八轮｜逐字扫色根因修复（QQ 风控 + 逐字优先选源）+ 搜索结果按源落盘缓存 + 取消写入歌曲文件。

- 变更类型：网络请求修复 + 逐字选源策略 + 缓存架构改造 + 需求行为调整。
- 原因：用户发来 QQ 音乐 BetterLyrics 导出的增强 LRC 样本（每字带 `<mm:ss.mmm>`），反馈逐字扫色一直不生效 / 效果差，且 QQ 音乐「第一次点没反应、显示风控，多点两次又能刷出来」；并要求：① 检查我们实际获取的歌词是不是逐字格式，若不是就修；② 学习 BetterLyrics 的逐字获取方法；③ 获取歌词 / 封面 / 歌曲信息后不再写进歌曲文件，改为纯本地缓存；④ 每次搜索按源分别缓存，一首歌一个文件夹、不同源分目录存歌词与歌曲信息，只有点「重新搜索」才刷新落盘。
- 诊断结论（实测《不凡2024 - 王铮亮》，ignored 诊断测试 `qq_live_probe`）：解密算法本身正常——酷狗 KRC 解密后逐字 44/44 行、与用户样本几乎一致，QQ QRC 3DES 解密后也逐字 44/44 行。真正根因有两层：
  1. **自动匹配歌词源顺序里网易云排第一**，网易云只返回普通 LRC（逐字 0 行），一旦命中就 `break`，不再试酷狗 / QQ 的逐字版本；
  2. **缓存校验只酷狗 / QQ 校验逐字**，网易云普通 LRC 被判「可用」永久复用，第一次拿错就一直错。
  另：QQ 搜索单独调用时 `comm` 同时送 `ct=11` 与 `cv=1003006`——BetterLyrics 上游注释明确「ct=11 与 cv 同发会得到空结果」，这正是首次搜索风控 / 空结果的根因。
- 修复：
  1. **QQ 风控**：`mobile_body` 对齐 BetterLyrics / Lyricify-Lyrics-Helper 匿名调用格式——`comm` 只带 `ct=11` + 协议版本 `v=20080508` + tmeLoginType/Method，**去掉 cv**；请求节点改完整别名 `music.search.SearchCgiService.DoSearchForQQMusicMobile`；补齐官方参数（searchid / nqc_flag / sin / ein / cat / grp 等）；headers 改 `application/x-www-form-urlencoded` + `Referer: c.y.qq.com`。实测 QQ 源搜索正常返回逐字歌词、不再触发 2001。
  2. **逐字优先选源**：`Source::LYRIC_ALL` 改为酷狗、QQ 排在网易云前面；歌词缓存命中与联网搜索都改为「逐字优先」——带 `<mm:ss.mmm>` 的歌词立即采用并停止跨源搜索，普通 LRC 只记为 `plain_fallback`，所有源都没有逐字时才兜底使用。删除旧的 `cached_lyric_is_usable`。
  3. **搜索结果按源落盘**：新增 `media::search_cache`（`data/artwork/<曲目key>/search/{info,lyric}/<source_id>/items.json`），每首歌一个文件夹、按标签与来源分目录。点源搜索成功后（含空结果）立即落盘；切源 / 关窗重开 / 切回都按「内存 → 落盘 → 联网」逐级回退，落盘命中即不联网；只有点「重试当前源 / 重新搜索」才清该源落盘缓存并重新联网刷新。
  4. **取消写入歌曲文件**：`write_lyrics` / `write_cover` 改为一律写应用内 `data/artwork/<key>/`，不再往曲库目录写同名 `.lrc` / `<stem>.cover.jpg`；移除匹配应用后的内嵌标签链路（`spawn_embed` / `poll_embed_apply` / `embed_rx/tx` / `EmbedApplyDone` 全部删除）。读取侧仍兼容历史遗留的内嵌与同名 sidecar，只是不再新增写入。
- 验证：`cargo test` 328 passed / 0 failed / 3 ignored；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉/交互项留待用户肉眼确认。

## v3.0.8 — 2026-12-19

十七轮｜封面取色落盘 + 切页淡入修复 + 大家都在听播放图标统一 + 列表列名改「歌曲」。

- 变更类型：缓存落盘增强 + 转场动画修复 + 列表项图标统一 + 文案调整。
- 原因：用户反馈：① 猜你想听大卡切页回来仍会闪一下，主张取色 / 推荐缓存都应落盘、不要每次在内存里重算；② 大家都在听的喜欢 / 更多按钮只在鼠标触碰该行时显示、移开即隐藏，收没收藏都不常驻；③ 该区播放图标要用歌单那种（点击会随播放状态切换），不要用今日推荐那种彩色圆底 Play；④ 所有列表列名「标题」应叫「歌曲」。
- 说明：推荐结果（每日 / 新歌 / 大家都在听）此前**已落盘**（`library.toml` 的 `recommend_cache` + 派生 `recommend.json` 快照双写，同日直接复用、跨天 / 手动刷新才重算）。真正只在内存里反复重算的是**封面取色**，以及每次切页重播的 `view_fade` 淡入——这两处才是闪的直接来源，本轮一并修掉。
- 修复：
  1. 封面取色落盘：新增 `cache::cover_color_path`（`<root>/cover_colors/<key>.json`）+ `CoverColorSnapshot`（RGBA 数组中转，绕过 Color32 无 serde）。`colors_for` 改三级命中「内存 → 落盘快照 → 字节重算」，重算后立即写盘；`invalidate` 换封面时同步删除取色快照。新增落盘往返无损回归测试。
  2. 切页淡入修复：`MusicApp` 加 `view_fade_started` 标志，`view_fade` 只在首次启动时淡入一次，之后切页保持不透明，消除「切回来闪一下」。
  3. 按钮仅触碰显示：`show_actions = row_hovered`（纯几何命中），去掉 `|| is_fav`——只要鼠标没碰到该行，不管收没收藏，喜欢 / 更多都不显示；鼠标碰到按钮所在子控件时几何命中仍成立，按钮保持可见可点（不会重现 v3.0.7 修复的「碰到就隐藏点不到」）。
  4. 播放图标统一：大家都在听封面改为与歌单列表一致——hover / 当前曲叠深色半透明罩 + 白色 Play/Pause（按 `is_current && playing()` 切换），点击当前曲切播放 / 暂停、其它曲整份入队；去掉今日推荐式彩色圆底 Play。封面 hover 判定一并改几何命中 `rect_contains_pointer`。
  5. 列名：`SortKey::label()` 的「标题」改为「歌曲」（排序 key 仍是 title、配置不变），曲库 / 详情 / 推荐 / 统计等共用该标签的列表统一生效。
- 验证：`cargo test` 326 passed / 0 failed / 2 ignored（含新增落盘往返测试）；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉/交互项留待用户肉眼确认。

## v3.0.7 — 2026-12-19

十六轮｜占位封面圆角统一 + 大家都在听按钮可点 + 整行双击播放 + 猜你想听大卡切页闪色修复。

- 变更类型：全局封面绘制修复 + 列表项交互 bug 修复 + 取色算法确定性修复。
- 原因：用户实测反馈四项：① 无匹配专辑图的占位封面在搜索页 / 播放页 / 所有列表里都显示为正方形，与有封面的圆角不统一；② 大家都在听的喜欢 / 更多按钮只有触碰才出现，且鼠标一移到按钮上整行 hover 变 false、按钮随即隐藏导致点不到；③ 歌曲范围（封面到更多按钮）应整行双击即播；④ 猜你想听大卡切换页面再切回会闪一下。
- 修复：
  1. 占位封面圆角：`draw_cover` 的无封面分支原本先画圆角底、再用 `vertical_gradient` 直角网格铺满盖掉圆角。新增 `theme::vertical_gradient_rounded`（顶点色贴合圆角轮廓），统一改用它；所有经 `draw_cover` 的视图（搜索 / 播放 / 列表 / 首页 / 队列 / 导航）一次覆盖。
  2. 按钮可点：`show_actions` 由 `row_response.hovered()` 改为几何命中 `ui.rect_contains_pointer(cell)`。egui 中鼠标落在子交互控件（收藏 / 更多 / 封面）上时只有子控件算 hovered、整行被排除，原先一移到按钮上按钮就隐藏、点不到。已收藏的喜欢按钮仍常显。
  3. 整行双击播放：行 interact 从 `Sense::hover()` 改为 `Sense::click()`，新增 `row_response.double_clicked()` 触发整份入队；封面单击已播，双击时排除封面避免重复入队；右键菜单照旧。
  4. 大卡切页闪色：`dominant_colors` 用 `HashMap` 迭代顺序收集同分桶，仅按得分排序；切页导致取色缓存淘汰后重算，同分桶次序漂移会令主色跳变。给排序加颜色次级键（`color_key`）保证确定性，并新增「同一张图反复取色稳定」回归测试。
- 验证：`cargo test` 325 passed / 0 failed / 2 ignored；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉/交互项留待用户肉眼确认。

## v3.0.6 — 2026-12-19

十五轮｜大家都在听条目交互 + 三卡片悬停特效 + 独立搜索页交互与列布局。

- 变更类型：列表项交互重做 + 悬停特效清理 + 右键菜单复用 + 列布局收紧。
- 原因：用户对照 QQ 音乐截图反馈：① 大家都在听条目该像 QQ 音乐——悬停封面灰影+播放按钮、仅封面可播、歌手名可跳详情、悬停显示收藏/更多、更多复用右键菜单、右键有菜单但上方卡片无；② 猜你想听悬停闪一下、每日/新歌推荐悬停红描边与进入提示都不要；③ 独立搜索页不要序号、播放按钮移到封面、整行双击才播、列间距过宽。
- 修复：
  1. 右键菜单抽成 `TrackMenuAction` 枚举 + `track_menu_items`（只读绘制）/ `apply_track_menu_action`（统一执行）/ `show_track_context_menu`（右键包装），列表行、首页、搜索页共用同一套菜单。
  2. 更多按钮走 `track_more_menu` 浮层 Area（`draw_track_more_menu`），点外部关闭，复用同一菜单项。
  3. 大家都在听：行本体不响应左键；封面 hover 灰影+播放按钮、点击整份入队；歌手名可点跳详情；收藏（hover 或已收藏常显）/更多（hover 显示）按钮；右键弹菜单。
  4. 三卡片：猜你想听去掉整卡白色悬停覆盖（消除闪烁）；每日/新歌推荐去掉悬停强调色描边与「进入…」hover 提示。
  5. 搜索页：去掉序号列、封面顶到左侧；封面 hover 灰影+播放按钮单击播放，整行双击才播且排除封面；歌名/歌手/专辑/时长收紧、专辑和时长左移不再铺满宽度。
- 验证：`cargo test` 324 passed / 0 failed / 2 ignored；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉/交互项留待用户肉眼确认。

## v3.0.5 — 2026-12-19

十四轮｜详情页播放全部 + 列表页工具按钮/时长汇总收敛 + 播放模式提示与去色 + 音效按钮状态化。

- 变更类型：播放队列 bug 修复 + UI 元素显隐收敛 + 提示/配色统一 + 音效开关语义调整。
- 原因：用户实测反馈五项：① 歌手 / 专辑详情页「播放全部」只入队一首、播完即停；② 最近播放 / 我的喜欢 / 自建歌单不该显示导入音乐 / 打开文件夹 / 重新扫描曲库；③ 各列表页副标题不该显示"多少分钟"总时长；④ 切播放模式只有随机有提示且文案冗长、模式图标还会变色；⑤ 播放栏音效按钮命名/状态不清，均衡器一切过去就默认启动。
- 修复：
  1. 详情页「播放全部」：原走 `build_queue`，而详情页 `collection = All` 会触发单曲分支，只注入一首。改走 `play_indices_all` 整份列表入队，播完可续播。
  2. 工具按钮：曲库管理三件套（文件夹 / 导入 / 重扫）加 `collection == All && detail.is_none()` 守卫，只在音乐库页出现；列表/卡片视图切换保留。
  3. 时长汇总：乐库 / 详情 / 设置页副标题从「X 首 · Y 分钟」改为只显示「X 首」；移除随之无用的 `human_duration`。
  4. 播放模式：`cycle_mode` / `set_mode` 统一提示「播放模式：X」；播放栏模式图标固定 `text_muted`，不再随模式点亮。
  5. 音效按钮：tooltip「均衡器」→「音效」，图标右下角加 Off/On 角标（`dsp_mode != Off` 判定），开启点亮 accent；`set_eq_tab` 只切面板不再自动启动任何一侧，默认关闭，需用户点预设 / 启用开关才生效。
- 验证：`cargo test` 324 passed / 0 failed / 2 ignored；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉项留待用户肉眼确认。

## v3.0.4 — 2026-12-19

十三轮｜推荐子页返回按钮清理 + 局部搜索退格清空 + 首页卡片圆角/播放按钮/队列语义。

- 变更类型：导航清理 + 交互 bug 修复 + 视觉样式修复 + 播放队列语义调整。
- 原因：用户实测反馈三项：① 猜你想听 / 每日推荐 / 新歌推荐的子页面里还留着「‹ 返回」，与全局前进/后退重复；② 最近播放 / 我的喜欢 / 乐库 / 自建歌单的局部搜索框，点叉能恢复全列表但用退格清空无效，且搜索框过长；③ 首页每日推荐 / 新歌推荐卡片下方圆角被底部色带盖住、播放按钮悬停闪烁，大家都在听歌名歌手字号偏小，点歌只插播单曲而非整份替换队列。
- 修复：
  1. 推荐子页：`recommend_view.rs` 删除页内返回按钮，同时移除随之失效的 `recommend_from` 字段与 `close_recommend()`；返回统一走标题栏全局前进/后退。
  2. 局部搜索：根因是 `std::mem::take(&mut self.search)` 后拿已清空的 `self.search` 比较，退格清空时 `changed=false` 不重建列表。改为 take 前保存 `previous` 再比较；搜索框宽度上限 360px，提示文字去掉已不参与筛选的「歌词」。
  3. 首页卡片：底部色带改用 `CornerRadius { nw:0, ne:0, sw:14, se:14 }`，只圆下方两角，不再盖掉封面下方圆角；播放按钮改为左下角常驻（与猜你想听一致、位置样式统一），去掉悬停时中央闪现的按钮，消除闪烁；标题/副标题右移让位。
  4. 大家都在听：歌名 13→15、歌手 10.5→12；单击任意一首用当前 9 首整体替换播放队列并从所点曲目开播（新增 `play_queue_from` + `queue_cursor_for` 纯函数与单测）。
- 验证：`cargo test` 324 passed / 0 failed / 2 ignored；`cargo check --all-targets` 与 `cargo build --release` 均零警告。GUI 截图验收本轮未做（桌面控制需用户授权），视觉项留待用户肉眼确认。

## v3.0.3 — 2026-12-19

十二轮｜搜索相关性 + 详情页导航 + 首页刷新拆分 + 推荐分数线 + 测试数据分层。

- 变更类型：搜索结果过滤 + 导航状态修复 + 推荐算法分数线 + 缓存数据测试样本。
- 原因：用户实测反馈六项问题：① 搜「邓川」返回 8 首歌，其中 7 首歌手无关；② 歌手/专辑详情页左上角还有独立「返回」，与全局前进/后退重复；③ 搜索后点首页，搜索栏未清空时首页仍显示搜索结果列表；④ 播放页点歌手/专辑先跳详情页再闪回首页；⑤ 需要造听歌数据验证每日推荐/新歌推荐，且算法不达标时不应凑满 20 首；⑥ “大家都在听”刷新把三张卡也刷了，三张卡应每天一次、跨零点自动更新，黑胶专辑图偏小。
- 修复：
  1. 搜索：主检索只匹配歌名 / 歌手 / 专辑，歌词不再参与结果筛选（原来 `lyric_match` 用歌词全拼包含匹配，把同音片段的无关歌曲带进结果）；歌词仍作为已命中曲目的摘要展示。新增回归测试锁定「搜邓川只命中邓川的歌」。
  2. 详情页：移除左上角「‹ 返回」，导航统一交给标题栏全局前进/后退。
  3. 首页残留：删除首页内嵌搜索结果绘制分支，首页永远只画推荐内容；点侧栏「首页」同时清空搜索状态。
  4. 播放页跳转：播放页收起动画结束时只有在 `view == Playing` 才回退到 `previous_view`；动画期间已跳到歌手/专辑页时保持新视图，不再闪回首页。新增 `view_after_zoom_close` 纯函数与单测。
  5. 推荐分数线：新增 `MIN_RECOMMEND_SCORE=0.12` / `MIN_TOP_SCORE=0.12`，低于分数线的曲目不进每日推荐与大家都在听；`heat::select` 不再跨组填充凑数，有多少给多少。`new_songs` 保留「没听过 / 沉默老歌」分类本身作为达标条件，同样不凑满 20 首。
  6. 刷新拆分：`RecommendCache` 增加独立的 `most_played_day` / `most_played_seed`；“大家都在听”刷新按当前统计做加权随机（`top_ranked_random`，seed 可复现），只更新这一块；三张卡按自然日更新，tick 中跨零点自动刷新；冷启动扫描未完成时不再用空曲库写入当天缓存（修复推荐全空的竞态）。
  7. 猜你想听黑胶唱片半径 0.36→0.42，中心专辑图 0.36→0.58，明显放大。
- 测试数据：备份 `target/release/data/library.toml` 与 `data/cache/recommend.json` 后，造 9 首达标（热歌 12/10 次、温歌 9/6/5/4 次、沉默老歌 3/2 次）+ 冷门曲目 0 次；清空推荐缓存与快照。实测启动后 daily=9 / guess_like=9 / new_songs=10 / most_played=9，冷门曲目只出现在新歌推荐，不进每日推荐。
- 验证：`cargo test` 323 passed / 0 failed / 2 ignored；`cargo check --release` 零警告；release exe 已重编。GUI 截图验收本轮未做（桌面控制需要用户授权），留待用户肉眼确认。

## v3.0.2 — 2026-12-19

十一轮｜词组模型逐字扫色 + 拖动越界修复 + 解析缓存版本化（延续 glm5.4 未完成的审查）。

- 变更类型：逐字扫色结构修复 + 歌词绘制裁剪 + 缓存治理。
- 原因：用户反馈「扫色看着不像逐字、匀速通过、拖音字也匀速」「拖动歌词时扫色段落显示在区域外」。前一轮 agent（glm5.4）改为「同起点词组模型」（KRC/QRC 按词打点，整词共享时间戳会让扫色瞬间染满、领先人声一个词），已落地 `CharRun`/`char_runs`/`run_at` 与三组回归测试，但留下三处未收尾。
- 本轮完善：
  1. 词组模型：同时间戳相邻字符并成词组，演唱窗口 `[词起点, 下一词起点)` 在词内字符间顺序铺开；分句末/行末按真实间隔收敛（异常长停顿收敛到前字×2）。真实歌词缓存逐帧验证：词组起点 `filled` 恰为词组首下标，不再整词瞬间染满。
  2. 拖动越界：`playing_view.rs` 绘制裁剪从整个舞台改为歌词可视区（`lyrics_visible_rect`），拖动时播放行跑出歌词区后红色扫色被裁掉，不再压住信息头标题或溢出封面底部。
  3. 解析缓存版本化：`lyric_source_fingerprint` 加入 `LYRIC_PARSE_VERSION=2` 前缀，解析逻辑改动（行首无标签文字继承首时间戳）自动让旧缓存失效重建，避免新逻辑对已缓存歌曲不生效。已确认在线歌词落盘到 sidecar/应用内存储，缓存失效可完整重建。
  4. 清理未使用字段 `CharRun.len`（消除编译警告）。
- 核实不做的两项：KRC/QRC 每字 duration（恒等于「下一字起点−本字起点」，词组模型已等价利用，且原始 KRC/QRC 未落盘、改解析对现有歌词无效）；rodio 50ms 缓冲延迟（tick 已用本地单调时钟 `advance_play_clock`，无需再补偿）。
- 验证：`cargo fmt` + `cargo test` 318 passed / 2 ignored，release 零警告。

## v3.0.1 — 2026-12-19

十轮｜歌词扫字"字还没唱就扫过去"——末字扫色改真实间隔优先。

- 变更类型：逐字扫色节奏修复（真实数据驱动的结构性修复）。
- 原因：用户实测反馈「歌词扫字又变快了、跟不上歌唱节奏」，并确认症状是「字还没唱就扫过去了」。用真实歌词缓存（鱼蛋《故事还长》）逐毫秒诊断，锁定普通字扫色完全准确（diff=0），问题 100% 集中在分句末字：真实「单」字演唱到 2871ms，旧算法按「前字 487ms×1.4=682ms」在 2503ms 就满色，提前 368ms——颜色跑到歌声前面。用户此前反复摇摆（末字吞停顿→恢复拖长→又提前满色）的根因是：**用固定系数猜末字时长，猜短就提前满色、猜长就吞停顿**。
- 修复：`src/core/lyrics.rs` 的 `word_span` 末字上限从「前字×1.4/1.8，cap 750/900ms」改为「真实间隔优先，仅当异常长才收敛到前字×2、下限 400ms」。正常拖音完整保留（扫色跟着唱走），超长停顿（真实数据最长 36s 间奏）仍剔除。
- 实测（全库 789 个末字）：提前满色量中位数 315ms→119ms；「单」字提前 368ms→76ms；普通字仍严格按真实间隔。
- 回归测试：新增 `last_word_sweep_follows_real_interval_not_fixed_factor`，锁定「末字扫色跟随真实间隔、不提前满色」；更新 2 处旧系数断言。
- 验证：`cargo fmt` + `cargo test` 313 passed / 2 ignored + `cargo build --release` 零警告。

## v3.0.0 — 2026-12-19

九轮｜DSP 音效听感重做（按主流做法收敛，解决"难听/抽吸/电音"）。

- 变更类型：听感重构（用户实测后按主流音频做法重调）。
- 原因：用户实测反馈「超重低音一会儿大一会儿小、音乐厅有电音、其他模式也怪，越改越差」。根因是上一版为凑离线指标把参数调过头 + 三处算法缺陷。上网学习主流DSP做法（Freeverb/Schroeder 混响、动态低音、AGC 响度对齐）后重做。
- 三大根因与修复：
  1. **AGC pumping（忽大忽小）**：`Agc::process` 的 attack/release 方向写反——信号变小需补增益时用了 20ms 快速 attack、变大需压低时用 250ms 慢 release，正好反了；加剧以 50ms 检测窗跟鼓点走、+12dB 增益上限。修复：压低用快 attack(200ms)、恢复用慢 release(2000ms)，检测 300ms，增益范围 ±6dB，慢到跟不上停顿。
  2. **音乐厅电音（金属谐振）**：`ReverbTail` 单 comb 29.7ms + 高反馈 + 无阻尼 = 等间距金属共振峰；allpass 5ms 高反馈铃音；早期反射 6 tap 等距 15ms 梳状染色。修复：改为 4 个互质 comb（Freeverb 基准 1116/1188/1277/1356 按 sample_rate 缩放）+ 每 comb 一阶低通阻尼（高频占比 0.37→0.13）+ allpass 556 扩散；早期反射 tap 改非等距互质间隔。
  3. **低音浑浊/人声刺耳**：超重低音原 +9dB 低架 + Peak+5dB + tanh 谐波激励（合计 ~14dB 非线性）→ 改 +6dB 低架 + 100Hz +2dB、谐波激励关闭、压缩 4:1→2.5:1；清澈人声 3kHz +5.5dB→+3.5dB、Mid +3→+1.5dB、压缩 3:1→2:1；全景环绕 Side 1.5→1.3、交叉延迟 10→8ms；现场律动瞬态 1.4→1.2、压缩 3→2.5:1；外放压缩 2.5→2:1。
- 验收标准随听感修正（旧断言本就是"逼我做过头"的元凶）：低音从「≥8dB」改为「3~8dB 音乐区间」（实测 3.76dB）；环绕相关性从「<0.55」改为「<0.70」（实测 0.571，0.36 时声像空洞）。新增 2 条防回归测试：`agc_does_not_pump_after_silence`（静音前后响音差 1.84dB≤2dB）、`hall_reverb_high_frequency_decays_faster_than_low`（高频占比早0.37→晚0.13）。
- 栈优化：混响延迟线从 4×32768 收敛到 8192（实际最长 comb 仅 1477 samples），`EffectChain::new` 构造期栈峰值从 ~640KB 降到 ~176KB，根治全量测试与应用启动的栈溢出。
- 验证：`cargo fmt` + `cargo test` 312 passed / 2 ignored + `cargo build --release` 零警告。
- 说明：听感需真人耳朵确认，离线指标只能保证"不过头、不破音、无抽吸、无金属音"；请在实际播放器上试听各预设。

## v2.9.9 — 2026-12-19

九轮｜DSP 紧急修复：立体声播放采样对齐 bug（所有歌曲变调/怪异，含 Off 模式）。

- 变更类型：严重 bug 修复。
- 原因：DSP 重构后用户实测「所有歌曲播放都出问题、关闭音效仍怪异」。根因是 `EffectChain::next()` 立体声分支把左声道采样先放行一次、又从暂存取出处理一次，每 2 个输入采样产出 3 个（L,L,R 序列），等效采样率拉长 1.5 倍导致变调/抖动；Off 模式同样中招（L,L,R 重复）。
- 修复：`next()` 改为一次消费一对 L/R、处理后输出左、缓存右到 `pending_right` 供下次输出，严格 n 进 n 出；删除多余的 `pending_left`/`expect_left` 状态。构造时立即 `sync()` 一次，避免切歌后前 512 帧用旧参数或旁通（约 10ms）。
- 为什么之前没发现：两条集成测试都用 `SineWave`（单声道），走 `channels<2` 分支，绕开了出错的立体声路径。本次新增两条立体声回归测试补上盲区：`stereo_off_mode_is_sample_exact_identity`（Off 逐采样恒等，先复现 out=192/in=128 再修到相等）与 `stereo_fx_preserves_sample_count_and_is_bounded`（7 预设 n 进 n 出且 peak≤1.0）。
- 验证：`cargo fmt` + `cargo test` 310 passed / 2 ignored + `cargo build --release` 零警告。

## v2.9.8 — 2026-12-19

九轮｜DSP 音效系统重构（8 个预设听感显著增强，无锁 + 无堆分配 + 不破音）。

- 变更类型：音频引擎重构（架构 + 算法 + 验收）。
- 原因：用户反馈「所有预设听感很弱，没有主流音乐软件那种明显变化」，要求在不改音频文件、实时生效、纯 Rust、无堆分配/无锁/无 unwrap 前提下，把 8 个预设增强到「明显可辨、但不破音」。
- 基础组件（新 `src/media/dsp.rs`）：RBJ Biquad（LowShelf/HighShelf/Peak/LowPass/HighPass/AllPass，状态 f64、系数按实际 sample_rate 计算）、`DelayLine<const N>` 环形缓冲 + 线性插值分数延迟、`EnvelopeFollower`（RMS/Peak，attack/release 用 `1-e^(-1/τ)`）、`SoftClip`（tanh 谐波）、`StereoFrame`/`StereoWidth`（M/S 分解）、`Limiter`（阈值 -0.3dBFS、双声道共用增益）、`EarlyReflections`、`Compressor`、`Agc`。
- 预设引擎（新 `src/media/fx_engine.rs`）：8 预设统一配置表 `PRESETS`；统一链顺序「输入 → HP/DC → 预设主体 → 动态 → AGC → Limiter(-0.3dBFS)」。关键参数：超重低音 LowShelf 85Hz +9dB + Peak 100Hz +5dB + tanh 谐波激励；全景环绕 Side×1.5 + 交叉延迟 10ms + 3tap 反射；现场律动 100Hz +5dB + 瞬态 1.4x + 3:1 压缩；清澈人声 HP150Hz + 3kHz +5.5dB + Mid+3dB + 7kHz -2dB；外放环绕 HP120Hz + 1.5kHz +3dB + 8ms 交叉延迟；虚拟音乐厅 预延迟 32ms + 6tap 早期反射 + Schroeder 混响 RT60 1.2s + 干湿 70/30；智能音效 LowShelf 70Hz +3dB + HighShelf 8kHz +2.5dB + Side×1.15 + 2:1 压缩。
- 无锁参数传递：`FxControl` 原子快照（`AtomicU8/U32/U64`，version 单调递增），取代 `Arc<RwLock<EqSettings>>`；UI 侧 `publish` 写原子、音频回调 `snapshot` 读原子，零锁零分配；`DspMode::Fx/Eq/Off` 由 mode 天然互斥，切换重建滤波器并 reset 状态杜绝残留。
- 接入（`audio.rs`/`effects.rs`）：`AudioEngine` 持有 `SharedFxControl`，`set_eq()` 拆包发布原子；`EffectChain` 按模式分派到 `FxProcessor`/`EqProcessor`，Off 彻底旁路；处理器 `Box` 化（约 690KB 延迟线）避免栈溢出，`Box::new` 仅在构造期、回调内零分配；seek 后 reset DSP 状态。APO 导入沿用 `EqSettings` → `EqProcessor`，同样过十段 Biquad + AGC + Limiter。
- AGC 响度估计修正：用能量均值 `sqrt((l²+r²)/2)` 取代算术平均 `(l+r)/2`，避免去相关信号（全景环绕）互相抵消低估响度，各预设响度跨度从 3.15dB 收敛到 1.33dB。
- 验收（离线，关闭 AGC 测算法 / 开启 AGC 测响度）：超重低音 100Hz +10.54dB、全景环绕 L/R 相关 1.000→0.360、清澈人声 1-4k 占比 +164.7%、8 预设峰值全部 ≤ -0.3dBFS、AGC 响度跨度 1.33dB；另含 2 个端到端集成测试（原子快照驱动 + Off 透明旁路）。
- 验证：`cargo fmt` + `cargo test` 308 passed / 2 ignored + `cargo build --release` 零警告。
- 未改：音频文件、UI 交互层（`set_eq()` 签名不变）、歌词逻辑。

## v2.9.7 — 2026-12-19

八轮｜逐字扫色节奏均匀化（修复「段首字特别快」）。

- 变更：`word_span` 对分句末字（后跟同时间戳空格）与行末字，扫色时长收敛到前一个非空格字的实际演唱时长（新增 `previous_word_span`，clamp 180~900ms），剩余停顿保持满色不再推进到下一字。修复前末字吞掉整段句间停顿（叹 978ms / 暂 1085ms / 单 1049ms），反衬段首字「瞬间扫过」、下一句开头「变快」。
- 原因：用户连续两轮 GUI 反馈「分句末字瞬间满色」修复后仍有「每段前两个字特别快、有的上一段完还没唱第一个字扫字已到下一句头」。真实缓存逐毫秒量化确认根因是末字吞停顿，非段首字本身。
- 未改：歌词解析/缓存格式、偏移逻辑、播放条与播放页共用解析的架构（两处同步生效）。
- 同步更新 3 处旧测试断言（末字 >500ms 改为「与前字节奏相当 + 有真实区间」），新增回归测试 `trailing_word_does_not_swallow_line_pause`。
- 验证：`cargo fmt` + `cargo test` 287 passed + `cargo build --release` 零警告；release 上 GUI 实测「途人长嗟短叹」「红尘内不孤单 长长路伴你行」两行扫色均匀无跳变（详见 `GUI-ACCEPTANCE.md` 第七节）。

## v2.9.6 — 2026-12-19

七轮｜首页「大家都在听」对标 QQ 音乐排布。

- 变更：`draw_most_played` 的封面由 48px 放大到 60px 正方形（圆角 6→8）；歌名顶边与封面顶边齐平、歌手紧随其下且字号稍小（13 / 10.5），消除原「文字块比封面中心低约 7px、歌名歌手上下分离」的错位感。标题「大家都在听」与 9 首 3×3 布局保持不变。
- 原因：用户 GUI 反馈「歌名歌手和图片没对好」，对比 QQ 音乐首页同类模块后确认是排布差异（非封面内容错位——专辑图正确），按用户确认的「照 QQ 图片+歌名歌手效果、标题保留」整改。过程先做垂直居中，用户复查觉得不和谐，改为顶边对齐后通过。
- 未改：推荐算法、缓存、数据索引（封面与文字仍共用同一 `index`）。
- 验证：`cargo fmt` + `cargo check` + `cargo test` 284 passed + `cargo build --release` 零警告（02:38:53）；release 上 GUI 截图逐项复验通过（详见 `GUI-ACCEPTANCE.md` 第六节）。

## v2.9.5 — 2026-12-19

六轮｜全局搜索独立页观感重做（卡片化）。

- 变更：搜索页头部去掉大面积粉红渐变假大横幅（重复搜索词、与首页「深色底 + 小面积强调」质感冲突），改为与首页同源的克制卡片头（深灰圆角卡 + 淡色小徽章 + 搜索词 + 命中数 + 播放全部）；歌曲结果子卡片改为列对齐布局（序号 + 圆角封面 + 歌名/歌手 + 专辑 + 时长），表头与数据列严格对齐、填满宽度，消除右侧大片空白；序号位 hover 变红色播放按钮、行 hover 高亮；专辑/歌手/歌单 Tab 子卡片统一圆角卡片底与 hover 浮起。原因：用户 GUI 实测指出旧搜索页「丑的出奇、与软件风格不符」，选定「卡片化重做」方向。
- 未改：搜索算法、歌词意图判定、导航逻辑（第四节功能验收仍有效）。
- 验证：`cargo fmt` + `cargo test` 284 passed + `cargo build --release` 零警告；release 上逐项 GUI 复验通过（详见 `GUI-ACCEPTANCE.md` 第六节）。

## v2.9.4 — 2026-12-19

五轮｜标题栏 / 圆角 / 常听榜 / 全局搜索整改（GUI 检测后整改 + 修复回车提交 bug）。

- 变更：标题栏应用名与图标归组、前进/后退紧邻全局搜索框并与主内容区左对齐；猜你喜欢大卡补齐圆角（渐变改圆角裁剪 `horizontal_gradient_rounded`）、窗口圆角 `DWMWCP_ROUNDLARGE=3` 与卡片/播放栏/搜索栏统一；「大家都在听」加刷新按钮并锁定 9 首（渲染 `.take(9)` + 刷新重算 `recompute_recommendations(true)` 双保障，修复旧缓存导致显示 10 首）；全局搜索改为回车/点放大镜才提交（草稿 `home_search_draft` 与已提交 `home_search` 分离，输入不跳页），二级页对照 QQ 音乐重做（搜索词渐变横幅 + 播放全部 + 下划线 Tab + 表头 + 结果子卡片）。原因：用户 GUI 实测反馈 4 块问题，检测后确认属实。
- bug 修复：回车提交失效——egui 0.38 `TextEdit::singleline` 将 Enter 设为 `return_key`，按下即 `surrender_focus`，原 `has_focus()` 判定恒为 false；改用 `lost_focus()` 后实测生效。
- 验证：`cargo fmt` + `cargo check` + `cargo build --release` 零警告，`cargo test` 284 passed；release 上逐项 GUI 复验全部通过（详见 `GUI-ACCEPTANCE.md` 第四节）。

## v2.9.3 — 2026-12-19

GUI 实测验收（非代码变更，仅记录测试结果）。

- 验证：在 release exe（`target/release/rust_music_player.exe`）上通过桌面控制逐项点击核对，22 项全部通过、无缺陷，覆盖首页横排布局与 9 首常听榜、猜你喜欢时段化卡片与黑胶渐变、三个推荐二级页、全局搜索歌词意图与摘要高亮、清空回首页、前进/后退、歌手/专辑独立页、播放页逐字扫色、设置快捷键独立卡与无音效 Tab、缓存治理与落盘语义命名、听歌统计等。
- 未做动态实测的三项（滚动补位连播 5 首后触发、推荐配比分布、旧 hash 缓存兼容读取）已连同原因记入验收文档，均由单测锁定、风险低。
- 原因：此前四轮批次 3 的 GUI 视觉核对因用户按 Escape 停止桌面控制未完成；本次补做并要求固化结果以免后续复测。
- 产物：`docs/requirements/GUI-ACCEPTANCE.md`（含验收清单、未验收项、复验记录表、免复测声明）。验收后已关闭软件、进程完全退出。

## v2.9.2 — 2026-12-19

四轮｜QQ音乐对标 / 算法 / 缓存细化（3 批次，commit `6168efc`）。

- 变更（批次1）：首页从「左大卡 + 右上下两横卡」改为 QQ 音乐式一行横排——猜你喜欢大卡收窄并在卡内标注「猜你想听」，右侧每日/新歌改正方形卡（封面铺满 + 底部标题条 + 悬停播放）；常听榜 `TOP_COUNT` 10→9（3×3 铺满）。原因：用户实测 QQ 音乐首页后指出卡片比例与布局不符、常听应为 9 首。
- 变更（批次2）：每日推荐改新歌/老歌对半；新歌推荐改 7:3（没听过的 7 成 + 超 14 天沉默老歌 3 成）；`heat_score` 首次引入 30 天新近度衰减（`last_play` 入矩阵，权重 count .40/listened .30/affinity .15/recency .15）；推荐快照加 `recipe_version=2` 使配方变更立即重算。原因：用户指出算法与 QQ 音乐配比不同、时间未进矩阵。
- 变更（批次3）：澄清缓存实际已落地在 exe 旁 `data/cache`（此前误查项目根目录报 0 文件）；歌词缓存命名从裸 hash 改为 QQ 音乐式语义名 `歌手 - 歌名 - 秒 - 歌名_qm.json`（实测生成 `Li敖 - 对你说 - 242 - 对你说_qm.json`），保留旧 hash 读取兼容。原因：用户要求歌词缓存命名对标 QQ 音乐。
- 验证：284 passed / 2 ignored，release 实编译零警告；缓存命名经 GUI 重启文件系统实测。

## v2.9.1 — 2026-12-19

三轮｜首页与搜索细化（3 批次，commit `4c148e4`）。

- 新增（批次1）：标题栏全局前进 / 后退按钮 + `Alt+←/→`，基于 body 视图历史栈（播放页开合不计、禁用态置灰）；新增 `core/search.rs::is_lyric_intent` 歌词意图判定——搜歌名 / 歌手 / 专辑不再联想歌词，只有判定是歌词片段才在歌曲结果挂「词：…」摘要。
- 新增（批次2）：猜你喜欢卡片时段化——`core/greeting.rs` 六时段 × 8 条应景短句按自然日轮换（一周不重样），卡片显示问候标题 + 短句 + 黑胶胶片（中心贴推荐曲目封面）+ 封面主色协调渐变；左下播放按钮改为按算法播 5 首、队列剩余≤5 首滚动补 5 首接力（`GuessFlow` 去重候选池）。
- 新增（批次3）：每日推荐 / 新歌推荐小卡悬停压暗 + 居中播放按钮（点击直接入队播放），点卡片进入 `View::Recommend` 推荐独立二级页（`app/recommend_view.rs`，含头图、播放全部、曲目表）。
- 原因：第二轮交付后用户再次基于对比截图指出首页卡片效果、时段问候与文案多样性、推荐卡交互与二级页、全局前进后退、歌词与实体搜索应区分等问题，复述澄清后分 3 批实施。
- 验证：`cargo fmt` + 279 passed / 0 failed / 2 ignored，`cargo build --release` 实编译零警告；三轮完成分数 3 / 3。

## v2.9.0 — 2026-12-19

二轮｜用户截图反馈修正（5 批次，commit `8bfac4a` / `7cd085a` / `28eb977` / `3926c93` / `6a54452`）。

- 修复（批次1）：歌词逐字扫色整体偏快与跳字——播放期不再每帧读 rodio `get_pos()`（读的是送入解码缓冲的采样位置，领先听感且随缓冲回填跳变），改为按帧时长推进的本地单调时钟；seek / 切歌 / 续播仍校准起点。新增单调性单测；`AudioEngine::position()` 保留但标注 dead_code。
- 变更（批次2）：首页重构为三张卡——猜你喜欢大卡、每日推荐与新歌推荐小卡、大家都在听 3 列网格；删除音乐搭子占位与首页大搜索框；顶部标题栏新增常驻短搜索框（输入进结果页，清空退回首页）；侧栏首页 / 音乐库 / 最近播放 / 我的喜欢四项字号与行高放大；默认启动视图改为首页。
- 新增（批次3）：`View::Detail` 歌手 / 专辑独立详情页（`app/detail_view.rs`，任意显示歌手/专辑处可进入，含最新/最热切换）；`View::Search` 全局搜索独立结果页（`app/search_view.rs`，Tab 为歌曲 / 专辑 / 歌手 / 歌单，去掉歌词 Tab，歌单 Tab 显示「包含这首歌的歌单」，歌曲结果带歌词命中摘要）；各页面内原有搜索框保留。
- 变更（批次4）：设置页快捷键从「播放与队列」独立成卡片标签，关于页删快捷键提醒，删设置页「音效」卡片（播放栏常驻入口保留 EQ/FX 全部功能）；`core/sort.rs` 排序键改拼音全拼，三态为拼音升序 / 降序 / 最新添加，修复「知我」排在「蒲公英的约定」之前的问题。
- 新增（批次5）：缓存治理全面重做——可配置 `cache_dir`（默认 `data/cache`，显示 / 打开 / 改新目录，**不迁移历史 `data`**）与 `cache_limit_mb`（默认 512MB）；歌词解析结果按音频 + sidecar 指纹缓存，封面按 60 / 240 / 640 三档落盘按需取用，每日推荐与随机权重改快照命中复用；`core/cache.rs` 分类扩至 7 类，新增分类 LRU 纯函数（超限按类别轮流淘汰最旧文件）；设置页缓存面板重写为总占用 / 分类占比 / 容量条 / 打开与改目录 / 超额 LRU / 一键清空 / 逐类二次确认清理。
- 新增（config）：`cache_dir` / `cache_limit_mb` 两个带默认值的配置字段，旧配置向后兼容并随应用目录搬迁。
- 原因：首轮交付后用户基于截图指出首页布局、独立页、全局搜索常驻、侧栏字号、设置 IA、排序、扫色与缓存实用性等一批问题，要求先专业复述澄清再分批复盘。
- 验证：每批 `cargo fmt` + `cargo test` 通过；末批 273 passed / 0 failed / 2 ignored、`cargo check --release` 零警告。二轮完成分数 5 / 5。

## v2.8.0 — 2026-12-18

本轮 12 大块 / 6 批次改造的第 6 批（收官批）：首页推荐、歌手/专辑页、交互细节、视觉主题、设置页 IA。

- 新增（UI-121）：`View::Home` 首页 + `app/home_view.rs`；顶部全局大搜索框（复用文本索引 + 歌词命中，双击走乐库单曲注入语义），每日推荐 20 / 猜你喜欢 / 听了又听 80/20 / 新歌推荐四个横向卡片区，音乐搭子仅占位；推荐数据取自自然日固定的 `recommend_cache`。侧栏新增「首页」入口。
- 新增（UI-122）：歌手/专辑详情页「最新 / 最热」排序切换（最热按 `store.plays` 累计次数降序），统一复用批次5分页组件。
- 新增（UI-123）：`core/sort.rs` 三态排序纯函数（升序 → 降序 → 自然序）并接入表头；`core/marquee.rs` 框选几何判定 + 批量模式 Alt+拖拽框选；音量浮层（单击音量图标弹出、双击静音、智能翻转、点外关闭）；播放页全局右键；右键菜单补「下一首播放」。
- 新增（UI-124）：强调色由 4 色扩至 6 色（新增琥珀橙 / 青碧色，3 列网格）；自定义背景图（路径 + 透明度，磁盘图缓存按需重载）；`theme::LyricStyle` 歌词样式共享 API（播放条与播放页共用）；弹窗边缘智能翻转。极光单引擎双形态、字号间距与细滚动条沿用既有实现。
- 新增（UI-125）：`core/keymap.rs` 应用内可改键映射（动作 → 组合键，默认保留原快捷键习惯，写 config.toml，不注册系统全局热键）；设置页「播放与队列」新增改键面板（点按键后捕获新组合键，Esc 取消，可恢复默认）；关于页快捷键表改为从 keymap 动态生成，新增 GitHub 仓库链接，数据/资产/日志目录改为「打开」动作按钮。
- 新增（config）：`keymap` / `background_image` / `background_opacity` 三个带默认值的配置字段，旧配置向后兼容。
- 范围约定：主题插件化仅文档规划 + 扩展点说明，本轮不实现完整主题包；音乐搭子 / 试听列表仅占位。
- 原因：用户要求继续并完成最后一批次（批次6）。
- 验证：`cargo fmt --check`、`cargo test`（262 passed / 0 failed / 2 ignored）、`cargo build --release` 通过，零警告。完成分数 6 / 6。

## v2.7.0 — 2026-12-18

本轮 12 大块 / 6 批次改造的第 5 批：列表加载、缓存治理、统计模块、命名统一与卡片转场。

- 新增（批次5，UI-116）：`core/paging.rs` 分页纯函数；列表新增「无限滚动 / 分页」全局模式与 20~30 自适应页大小，分页状态与页大小写入配置，设置页「音乐库」增加模式与每页条数选择；列表与网格均支持翻页控件，页码即使只有一页也显示。
- 新增（UI-117）：`core/cache.rs` 统一缓存扫描与分类清理；设置页新增「存储与缓存」分类，逐类标注内容、影响、条目数与占用大小，二次确认后分类清理（过期最近播放 / 元数据覆盖 / 封面图 / 已匹配歌词 / 无效数据），清理只碰 data/ 衍生数据，不动曲库与原音频。
- 新增（UI-118）：`core/stats.rs` 统计聚合纯函数 + 侧栏「听歌统计」独立页；今日 / 累计次数与时长、歌手雷达（手绘多边形）、常听 Top10、歌曲 / 歌手 / 专辑 / 歌单四维度；数据源只有 history 有效收听，喜欢 / 最近播放作为浏览集合不计入；歌单维度时长统计可开关。
- 变更（UI-119）：所有面向用户的「自建列表 / 列表」文案统一为「歌单」（新建歌单、加入歌单、删除歌单、空态提示、默认名等），代码注释术语同步。
- 变更（UI-120）：列表/卡片切换分段按钮补充文字标签；主视图切换在原有淡入基础上叠加轻微水平滑入转场（只变换视觉、不影响输入坐标）。
- 新增（config）：`list_mode` / `page_size` / `stats_playlist_duration` 三个带默认值的配置字段，旧配置向后兼容。
- 原因：用户要求继续第 5 批次，并在当天同步补写任务需求与任务文档。
- 验证：`cargo fmt --check`、`cargo test`（254 passed / 0 failed / 2 ignored）、`cargo build --release` 通过，零警告。当前完成分数 5 / 6。

## v2.6.0 — 2026-12-18

记录本轮 12 大块 / 6 批次全面改造的需求基线与前 3 批交付，需求文档新增 §4.27。

- 新增（需求基线）：REQ-001 §4.27 登记 12 大块需求拆成的 6 个批次，编号 UI-101 ~ UI-125、ENG-010 ~ ENG-012，逐条附可验收实现要点与状态；批次进度、commit 与完成分数落到新建的 `IMPLEMENTATION_TRACKER.md`（docs/README.md 同步加索引）。
- 交付（批次1，commit `cf21f5c`/`772b419`）：四播放模式（新增顺序播放）、队列全量重建、数据源差异化点播（乐库单曲注入 vs 集合整份重建）、随机播放改为不洗牌的加权跳转 + 连续重复抑制 + 每 10 首缓存重算。
- 交付（批次2，commit `70bc250`）：多因子热度算法、scrobble 计数规则、播放历史持久化与 30 天窗口、推荐结果按自然日固定缓存。
- 交付（批次3，commit `b1ab15d`）：FX/EQ 双 Tab 互斥、8 条 DSP 工具箱预设（低频 ≤ +4dB/高频 ≤ +3dB/混响 ≤ 0.35）、EQ 预设增至 12、防爆音（自动增益补偿 + 软限幅）、APO `.txt` 拖入导入。
- 原因：用户提出播放器体验全面改造的 12 大块需求，要求分模块实施、每批编译验证，并明确要求把本轮需求写进正式需求文档与任务文档。
- 验证：三批 `cargo test` 分别为 215 / 226 / 233 passed（均 2 ignored），release 编译成功、零警告。当前完成分数 3 / 6。

## v2.5.0 — 2026-12-16

播放页动画由「锚点收放」改为整组垂直底部滑入，删除上一版不再使用的锚点代码：

- 变更（滑入模型）：歌曲信息（标题 / 歌手 / 专辑）与歌词不再按播放状态切换锚点飞入，改为一个整体从舞台底部沿垂直方向滑入；展开时在页面进度 `t` 上叠加末段轻微越过再落回的阻尼，收起时严格按 `t` 直线下滑、不回弹。封面仍按原路径从播放条小封面放大 / 缩回。
- 修正（时间轴）：滑入/滑出与页面矩形统一使用 `t = ease_in_out(zoom)`；上一版滑入用原始 `zoom`，导致页面未展开完歌词已到位、页面收完后歌词才走到一半。
- 变更（同步）：信息与歌词共用同一个位移 `slide_dy`，整组互斥裁剪在舞台内；滑入途中可见的歌词同样可点击 / 拖拽，字号与扫色不再随动画缩放。
- 清理：删除 `FlightMotion`、`lyric_spread`、`line_spread`、`info_anchor` 以及对应的 3 项单测；删除播放栏 `bar_lyric_rect` 字段与赋值；新增 `slide_in` 的端点 / 回弹单测。
- 原因：锚点收放模型在实际观感上割裂、节奏不理想，用户要求改为歌词与歌曲信息一起从底部直接滑入并加阻尼。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`（212 passed / 0 failed / 2 ignored）通过。

## v2.4.0 — 2026-12-16

播放页飞入飞回改为统一的「锚点收放」模型，解决歌词与歌曲信息在动画中各自淡入淡出、缺少向锚点收拢 / 从锚点滑出路径的问题：

- 变更（锚点模型）：新增 `FlightMotion`，锚点随播放状态切换——播放时是当前播放行、暂停时是歌曲信息行；锚点按主进度 `t` 从播放栏飞到播放页最终位置，其余内容相对锚点收放。
- 变更（错峰时序）：新增纯函数 `lyric_spread(t)=t²` 与 `line_spread(spread, distance)`，展开度全程 ≤ 主进度且两端严格锚定 0/1；展开时歌词缓启动、收起时歌词提前收拢到锚点再贴着飞回，距离越远的行展开越慢、收拢越早，飞入/飞回到位时所有内容严格对齐。
- 变更（歌曲信息）：标题/歌手/专辑作为一体用同一进度收放，不再被行距错峰拆散；字号、尺寸、透明度随进度从播放栏插值到最终值。
- 原因：上一版所有元素共用同一个缓动 `t`、歌词收拢到固定播放栏位置，导致歌词/信息在动画中原地淡入淡出，缺少「向正在飞行的锚点收拢 / 从锚点滑出」的连贯路径，观感割裂。
- 验证：新增 3 项纯函数单测（展开度边界与滞后、距离错峰、锚点放置端点）；`cargo fmt` / `clippy -D warnings` / `test`（214 passed）/ `build --release` 全部通过。

## v2.3.0 — 2026-12-16

飞入飞回动画重做、扫色同步与歌词交互细节修复：

- 变更（歌词浮动）：删除上一版的「未唱字下沉、唱到上浮归位」效果，字位恢复静态，仅保留
  逐字扫光与长音拖尾；`karaoke_words_ex` 移除 `float` 参数。
- 变更（拖拽扫色）：正在播放的一行无论是否处于视觉焦点、是否在拖拽预览，都保留逐字扫色；
  被拖离中心后自然缩小变淡，但扫色进度始终跟随音频，不再因预览而整行消失。
- 修复（跳转扫色不同步）：点击歌词 / 拖动进度跳转后新增 0.45s 本地稳定期，期间用本地时钟推进
  播放位置，不读 rodio 的 `get_pos()`。coarse seek 期间 `get_pos()` 会短暂回填到关键帧落点，
  旧逻辑据此覆盖会让扫色先跳到目标再被拉回，表现为「声音比扫色快」。
- 变更（飞入飞回）：播放页内容改为统一从播放栏锚点展开 / 收拢——播放时锚点是歌词行、暂停时是
  歌曲信息行。封面、信息头（歌名 / 歌手 / 专辑）、每一行歌词都在同一 `t` 下从锚点插值到各自
  落点：展开时边长边展开全部内容，收起时整体飞回并在过程中收拢成当前行；字号与透明度同步插值。
- 修复（飞入飞回割裂）：舞台布局改为按完全展开的全屏尺寸计算，去掉动画早期因矩形过小而整块
  `return` 的分支，封面 / 歌词从第一帧起连续绘制；移除随 zoom 变化的压暗层（阈值处突然消失会
  闪一下），全程颜色与几何连续。
- 变更（歌词背景框）：删除鼠标悬停歌词句时出现的背景框与描边，行命中仅保留手型反馈与点击跳转。
- 验证：`cargo fmt --check`、`cargo clippy --offline --all-targets -- -D warnings` 通过；
  `cargo test --offline` 211 通过 / 0 失败 / 2 按设计 ignored；
  `cargo build --release --offline` 成功。

## v2.2.0 — 2026-12-16

BetterLyrics 交互学习、SMTC 应用名与视觉细节修复：

- 变更（歌词动效）：按用户选定「增强渐进」档借鉴 BetterLyrics `LyricsAnimator`：
  逐字扫光加入未唱字下沉 / 唱到上浮归位（行高 10%），长音按字区间给扫光头部加柔和拖尾；
  滚动加入指数错峰滞后，拖拽预览期间关闭距离虚化与淡出，只保留中心行放大，停手后继续柔和回弹。
  普通 LRC 保持 Auto 语义：没有真实逐字时间轴时按行进度平滑染色，不按字数均分伪造时间点。
- 修复（歌词飞行锚点）：播放栏每次绘制时记录左下角歌词真实矩形，展开播放页时中心句从该矩形
  插值飞入并同步放大，收起时沿原路飞回；不再只做整体上移 26px 的近似动画。
- 修复（SMTC 应用名）：删除无效的 `DisplayUpdater.SetAppMediaId`，改为进程 AUMID +
  `HKCU\Software\Classes\AppUserModelId\Yunlv.Music.Player` 的 DisplayName / DisplayIcon，
  并在开始菜单创建绑定同一 AUMID 的「韵律Music.lnk」（写入 `PKEY_AppUserModel_ID`）。
  SMTC 歌词不在本版实现。
- 修复（光圈选框）：设置页选项现在直接绑定驱动枚举，修正「正常呼吸 / 关闭」标签与选中值互换；
  RMS / FFT 模式移除恒定的普通贴边光圈，只保留随音频脉冲变化的外扩光环；关闭档仍整圈不画。
- 变更（背景极光）：改为 CPU 流体近似（双层低频 domain warp + 第三层混合光斑），流速更慢、
  颜色过渡更连续；彻底删除「切歌四面汇聚」绘制分支、设置开关与配置项，只保留平滑横移与淡入淡出。
  设置页中极光与呼吸光圈仍为独立卡片。
- 验证：`cargo fmt --check`、`cargo clippy --offline --all-targets -- -D warnings` 通过；
  `cargo test --offline` 211 通过 / 0 失败 / 2 按设计 ignored；
  `cargo build --release --offline` 成功。

## v2.1.0 — 2026-12-16

歌词动效与系统卡片细节打磨：

- 重做（歌词拖拽预览）：停手后进入约 0.8s 的柔和指数回弹，不再生硬跳回；
  拖拽时与正常播放时统一以「正中间那句」为焦点，中心行最大最清晰，上下行按
  与中心的距离同步缩小、虚化、渐隐；拖拽预览与回弹期间暂停逐字扫光。
- 变更（歌词背景框）：当前播放行也不再常驻高亮背景，只有鼠标悬停到具体某一句时
  才为该句绘制淡色强调框。
- 修复（逐字扫光）：行末最后一个字改以下一行起点作为结束时间，在行内平滑收尾，
  不再扫到末字瞬间满色；常规格式向后拖动进度改用 `DecoderBuilder` +
  `with_byte_len` + coarse seek，避免 `Symphonia decoder returned an error`。
- 变更（歌词偏移）：设置页移除「本曲时间偏移 / 重置本曲偏移」，逐曲偏移只在歌曲
  自身右键菜单里设置；设置页保留「重置所有歌曲的歌词偏移」作为全局兜底。
- 修复（SMTC 应用名）：设置进程级 AUMID `Yunlv.Music.Player`，并通过
  `DisplayUpdater::SetAppMediaId` 上报显示名「韵律Music」，解决 Win+A 卡片显示
  「未知应用」。调研结论：系统 SMTC 卡片元数据没有歌词字段，普通桌面程序无法
  直接向卡片推送歌词；如需歌词需另做独立悬浮窗 / Overlay，本版本未实现，留待选择。
- 变更（播放栏歌词）：播放栏左下角歌词复用播放页的逐字扫字实现与飞行缓动，
  歌词文字在展开播放页时从播放栏滑入淡入、收起时滑回淡出；长歌词跑马灯通过
  `offset` 参数实现，clip 区域保持原矩形，避免文字越界盖住封面。
- 重做（封面呼吸光圈）：新增「正常呼吸 / 关闭 / RMS 能量 / FFT 频段」四档；
  关闭时整圈不绘制；RMS / FFT 曲线改为慢速 smoothstep 正弦，幅度更大但过渡柔和；
  UI 层再做一次低通平滑，避免逐帧闪动。设置项改为弹出式选框，选择后有即时说明提示。
- 重做（背景极光）：新增「正常 / 减弱 / 关闭」三档并在设置页与呼吸光圈拆成独立卡片；
  关闭时整层不绘制，减弱按固定系数收敛强度；同样改为弹出式选框并带说明提示。
- 验证：`cargo fmt --check`、`cargo clippy --offline --all-targets -- -D warnings` 通过；
  `cargo test --offline` 209 通过 / 0 失败 / 2 按设计 ignored；
  `cargo build --release --offline` 成功。

## v2.0.0 — 2026-12-16

播放体验与兼容性大版本：

- 修复（右键菜单）：列表右键「在线匹配」取消二级菜单，直接打开独立匹配弹窗；
  移除不再使用的单曲自动匹配入口与其死代码。
- 修复（逐字歌词）：QRC / KRC 逐字扫词从「整字跳色」改回卡拉 OK 横向渐变，按真实字形宽度裁剪上色。
- 修复（歌词背景框）：非当前行不再绘制高亮背景，仅当前播放行保留淡色强调框。
- 新增（歌词拖拽预览）：按住歌词上下拖动可预览前后歌词，松手停顿约 900ms 自动回到当前句；
  拖动后单击某行从该行播放；宽屏下歌词区严格限制在封面上下边内、当前句对齐封面中心线。
- 修复（歌词偏移）：偏移改为逐曲独立（`Store.lyric_offsets` 按路径持久化），未设置的曲目回退全局默认值。
- 修复（单曲循环）：手动上一曲 / 下一曲始终按队列切换，仅曲目自然播完时单曲循环才重播当前曲。
- 新增（匹配歌词类型提示）：歌词候选预览标注「普通 LRC / 逐字 LRC」，便于区分 KRC / QRC 转换结果。
- 修复（极光单层化）：删除帘幕层，只保留圆形光团层，避免两层叠加的过重观感。
- 修复（SMTC 不生效）：保活 `MediaPlayer`（被 drop 后系统会撤销媒体卡片）、关闭 `CommandManager`
  自动集成避免冲突、显式 `IsEnabled = true` 并记录日志、注册播放/暂停/上下曲/停止/进度跳转回调、
  推送封面与时间轴；修正两个事件处理器各自持有独立 Sender 的所有权问题。
- 新增（OGG-Opus 解码）：symphonia 无 Opus 解码器，接入纯 Rust `opus-pure`，流式逐 packet 解码
  包装成 rodio `Source`（seek 走 rewind 重解），嗅探 `OggS` + `OpusHead` 自动分流，其余格式仍走 rodio；
  Trim 去掉预延迟与尾部裁剪；`opus-pure` 自编码/自解码闭环测试通过（含 seek）。
- 新增（音频驱动呼吸光圈）：两种可切换、可关闭的分析器，音频线程写原子量、UI 线程读，互不阻塞：
  `Rms` 用 10ms 窗口均方根跟随整体响度（几乎零开销）；`Fft` 用 `rustfft` 做 1024 点频谱，
  拆低/中/高频分别驱动外扩与亮度（CPU 中等）；`Off` 不插入分析节点。设置 → 外观与动效
  新增「封面呼吸光圈」三选一，逐项写明视觉效果与性能说明，切换即时生效且逐曲配置持久化。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
  `cargo test` 209 通过 / 0 失败 / 2 按设计 ignored；OGG-Opus 编码→解码→seek 闭环测试通过；
  `cargo build --release` 成功。

## v1.9.0 — 2026-12-16

- 变更（测试目录隔离）：`core::paths::app_root()` 新增 `MP_APP_ROOT` 环境变量覆盖；测试构建默认落到
  进程专属临时目录，不再写仓库内 `logs/` 与 `data/artwork/`；顺手清理历史测试残留，保留真实运行日志与封面缓存。
- 变更（embed 后台化）：匹配确认、歌词应用、封面补齐三条路径统一改为后台 `spawn_embed()` +
  `EmbedApplyDone` 事件回 UI；`media::embed` 加串行锁，避免多个任务并发重写同一音频标签时损坏文件。
- 变更（启动首扫后台化）：`MusicApp::new()` 不再同步扫全库，先显示骨架 UI，曲库区提示「扫描中」；
  扫描完成事件回来后再恢复曲库、续播与队列，冷启动首屏不再被磁盘 I/O 卡住。
- 修复（P3 批量清理）：`meta.toml` 改用 serde/TOML 读写，标题含换行或引号不再被手写解析器截断；
  `store::prune_dead_links()` 清理死链；手动切曲增加 250ms 去抖，避免连点跳两首。
- 新增（SMTC 系统媒体控制）：Windows 下接入 `windows` crate 的 `SystemMediaTransportControls`，
  向系统上报曲目 / 歌手 / 专辑 / 封面，并接收播放、暂停、上一首、下一首媒体键；COM 以 MTA 初始化，
  无 UI 消息泵也能分发按键事件。
- 新增（KRC / QRC 逐字歌词）：纯 Rust 实现酷狗 KRC（base64 → XOR → zlib）与 QQ QRC
  （hex → QQ 变体 3DES-ECB → zlib → `QrcInfos` 提取）解密，统一转成行内时间戳增强 LRC，
  复用现有 `char_times` 与 KTV 渲染；酷狗 / QQ 优先拉逐字源、失败回退普通 LRC，
  旧普通 LRC 缓存会被识别并重新拉取；本地 `.krc` / `.qrc` sidecar 也可导入；匹配预览隐藏逐字标签。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
  `cargo test` 202/202 通过、2 项实网 / 抓包样例测试按设计 ignored；
  真实 QQ QRC 样例通过手工 ignored 回归；`cargo build --release` 成功。

## v1.8.0 — 2026-12-16

系统性问题优化（按 P1 → P2 → P1-4 顺序，每步小步提交，已 git init 建基线）：

- 修复（P1-2 配置损坏即清空）：新增 `core/persist.rs`，config / library / 匹配缓存统一
  「写 .tmp → 原子 rename + 保留 .bak」；解析失败先把损坏文件隔离为 `.bad-<时间戳>` 再降级，
  不再静默覆盖收藏与自建列表。
- 修复（P1-1 中文编码）：引入纯 Rust `encoding_rs`；LRC 读取按 BOM 嗅探 → UTF-8 → GBK 回退，
  导入不再用 `from_utf8_lossy` 把 GBK 歌词变成乱码嵌入；ID3v2.3 误标 Latin-1 的中文标签做
  「Latin-1 → GBK」启发式重解码（有防误伤判断）；在线歌词 base64 载荷同样走编码嗅探。
- 修复（P1-3 重扫队列错位）：`rescan` 按曲目路径重映射 current / 播放队列 / 队列来源 /
  已移除集合与游标，映射不到的才失效，不再因下标位移跳错歌。
- 修复（P2 快赢）：`parse_hex` 加 ASCII 校验消除多字节切片 panic；进度条拖动期间只更新显示、
  松手才 seek；音量 / EQ / 歌词偏移滑杆改 500ms 防抖落盘；连续解码失败达到队列长度即停止
  自动跳曲并只提示一次；rodio 补 ALAC 解码；WinHTTP 改读系统 / 浏览器代理并复用会话。
- 变更（P1-4 工程与性能）：导入 / 重扫移到后台线程 + 进度指示，UI 不再冻结；sidecar 搜索
  每批只遍历一次目录树（原 O(n²)）；日志自检改用线程局部 subscriber + 临时目录，不再污染
  仓库 logs/；关闭 eframe 默认 feature（不再编入 wgpu/naga/ash），dev opt-level=1、
  release thin LTO + panic=abort；新增 panic hook 写日志、单实例互斥体、程序化窗口图标；
  修正 README 的失效脚本引用。exe 体积由约 46 MB 降至 27 MB。
- 说明：symphonia 无 Opus 解码器，OGG-Opus 无法通过加 feature 支持；SMTC / KRC 逐字 /
  译文等新功能本轮未做，保持现有能力。

## v1.7.14 — 2026-12-16

- 修复（点击歌手 / 专辑闪退、播放页缺少入口）：
  - 根因是列表仍在 `show_rows` 遍历时，`open_detail` 立即重建 `visible` / `grid`，
    后续行用旧行号索引新列表导致越界 panic。新增 `pending_detail`：绘制中只登记跳转，
    帧首统一执行；表格绘制另用行号快照，彻底消除这类「绘制中改数据源」崩溃。
  - 播放页副标题拆成独立的歌手 / 专辑链接，可点击跳转；跳转时播放页沿原动画收起。
- 修复（队列语义）：
  - 清空队列现在真正停止音频、清空当前曲目、队列、游标与续播信息，不再残留正在播放的歌。
  - 右键移除正在播放的曲目立即停音并清空当前曲目；移除其它曲目只调整队列。
- 修复（自建列表图标）：列表按「新加入置顶」存储，封面原先错误地取 `tracks.last()`（最旧），
  改为取第一条可用曲目，新建列表加入歌曲后立即显示最新封面。
- 变更（歌词引擎重做）：
  - 新增 `core/lyrics::view` 视图模型：当前行字号约 1.8 倍于同行基准、明显大于上下行，
    非当前行随距离缩小/虚化/渐淡；滚动改成临界阻尼弹簧，带速度状态，切歌清零。
  - 当前行增加一层极淡强调色光晕；点击任意可见歌词行跳转对应时间继续保留。
- 变更（背景极光）：新增缓慢横向漂移的极光帘幕（约两分钟一轮），与原有圆形光团叠加，
  背景不再只是几团色斑；帘幕中心/漂移幅度有单测约束，避免又变成快速扫屏。
- 变更（音效框架重做）：
  - 新增统一 `EffectChain`：解码 → 均衡 → 低音 → 混响 → 立体声展宽，阶段顺序与直通规则集中管理；
    音频引擎只包一层，新增效果只改一处。
  - 新增 `EffectId` / 阶段状态元数据与 `StereoWiden`（中置/侧向展宽，单声道与 0% 自动直通）；
    新增立体声展宽滑杆并持久化到 `data/config.toml`。
  - 说明：`Moriafly/SaltPlayerSource` 是发布与文档仓库（含 SaltUI 链接，不含播放器实现源码），
    本次参考其公开 UI 组件与 Salt Player 的已知交互模式，在本项目内用纯 Rust 实现。
- 变更（设置页重做）：改为 7 个分类标签一次只显示一类（音乐库 / 外观与动效 / 播放与队列 /
  音效 / 歌词 / 在线匹配 / 关于）；新增「音效链」阶段状态卡与「歌词」卡（时间偏移、样式入口、重置）。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
  178/178 项单测通过（新增分类页跳转安全、列表最新封面、歌词字号/景深/弹簧、极光帘幕、
  音效阶段与立体声展宽测试）；`cargo build --release` 成功。

## v1.7.13 — 2026-12-16

- 修复（除网易云外其他匹配源没有封面 / 没有信息，根因与隔离）：
  - **封面只有网易云能显示**：`fetch_cover` 的 `Accept` 原先包含 `image/webp`，QQ 音乐、酷狗
    CDN 按内容协商返回 WebP 字节，而项目只编译了 PNG / JPEG 解码器，下载“成功”却每帧解码失败
    并写入 `*.cover.jpg`。现改为只声明 `image/jpeg,image/png` 并校验文件头（只接受 JPEG / PNG），
    写入前同样校验；读取时跳过旧版本遗留的 WebP 缓存（含误嵌入标签的 WebP），使其可被重新匹配覆盖。
  - **QQ 音乐无信息**：移动端搜索改用新 `comm`（ct=11 / cv=1003006）与 `req_1` 包装，返回空列表或
    限流时自动回退桌面 `DoSearchForQQMusicDesktop`。
  - **iTunes 无信息**：`country=CN` 对中文查询返回 0 条，中文查询改为依次尝试中国台湾 → 中国香港 → 美国区域。
  - **Deezer / MusicBrainz 不可用**：两者 API 或封面 CDN 在本地网络超时，移除适配器并由 **酷我**
    替换（搜索 `search.kuwo.cn`、封面 `img4.kuwo.cn`、歌词接口，解析其 JS 字面量响应）；
    设置页与来源列表同步为 QQ / 网易云 / 酷狗 / iTunes / 酷我（歌词再加 lrclib）。
  - 来源隔离保持：每个 `(标签页, 来源)` 独立后台任务、独立节流槽且缓存键含来源，互不覆盖、互不阻塞。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
  170/170 项单测通过；`probe_live_sources` 实网探测 5 个信息源均返回候选，且全部封面以 JPEG/PNG 成功解码。

## v1.7.12 — 2026-12-16

- 修复（匹配信息缺少专辑图片）：
  - 网易云搜索从 `/api/search/get` 改为 `/api/cloudsearch/pc`：旧接口的专辑对象只有 `picId`
    没有 `picUrl`，导致曲目信息永远拿不到封面地址；新接口返回 `al.picUrl`，匹配信息与自动
    匹配都会带上专辑图。
  - 匹配窗口不再只预取第一条候选的封面：选中任意候选（或切换来源后选中项变化）时按需后台
    下载并写回缓存，失败记入失败集合不反复重试；右侧预览新增「封面加载中… / 无封面」占位，
    避免布局跳动。
  - 单曲右键「专辑信息（含封面）」现在同时更新封面；批量自动匹配同样补齐封面。
  - 封面下载支持 HTTP 重定向（WinHTTP 最多跟随 4 跳），CoverArtArchive 等会 307 跳转的
    封面源现在能正常拿到图片。
- 变更（删除来源冷却锁死）：
  - 移除来源冷却机制（`cooldown_until` / `source_cooldown` / 界面「来源冷却 X 秒」提示）：
    QQ 音乐等来源一次 429/403 或业务限流码不再锁死 90 秒，用户可以立即重试；仅保留同一
    来源的最小发送间隔节流，避免瞬间连发。
  - 整库匹配改为按单次结果中的限流信号判断是否提前结束，不再依赖全局冷却状态。
  - 新增回归测试：限流错误后来源仍可立刻执行下一次请求、慢请求不持有排程锁。
- 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
  170/170 项单测通过。

## v1.7.11 — 2026-12-16

- 修复（在线匹配切换标签自动请求网易云 / 点击 lrclib、Deezer 卡死 / MusicBrainz 503）：
  - 卡死根因：`transport::call` 在来源锁内执行网络请求与节流等待，而界面每帧绘制
    `source_cooldown` 也要拿同一把锁；lrclib / Deezer 慢请求或超时会把界面整帧卡住。
    改为**锁只在预约下一发送时刻时短持有**，网络请求与等待都在锁外，冷却读取不再阻塞；
    新增回归测试验证慢请求进行中读取冷却立即返回。
  - 切换「曲目信息 / 歌词」标签不再自动搜索默认源：`MatchPicker::select_tab` 只切换标签、
    恢复该标签上次选择的来源并读取已有缓存，状态提示「点击来源开始搜索」；只有点击来源
    按钮才按需发请求（失败不入缓存，再点即可重试）。
  - MusicBrainz 返回 503（服务器繁忙）时等待 900ms 自动重试一次，仍失败给出
    「MusicBrainz 服务器暂时繁忙（HTTP 503），请稍后重试」的可读提示，不再让用户误以为卡死。
  - 应用非首条候选的曲目信息时，封面下载改为后台线程，信息立即生效；下载完成后自动写入
    封面资产、刷新封面缓存并追加嵌入音频，失败只提示且不影响已应用的信息。
- 新增（学习 Salt Player 的功能与交互，结合本项目实现）：
  - 随机播放：「真随机模式」开关（`shuffle_true_random`），开启后随机模式下每次上一首 /
    下一首都从现有播放队列中随机抽取，避开当前曲目与本次移除项；原加权洗牌队列保留。
  - 歌手 / 专辑分类页：列表行的歌手、专辑文字可点击进入专门页面（标题栏显示「歌手 · 名称」/
    「专辑 · 名称」并带返回按钮），网格视图的专辑标题 / 歌手行同样可点；分类页内仍可搜索与
    切换列表 / 网格，播放队列按分类页当前曲目建立。
  - 歌曲信息编辑：右键曲目新增「编辑歌曲信息…」对话框，修改标题 / 歌手 / 专辑并写入应用内
    `meta.toml` 覆盖（不改原始音频）；自建列表右键新增「重命名列表」。
  - 搜索增强：搜索框支持空格分隔的多关键词，所有关键词都需在标题 / 歌手 / 专辑任一字段命中。
  - 动效：主视图切换加入 0.16s 淡入；队列与音效浮层展开时上滑淡入；匹配窗口打开时淡入并
    轻微上移；编辑信息 / 重命名列表对话框带淡入上移；新增「减弱流光效果」设置，降低极光
    亮度与流速以减少渲染压力。
  - 音效扩展（ENG-008）：在十段均衡器后串联**低音增强**（90Hz RBJ 低架滤波器，0~12dB）与
    **混响**（4 梳状 + 2 全通 Schroeder 网络，干湿混合 0~100%），参数实时生效并持久化；
    新增播放 / 暂停淡入淡出（暂停 0.16s 淡出后再暂停、继续播放与切歌 0.22s 淡入），减少
    爆音与突兀停顿。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    169/169 项单测通过；`cargo build --release` 成功。

## v1.7.10 — 2026-12-16

- 重构（在线匹配内核与界面状态，用户反馈旧框架逻辑混乱）：放弃旧 `net/online.rs` /
  `match_model.rs` / `match_sources.rs` / `match_cache.rs` 单体实现，按职责拆为
  `src/net/online/` 五个子模块，保留全部用户可见功能（自动匹配、匹配窗口、整库匹配、
  单曲右键、纯音乐标记、清除记忆、缓存统计与清空）。
  - `model.rs`：来源 / 查询 / 候选模型；归一化覆盖大小写、常用简繁、全半角、括号标点与
    feat / live 等版本后缀；搜索关键词最多两级回退（清理后「歌名 艺人」→「歌名」）；
    标题 / 艺人 / 专辑 / 时长多维加权评分，缺失字段不扣分，低于 62% 或标题 / 艺人不相似
    不采纳，82% 以上视为高置信度。修正旧版清理版本后缀时混用字节偏移与字符下标、
    中文标题会截错的问题。
  - `providers/`：QQ / 网易云 / 酷狗 / iTunes / Deezer / MusicBrainz / lrclib 各自独立；
    修复 MusicBrainz 把整串关键词塞进 `recording` 字段、lrclib 未用 `track_name` /
    `artist_name` 结构化参数、酷狗歌词把 `status == 200` 误判为失败的问题；
    QQ 移动端接口优先、失败才回退桌面接口，并检查三层业务码；封面走独立下载路径，
    不占用来源冷却（图片 CDN 403 不再锁死整个来源）。
  - `transport.rs`：按来源拆分节流槽，各源互不阻塞（旧实现全局锁串行网络 I/O 会卡界面
    线程）；最小间隔 QQ 1500ms / 网易云·酷狗 750ms / 海外 350ms；仅真限流
    （HTTP 429/403 或业务风控码）登记冷却 QQ 90s / 国内 45s / 海外 30s；
    类型化错误 `MatchError` 取代靠中文文案匹配「冷却 / 风控」。
  - `cache.rs`：歌词缓存与人工搜索映射继续落 `data/match_cache.toml`（version=2），
    兼容旧映射里的中文来源名；纯音乐标记 / 清除记忆 / 统计 / 一键清空接口保持不变。
  - `engine.rs`：信息阶段逐源命中即停，并把命中候选留给歌词阶段复用，不重复搜索；
    纯歌词请求命中缓存时零请求；高置信度候选无歌词直接换源，低置信度最多试 2 条详情；
    歌词详情错误不再被吞成「没有歌词」；单源失败不影响其它来源，只有限流才冷却；
    单测通过可注入的假 Provider 覆盖编排与缓存路径。
  - 界面层：`MatchPicker` 自持收发通道，移除 `picker_tx` / token 等冗余状态；
    `MatchItem` 直接保存来源枚举与匹配度；匹配窗口失败结果不写缓存，再次点击该来源即可
    重试，「重试当前源」在搜索中不重复起线程；应用非首条候选时按需补下封面；
    应用歌词写入歌词缓存、应用信息写入搜索映射；整库匹配遇来源冷却或用户中止会发送
    明确的结束事件，界面不再永久停留在忙碌状态；后台线程异常断开也有兜底提示。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    162/162 项单测通过；`cargo build --release` 成功。

## v1.7.9 — 2026-12-16

- 重构（在线匹配全链路，学习 BetterLyrics / Lyricify-Lyrics-Helper）：
  上一版只减少了开窗扇出，仍存在「自动匹配内重复搜 QQ、业务限流识别有缺口、
  歌词详情错误被吞、缓存不持久、整库匹配遇冷却不刹车」五个问题。
  - 新内核 `net/match_model.rs`：查询词按「标题+艺人+专辑 → 标题+艺人 → 标题」分级回退；
    标题 / 艺人 / 专辑 / 时长多维加权，缺失字段按可用权重归一化；
    归一化覆盖大小写、常用简繁、全半角、括号书名号、feat / live / deluxe 版本后缀；
    字符级编辑距离相似度；低于 60% 不采纳，避免选错曲目后反复重试。
  - 新编排 `net/online.rs`：同一来源一次搜索派生信息与歌词候选，
    只对评分最高的 1 首取歌词详情（低置信度最多 2 次），命中即写持久缓存。
  - 新持久层 `net/match_cache.rs`：`data/match_cache.toml` 保存歌词缓存与人工搜索映射；
    匹配窗口「应用所选」自动记住这次选择，下次同曲直接套用来源与修正后的标题 / 艺人；
    新增「纯音乐」标记与「清除记忆」，设置页可查看条数并一键清空。
  - 新接口层 `net/match_sources.rs`：QQ 改用移动端 POST `DoSearchForQQMusicMobile`
    （Android UA + 完整 comm 参数），失败才回退桌面接口；
    同时检查顶层 / 请求信封 / data 三层业务码，空结果标注疑似风控；
    QQ / 网易 / 酷狗歌词详情错误上抛并登记冷却，不再被吞成「没有歌词」。
  - 网络层 `net/http.rs`：新增 POST；全局请求在锁内串行（消除突发并发）；
    QQ 最小间隔 1500ms / 冷却 90s，国内 800ms / 45s；
    整库匹配每首前检查来源冷却，冷却中立即停止剩余曲目。
  - 界面：匹配窗口显示匹配百分比与来源冷却倒计时；自动匹配把专辑与时长纳入查询。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    137/137 项单测通过；`cargo build --release` 成功。

## v1.7.8 — 2026-12-16

- 修复（QQ 音乐触发访问频率限制）：点击在线匹配瞬间并发搜索全部来源，
  单次开窗最多对 QQ 音乐发出 8 次请求（2 次搜索 + 3 次歌词详情 + 3 次封面预览），
  连续开窗与整库匹配叠加后触发服务端风控。
  - 匹配窗口改为按需搜索：开窗不请求任何源，点到某个源才搜索该源并缓存；
    切回已搜过的源只读缓存。窗口新增「重试当前源」，限流空结果可单独重试。
  - 网络层加全局节流：同源最小间隔（QQ 1200ms / 国内 800ms / 海外 300ms），
    进程内全局串行；识别到 HTTP 429/403 或 QQ 业务码 2001/1004/1006 后，
    该源进入冷却窗口（QQ 60s / 国内 45s / 海外 30s），冷却期内直接返回提示，
    不再发请求。对自动匹配、整库匹配、匹配窗口三种入口统一生效。
  - 预览减负：封面预览 3 张降至 1 张，QQ 歌词详情预览 3 条降至 2 条。

## v1.7.7 — 2026-12-15

- 优化（播放中资源占用，主动提出）：播放状态下 CPU / GPU / 内存持续偏高。
  - CPU：均衡器关闭或全频段 0dB 时走直通，跳过每采样 10 段滤波与软限幅，
    切换时清零滤波器历史；全局样式只在强调色 / 调色板变化时重建，避免每帧
    分配整套 Visuals 并写两次样式锁；缩放值无变化时不重复写入。
  - GPU：虚化歌词的高斯权重改为编译期预计算核，省掉每帧数百次指数运算；
    近乎透明的行直接跳过、远行改用 3×3 轻量核，绘制次数最多降 64%；
    播放页完全展开时跳过被遮挡的主页整页绘制，动画期间仍照常绘制保证不闪。
  - 内存：封面入库时缩到 640px、上传纹理前兜底缩到 1024px，避免原图字节
    与显存常驻；纹理缓存上限 200→64 并同步淘汰取色缓存。
  - 其它：光效圆的方向与颜色按段号缓存，5 圈共用一份；歌词绘制改为借用而非
    每帧整表克隆；快捷键只读取所需布尔量、封面取色命中时不克隆路径。

## v1.7.6 — 2026-12-15

- 优化（播放页过渡统一，用户反馈）：极光两套、首次播放误滑入、收起延迟刷新、播放栏与播放页控件两套。
  - 统一极光：播放栏在展开/收起期间完全让位，只由播放页在插值矩形上画一套；
    两处改为同一时钟 `self.clock`、同一强度 `self.aurora`，底色从 `p.panel`
    按 `t` 插值到播放页底色，交接帧颜色连续，展开即「长大」、收起即「缩回」。
  - 首次播放：`start_track` 用 `was_empty` 判定首次载入，极光进度直接落位为 1，
    不再把启动恢复点的第一次点播误当成切歌滑入。
  - 收起刷新：展开/收起改为 0.72 秒固定步长推进，到点立即 `zoom = target` 并切回
    主页视图；覆盖层、控件让位、重绘判据统一到 `zoom > 0` / `zoom != target`，
    取消指数逼近拖尾，不再出现「页面收好还要等一拍」。
  - 控件与封面：中段/右段继续复用主页同一套函数；舞台大封面从播放条小封面的
    真实位置按 `t` 插值放大，收起沿原路缩回。只有封面参与飞行；
    底栏左段的收起按钮与曲目信息固定在原位（随展开进度淡入淡出），不随封面起飞。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    120/120 项单测通过（新增首次播放、固定步长落位、封面飞行端点三项）；
    `cargo build --release` 成功。

## v1.7.5 — 2026-12-15

- 修复（歌词误嵌入，用户反馈）：为什么嵌入歌词全是《红尘客栈》。
  - 根因：`core/library.rs` 的 `find_sidecars` 打分把「同目录」直接加 50 分，
    且分数 >0 即采纳。源文件夹里只要有任何一份歌词，就会在导入每首歌时被当成它的歌词嵌入。
  - `library.rs` 新增 `name_relevance` / `cover_relevance`：文件名必须真实相关
    （全名 → 去序号 → 标题 → 标题前缀，容忍省略歌手）才有准入分，
    同目录 / lyrics 目录只作加权，无关文件一律不采纳；封面同样处理。
  - 新增回归测试：同目录只有一份无关 `.lrc` 时不得采纳、同名（省略歌手）仍能匹配。
  - `embed.rs` 修复清空歌词分支未标记变更导致不写盘的 bug；清空只读回为 `None`。
  - `artifacts.rs` 新增 `clear_lyrics`（内嵌 + 外置 `.lrc` + 应用内存储一起清）。
  - 曲库列表右键新增「清除此歌歌词」，已中招的歌曲可清除后重新匹配 / 重新导入。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    116/116 项单测通过；`cargo build --release` 成功。

## v1.7.4 — 2026-12-15

- 优化（动效手感，用户反馈）：极光移动过快、播放页展开/收起时按钮闪动、收起后主页只剩空框架。
  - `theme.rs` 降低光团漂移、呼吸与封面边缘光晕频率，横向入场距离从 1.08 倍区域宽收至 0.92 倍；
    新增纯常量 `AURORA_TRAVEL_RATIO` 并让单测随规则联动。
  - `app/mod.rs` 把切歌极光改为固定时长线性推进（横向 3 秒、四面汇聚 3.4 秒），
    缓动仍由绘制端承担，避免指数逼近造成起步过猛。
  - 播放页展开/收起改用 `ease_in_out`，缩放速率从 9.5 降到 3.2，前后都放缓。
  - 新增 `body_view()`：播放页动画期间主页继续绘制进入播放页前的视图（如设置页），
    侧栏选中态同步，不再先露出空卡片。
  - `player_bar.rs` 抽出唯一的底栏控件绘制：主页播放条与播放页底栏共用同一套
    `draw_bar_transport` / `draw_bar_tools`，任一帧只画一套按钮、进度条与音量滑杆；
    删除 `playing_view.rs` 中重复的 `draw_page_controls`。
  - 设置页「切歌极光：四面汇聚」说明同步改为“缓缓飞来”。
  - 验证：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过；
    114/114 项单测通过；`cargo build --release` 成功。

## v1.7.3 — 2026-12-15

- 优化（动效，用户反馈）：切歌极光瞬切、播放页展开收起时主页黑屏闪出、播放栏控件闪动。
  - `theme.rs` 抽出极光光团绘制，新增 `aurora_transition`：默认横向滑动（下一曲旧极光左出、新极光右进，
    上一曲反向），设置开启「四面汇聚」后新极光从上/右/下/左飞入并渐变替换旧极光；两套效果都用缓入缓出。
  - `config.rs` 新增 `aurora_converge`（默认关闭），设置页外观区加入开关；`app` 在载入新曲目时保存新旧配色、
    方向与进度，约 0.5 秒走完，播放栏和全屏播放页共用。
  - 播放页覆盖层下方始终绘制主页，收起动画结束前不再撤掉内容；透明挡板让动画期间主页控件不可点，
    播放页控件仍优先交互。播放页底部控件从过渡最初就可见，不再等 zoom 到 0.35 才淡入。
  - 验证：缓动与左右滑行位移写成纯函数并加单测（112/112 通过），clippy 0 告警，release 重编译并启动冒烟通过。

## v1.7.2 — 2026-12-15

- 修复（路径可搬迁，用户反馈）：发布版日志此前无条件用了编译期 `CARGO_MANIFEST_DIR`，
  会把日志写回开发目录；配置 / 资料库里的曲库路径也是绝对路径，整个文件夹搬走后仍指向旧位置。
  - `paths.rs` 成为唯一路径来源：发布版根目录 = exe 所在目录，新增 `log_dir()` / `artwork_dir()` /
    `ensure_app_dirs()`，启动时一次建齐 `data/`、`data/artwork/`、`logs/`、`music/`。
  - `logging.rs` 改用 `paths::log_dir()`；`fonts.rs` 用 `include_bytes!` 内嵌 Noto Sans SC，
    不再依赖开发机上的 `assets/fonts/`，exe 同级的可选外部字体只作覆盖。
  - `config.rs` / `store.rs` 记录写入时的应用根，加载时把应用内路径重定位到当前根目录并立即落盘；
    保存时压成相对路径。覆盖曲库目录、续播曲目 / 队列、喜欢、最近播放、自建列表、链接曲目与播放热度键；
    用户自选的应用外曲库保持绝对路径不变。
  - 验证：110 项单测全绿、clippy 0 告警、release 重编译；把 exe 与旧配置复制到临时目录并连续搬迁两次，
    日志 / 配置 / 资料均落在新目录，开发日志大小不变，字体仍加载为内嵌版本。
  - 代价：字体内嵌使发布 exe 从 29 MB 增至 45 MB，换来单文件可独立部署。

## v1.7.1 — 2026-12-15

- 优化（工程结构，无功能变更）：按用户第十六轮反馈整理项目目录与代码组织。
  - `src/` 由 26 个平铺模块改为五层目录：`core/`（领域）、`media/`（媒体资产）、`net/`（网络）、
    `ui/`（基础绘制）、`app/`（界面）；根 `mod.rs` 统一重导出，业务代码仍用 `crate::<模块>` 短路径。
  - 拆分 3692 行的 `app.rs` → `app/mod.rs`（2634 行）+ `state.rs` + `matching.rs` + `helpers.rs`；
    单文件规模下降，视图子模块通过 `use super::*` 保持不变。
  - clippy 59 条告警清零：自动修复 45 条，手改 14 条（死分支、冗余 Option、while-let、
    Option 解构；绘制基元的 8 参数签名加带说明的 allow）。`cargo fmt` 全量统一。
  - 根目录整理：`data/` 中的临时截图脚本移入 `tools/`；40 张调试截图归入 `tools/screenshots/`；
    `.gitignore` 按「构建产物 / 运行时数据 / 开发产物」重写；`.backup/`、`music/` 用户数据未动。
  - 验证：`cargo check`/`clippy` 无告警，`cargo test --release` 102/102 通过，release 重编译成功。

## v1.7.0 — 2026-12-15

- 新增（v0.9.0）：按用户第十五轮反馈，新增 ENG-003 ~ ENG-006（见 REQ-001 4.22 节）。
  - `library.rs`：曲库平铺化——新导入歌曲直接放 `music/` 根目录，命名「歌曲名-歌手.ext」；同名内容不同追加 ` (2)` 序号（界面不显示），MD5 相同则跳过；源文件 MD5 记录在 `data/artwork/`，避免嵌入改字节后重复导入。`find_sidecars` 递归查找嵌套目录里的歌词 / 封面，作为后续复杂目录结构的扩展点。
  - `embed.rs`（新）：纯 Rust 嵌入，用已有 lofty 写 `USLT`/`UNSYNCEDLYRICS`/`©lyr` 歌词与 `APIC`/Vorbis Picture/`covr` 封面；幂等、WAV 降级到注释 + 外置封面。
  - `library.rs::import`：导入复制完成后立即嵌入源文件夹里的歌词 / 封面，失败降级为外置 sidecar。
  - `app.rs`：在线匹配窗口点「应用所选」及批量 / 单曲匹配确认后，同步把歌词 / 封面嵌入音频标签。
  - `artifacts.rs`：曲库内封面改为单曲专属 `<歌名>.cover.jpg`，读取优先「应用内 → 内嵌 → 外置」；不写回导入前目录。
  - `md5.rs`（新）：自包含 MD5，仅用于去重，无新依赖、无外部工具。
- 测试：102 项全部通过（新增 MD5 标准向量、序号去重、嵌套 sidecar、真实音频嵌入往返、真实导入 + 再导入去重）；`cargo check` / `cargo build --release` 无警告。
- 版本：软件 0.8.9 → 0.9.0，文档 v1.6.9 → v1.7.0。
- 原因：用户反馈曲库目录不直观、希望按歌名-歌手平铺 + 序号去重，并要求在导入与在线匹配确认时把歌词/封面嵌入音频，尽量纯 Rust 实现（已确认完全可行，无需第三方方案）。

## v1.6.7 — 2026-12-15

- 新增（v0.8.7）：按用户第十四轮反馈，新增 UI-080 ~ UI-083（见 REQ-001 4.19 节）。
  - `app/playing_view.rs`：播放页改为 QQ 音乐式布局——宽窗口左侧大封面（跟随窗口尺寸，居中垂直）、右侧「标题 + 左对齐歌词」竖排为一组；窄窗口退回上下排；音乐信息上移到歌词列顶部，不再悬在窗口顶。
  - `lyrics.rs` / `theme.rs` / `app/playing_view.rs`：歌词支持增强 LRC 行内 `<mm:ss.cc>` 逐字时间轴；有逐字轴时当前行做 KTV 逐字染色，没有时整行高亮、不启用 KTV；已播放 / 未播放行随距离渐隐，上下边缘平滑淡出。
  - `online.rs`：新增 `candidates` / `lyric_candidates` 候选列表 API，iTunes / Deezer / MusicBrainz / lrclib / 网易云均可返回多条候选及其信息 / 歌词正文。
  - `app.rs` / `app/match_view.rs`：新增在线匹配独立窗口——右键歌词区（或曲目右键 → 在线匹配 → 选择匹配结果）弹出；可切换「曲目信息 / 封面」与「歌词」标签、切换 iTunes / Deezer / MusicBrainz 源；左侧候选列表、右侧预览封面 / 标题 / 歌手 / 专辑 / 来源 / 歌词正文，用户选中后点「应用所选」才写入。
- 测试：71 项全部通过（新增 2 项逐字时间轴解析测试）；实机验证最大化布局、歌词左对齐渐隐、在线匹配窗口切换标签 / 源、候选预览与 × 关闭。
- 截图：新增 `docs/screenshots/v0.8.7-playing.png`、`docs/screenshots/v0.8.7-playing-max.png`、`docs/screenshots/v0.8.7-online-match.png`。
- 版本：软件 0.8.6 → 0.8.7，文档 v1.6.6 → v1.6.7。
- 原因：用户反馈最大化播放页布局奇怪、歌词缺渐隐与 KTV、在线匹配需要独立窗口并让用户自选结果。

## v1.6.6 — 2026-12-14

- 调整（v0.8.6）：按用户第十三轮反馈，新增 UI-078 ~ UI-079（见 REQ-001 4.18 节）。
  - `app/playing_view.rs`：播放页底部控件改用与主页播放条完全相同的矩形（`full` 内缩 GAP、高 PLAYER_H），不再由 `safe` 内缩推导；进度条、音量条、喜欢/模式/上下曲/播放/静音/均衡器/队列的左右与高度坐标与主页一一对应，实机测量各按钮中心像素一致。舞台底边上移到控制区上方 8px。
  - `app/settings_view.rs`：均衡器浮层去掉卡片上方单独一行的「关闭」文字按钮，改为在卡片内部右上角叠加 × 图标按钮（Hit 24px、图标 14px），不再跑到窗口外面；点 × 关闭、点外部/Esc 关闭均保留。
- 测试：69 项全部通过；实机验证主页/播放页播放圆中心 (682,737)、进度条行 y=767、各按钮横坐标完全一致；点击卡片内 × 正常关闭均衡器。
- 截图：新增 `docs/screenshots/v0.8.6-player-bar.png`、`docs/screenshots/v0.8.6-playing.png`。
- 版本：软件 0.8.5 → 0.8.6，文档 v1.6.5 → v1.6.6。
- 原因：用户反馈播放页控件与主页播放栏仍有视觉差，均衡器关闭按钮位置在窗口外面。

## v1.6.5 — 2026-12-14

- 调整（v0.8.5）：按用户第十二轮反馈，新增 UI-074 ~ UI-077（见 REQ-001 4.17 节）。
  - `app/player_bar.rs`：播放栏图标再次整体放大（喜欢 26 / 模式 26 / 上下曲 30 / 静音 27 / 均衡器 26 / 队列 28 / 封面箭头 26），红色播放圆盘仍为 50px、圆内白色播放/暂停图标放大到 32；命中区同步放大并调整模式/喜欢间距避免重叠。
  - `app/settings_view.rs`：均衡器浮层改到底部右侧锚定，下沿停在播放栏上方 12px，贴近播放栏；点外部/Esc 关闭不变。
  - `app/player_bar.rs`：撤回 UI-073 的整块高亮，只保留专辑封面响应悬停/点击打开播放页；歌名与歌手区域不再被整块选中、也不触发展开。
  - `app/playing_view.rs`：`draw_page_controls` 直接复用播放栏的分段宽度、图标尺寸与按钮排列（左收起+歌名歌手 / 中喜欢+模式+上下曲+播放+进度 / 右静音+音量+均衡器+队列），播放页原先的三段独立布局被替换；保留极光透明叠色与白色薄纱悬停。
- 测试：69 项全部通过；实机验证歌名悬停零像素变化、点击歌名不进入播放页、点击封面进入播放页、均衡器浮层贴近播放栏、播放页与播放栏同款布局。
- 截图：新增 `docs/screenshots/v0.8.5-player-bar.png`、`docs/screenshots/v0.8.5-playing.png`。
- 版本：软件 0.8.4 → 0.8.5，文档 v1.6.4 → v1.6.5。
- 原因：用户反馈图标仍偏小、均衡器窗口离播放栏太远、歌曲信息整块选中不符合预期、播放页操作栏布局难看。

## v1.6.4 — 2026-12-14

- 调整（v0.8.4）：按用户第十、十一轮反馈，新增 UI-068 ~ UI-073（见 REQ-001 4.16 节）。
  - `app/playing_view.rs`：播放页底部三段内容改为共享同一条横向中线——左段（收起 / 歌名歌手 / 喜欢）与右段（静音 / 音量 / 均衡器 / 队列）以 `mid_y` 对齐，中段控制行 + 进度条整体在栏内垂直居中（`cy` / `bar_y` 由中线推导）。
  - `theme.rs` + `app/player_bar.rs` + `app/playing_view.rs`：极光回退 v0.8.2 增强前（去掉强度参数与放大光团/铺主色底，`boost` 恢复 74/58、半径恢复无强度因子）；播放栏的喜欢移到中段传输区左端（红框位置），静音紧贴音量条左侧。
  - `app/player_bar.rs`：音量条与队列之间新增均衡器按钮（复用 `eq_open` 浮层）；播放栏图标全部放大，红色播放圆盘尺寸不变、圆内白色播放/暂停图标放大；左侧信息块整块（封面 + 歌名 + 歌手）统一悬停高亮，点击任意位置均可打开播放页。
- 测试：69 项全部通过；实机验证均衡器浮层从播放栏打开、悬停歌名整块高亮、点击歌名进入播放页、播放页三段中线误差 ≤ 2px。
- 截图：新增 `docs/screenshots/v0.8.4-player-bar.png`、`docs/screenshots/v0.8.4-playing.png`。
- 版本：软件 0.8.3 → 0.8.4，文档 v1.6.3 → v1.6.4。
- 原因：用户反馈播放页左右两段未相对横向中线对齐、播放栏极光增强后效果变差、喜欢/静音位置需调整、红框处缺均衡器、图标偏小、打开播放页只有封面有反应。

## v1.6.3 — 2026-12-14

- 调整（v0.8.3）：按用户第九轮反馈，新增 UI-067（见 REQ-001 4.15 节）。
  - `app/playing_view.rs` 的 `draw_page_controls` 改为按左右两端锚定：最左收起 + 歌名/歌手 + 喜欢（`left_end`），最右队列 / 均衡器 / 音量条 / 静音（`right_start`），中段由两者计算，左右各留 12px 空白。
  - 喜欢点击区移到文字右侧；静音点击区紧贴音量滑杆左缘（间距 2px）；队列 24px、均衡器 24px、静音 22px、上下曲 26px、播放模式 23px、喜欢 22px、收起 28px 图标，命中区同步放大。
- 测试：69 项全部通过；实机验证喜欢与静音在新位置可点击生效、队列与均衡器位于最右。
- 截图：新增 `docs/screenshots/v0.8.3-playing.png`。
- 版本：软件 0.8.2 → 0.8.3，文档 v1.6.2 → v1.6.3。
- 原因：用户反馈按钮位置不对、喜欢与静音位置需调整、多个图标偏小、收起图标太小、两端需留白。

## v1.6.2 — 2026-12-14

- 新增 / 修正（v0.8.2）：按用户第八轮 3 条反馈，新增 UI-064 ~ UI-066（见 REQ-001 4.14 节）。
  - 播放页：`app/playing_view.rs` 操作栏高度改为 `PAGE_CONTROLS_H = 100`，收起按钮去实底，`fade` 改为按原 alpha 相乘（修复 `hover_wash` 被替换成 255 的不透明黑圆），悬停统一白色薄纱；`app/queue.rs` 播放页浮层底边停在操作栏上方，不遮挡按钮。
  - 队列持久化：`config.rs` 新增 `last_queue`，`app.rs` 启动时还原队列与游标、来源顺序，`persist_position` 在退出 / 暂停 / 5 秒快照时写入队列路径；补充 `Collection::key/parse` 单测。
  - 极光：`app/player_bar.rs` 用主色铺底、强度 2.1；`theme.rs` 光团半径随强度放大。
- 测试：69 项全部通过；实机验证悬停不发黑、队列浮层不遮挡、重启队列仍为 7 首、播放栏彩色极光。
- 截图：新增 `docs/screenshots/v0.8.2-*.png`。
- 版本：软件 0.8.1 → 0.8.2，文档 v1.6.1 → v1.6.2。
- 原因：用户反馈播放页操作栏难看且按钮位置不对、收起按钮触碰发黑、队列浮层遮挡操作按钮、重启队列清空、主页播放栏极光过淡。

## v1.6.1 — 2026-12-14

- 新增 / 修正（v0.8.1）：按用户第七轮 4 条反馈，新增 UI-060 ~ UI-063（见 REQ-001 4.13 节）。
  - 列表隔离：`app.rs` 新增 `is_current_in_scope`，曲库行与网格封面据此显示当前曲目；播放态只属于 `queue_scope` 对应的集合。
  - 播放页：`app/playing_view.rs` 的 `draw_page_controls` 改为与主页播放栏同款三段布局（左收起按钮+信息、中走带+进度、右喜欢/音量/队列/均衡器），去掉歌词跑马灯。
  - 歌词命中：淡出到不可见的歌词行不再注册 `interact`，命中区与歌词矩形取交集，不再遮挡标题与控制栏。
  - 续播：`toggle_play` 先取 `resume_pos` 再载入曲目；新增 `persist_position` 在暂停、5 秒周期与 `on_exit` 时落盘进度；配置增加 `last_scope`，重启后播放高亮回到原列表，恢复曲目不再被误设为「选中」。
- 测试：68 项全部通过；实机验证跨列表高亮隔离、新走带条、透明歌词点击、正常退出后精确续播。
- 截图：新增 `docs/screenshots/v0.8.1-*.png`。
- 版本：软件 0.8.0 → 0.8.1，文档 v1.6.0 → v1.6.1。
- 原因：用户反馈播放高亮串列表、播放页操作栏与主播放栏不一致、隐藏歌词仍抢点击、重启不能从上次位置继续。

## v1.6.0 — 2026-12-14

- 重做 / 调整（v0.8.0）：按用户第六轮 6 条反馈，新增 UI-054 ~ UI-059（见 REQ-001 4.12 节）。
  - 队列：`app.rs` / `app/queue.rs` 合并随机与列表两套队列为唯一 `play_queue` + 游标 + 来源列表；跨列表点播重建本轮队列，模式切换只重排当前队列，随机模式一轮结束重新洗牌，队列双击仍只定位。
  - 播放页：`app/playing_view.rs` 底部改成仿 QQ 音乐透明走带条（信息 / 模式 / 上下曲 / 播放 / 音量 / 均衡器 / 队列 / 收起 + 独立进度行）；标题栏去掉半透明条，封面去掉矩形投影并把环形光晕改为五环渐隐，整窗极光不再割裂。
  - 均衡器：设置页移除音效卡片，播放页新增入口与浮层（`draw_eq_popup` / `draw_eq_panel`），点外部或 Esc 收起。
  - 曲库：封面缩略图内叠播放/暂停按钮，单击切换播放；封面外单击选中、双击播放；网格封面单击即播放/暂停。
  - 路径与删除：默认曲库固定为应用根目录 `music`，旧上级目录路径自动迁移；`perform_delete` 改为永久删除音频文件，取消 `data/trash` 回收站，确认文案与提示同步。
- 测试：68 项全部通过（无新增算法模块，行为改动以截图与手动操作验证）。
- 截图：新增 `docs/screenshots/v0.8-*.png`。
- 版本：软件 0.7.2 → 0.8.0，文档 v1.5.2 → v1.6.0。
- 原因：用户反馈随机与队列关系混乱、播放页底部像卡片且缺均衡器入口、背景有拼接框、播放按钮应在封面内、默认曲库路径错误、删除文件不应进回收站。

## v1.5.2 — 2026-12-14

- 新增 / 修正（v0.7.2）：按用户第五轮 3 条反馈调整，新增 UI-051 ~ UI-053（见 REQ-001 4.11 节）。
  - `config.toml` 新增 `scale_with_window`（默认 `false`），设置页「外观」加开关；`theme::apply_viewport_scale` 接收开关参数，关闭时把 `zoom_factor` 复位为 1.0，字号与布局保持固定，开启时才按 1240×800 基准缩放。
  - 随机播放新增 `shuffle_scope`：跨集合双击点播时以新列表为范围重建随机队列并把点播曲目置顶；单纯切列表/上一首/下一首仍不换队列，队列内双击也仍不重排。
  - 队列浮层记录上一帧实际矩形，左键点击浮层外部自动收起；队列图标的点击用守卫标记放行，避免「打开同一帧被判为外部点击」。
- 测试：67 → 68 项（新增 zoom 关闭时复位单测，配置兼容与往返用例覆盖新字段）。
- 版本：软件 0.7.1 → 0.7.2，文档 v1.5.1 → v1.5.2。
- 原因：用户反馈窗口放大后字号不应默认跟着变、随机模式在别的列表双击时队列没跟着换、队列浮层点外部不会自动关闭。

## v1.5.1 — 2026-12-14

- 修正（v0.7.1）：按用户第四轮 11 条反馈做细节修正，新增 UI-040 ~ UI-050（见 REQ-001 4.10 节）。
  - 播放页：光晕不再裁到 `stage`，修掉左上灰色矩形；投影改在光晕之前绘制；极光新增 `strength` 参数（页面 1.45 / 播放条 1.0），浅色不再被厚白纱冲淡。
  - 光晕：`edge_glow` 从四边 + 四角共八团圆形光斑改为单个环形 mesh，四边色按角度连续插值并整圈呼吸；浅色下略压暗以和背景区分。
  - 自适应：`theme::apply_viewport_scale` 按窗口尺寸设置 `zoom_factor`（1240×800 基准，0.82~1.65），字体与布局同步缩放；播放页歌词行高/字号由区域高度推导。
  - 队列：切集合/搜索/排序不再清空队列；新增稳定 `list_queue` + `list_queue_scope`；队列里双击走 `play_index_in_queue`，不插播、不重排、不重建；移除也同步从两种队列中删除。
  - 自建列表：拖动时行上浮 + 投影 + 强调描边 + 抓取光标，目标行有插入指示线；右键改「批量管理列表」，支持勾选/全选/批量删除，移除「批量管理曲目」误入口。
  - 设置：在线匹配删除「当前曲目」整组按钮，只保留列表批量匹配；单曲匹配保留在右键菜单。
  - 播放页底部：新增左下歌名/歌手与右下「收起播放页」按钮，标题栏箭头保留。
  - 浅色：`soft_shadow` 修复原先写死 alpha=46 的问题，调用方的 alpha 生效；主内容卡片投影降到 12/6px、描边 alpha 7，与导航/播放条一致。
- 版本：软件 0.7.0 → 0.7.1，文档 v1.5.0 → v1.5.1；截图更新为 `docs/screenshots/v0.7.1-*.png`。
- 原因：用户反馈播放页灰底与极光不明显、字号不随窗口、换列表时队列被换、队列双击重新打乱、列表拖拽无提起感、右键批量管理对象错了、设置里当前曲目多余、光圈是几团拼的、播放页缺曲目信息与收起入口、白天主卡片阴影过重。

## v1.5.0 — 2026-12-14

- 新增（v0.7.0）：按用户第三轮 15 条反馈做交互与观感精修，仍不引入任何外部 UI 库；新增 UI-025 ~ UI-039 共 15 条需求（见 REQ-001 4.9 节）。
  - 图标：`icons.rs` 全量重绘为 24×24 矢量栅格（20 单位内容区 / 1.7 单位线宽），绘制时按目标 rect 等比缩放，修掉「图标大小与所在位置不匹配」；补齐排序、队列、音效、拖拽、选择等图标。
  - 字体：内置 Noto Sans SC（SIL OFL 1.1）常规 + 粗体，新增 `fonts.rs`，用独立 `FontFamily::Name("ui-bold")` 实现真正加粗；加载前做 sfnt 魔数与表目录越界校验，缺文件自动退回系统中文字体；标题、表头、曲名、卡片标题按层级用粗体。
  - 文字位置：搜索框、表头、导航、设置卡片统一 `Align2` 垂直居中，去掉累积偏移与已弃用的 `vertical_align`。
  - 排序：`sort.rs` 支持点击表头按标题 / 艺术家 / 专辑升降序，默认标题升序并持久化；明确不提供按时长排序；曲库改为单击选中、双击播放。
  - 随机播放：`shuffle.rs` 用播放热度为主权重、叠同歌手 / 同专辑 / 冷门曲目因子的加权抽选一次性生成随机队列，之后顺序播放；`ShuffleInsert` 三档策略（默认立即插播），设置页可调。
  - 队列：`app/queue.rs` 新增 392×480 `egui::Area` 浮层，播放条与播放页共用入口，点外部或再点图标收起；双击播放、右键移除、全选、右上角清空；播放页删除「歌词/队列」切换，两处工具栏删除设置图标。
  - 自建列表：独立滚动区与固定底部设置互不干扰；悬停/选中动效、拖动排序、右键自定义图标 / 批量管理 / 删除、多选批量删除；`icon` 为空时取最新曲目封面；右键曲目「加入自建列表 ▸」改为悬停展开可滚动子面板。
  - 导入与落盘：`library.rs` 按「艺术家 - 专辑」建文件夹并连同 lrc / 图片一起复制；`artifacts.rs` 把在线同步资产统一放到 `data/artwork/`（链接曲目）或曲目所在专辑文件夹，不写回导入前目录；设置页 `ImportMode` 支持复制 / 链接两种。
  - 在线匹配：`online.rs` 扩展到 iTunes、Deezer、MusicBrainz + CoverArtArchive（封面/信息）与 lrclib、网易云（歌词），逐源回退；设置页支持「整库匹配 / 只补封面 / 只补歌词」与当前曲目四档，串行 0.7s 限流、进度与中止；右键曲目「在线匹配 ▸」可单独匹配。
  - 音效：`effects.rs` 用 RBJ biquad 公开算法实现 10 段均衡器、前置增益与 tanh 软削波，接入 rodio `Source` 链；7 组预设，设置页逐段可调并实时下发，写入 `config.toml`。
  - 取色与光晕：主色分桶强制色差下限，封面四边各取代表色并在过近时做 HSL 偏移；`for_theme(dark)` 按明暗调整饱和度/亮度；`theme::edge_glow` 四边颜色渐变 + 呼吸，`aurora` 同步加强。
  - 浅色与圆角：内容卡片描边 alpha 降到 18、投影改极淡柔光；圆角收敛为卡片 14 / 控件 10 / 小控件 8 / 播放条 18，窗口与菜单跟随卡片。
- 修正：
  - `UiBuilder::new()` 默认盐同为 `"child"`，导航 / 主内容 / 播放条三个子 Ui 共用 `scope_id`，导致 `ScrollArea` 持久 ID 与自动控件 ID 同帧撞车、界面出现红色调试框；为每个作用域与每个 `ScrollArea` 加独立 `id_salt`。
  - `widgets::slider_row` 用 `ui.scope_id().with("slider_row")` 作 ID，十段均衡器 10 个滑杆互相冲突；改用 `ui.next_auto_id()`。
  - `Context::run` 在 egui 0.38 已改名，图标单测改用 `run_ui` 并显式清空 `textures_delta`，避免 epaint Drop 时 panic。
- 新增模块：`fonts.rs`、`artifacts.rs`、`sort.rs`、`shuffle.rs`、`effects.rs`、`app/queue.rs`；新增资产 `assets/fonts/NotoSansSC-{Regular,Bold}.otf`。
- 测试：35 → 67 项（新增排序、加权随机、均衡器响应、封面四边取色与主题映射、滑杆/ID、多源匹配评分、资产落盘规则、导入专辑文件夹、链接模式等用例）。
- 版本：软件 0.6.0 → 0.7.0，文档 v1.4.0 → v1.5.0；截图更新为 `docs/screenshots/v0.7-*.png`。
- 原因：用户逐项反馈图标尺寸失配、字体与文字位置不符现代审美、缺排序与真随机策略、自建列表滚动/批量/交互、导入与同步落盘混乱、播放页与队列栏位置、需要开源音效、取色效果差、白天边框突兀。

## v1.4.0 — 2026-12-14

- 调整（v0.6.0）：按用户 11 条反馈做第二轮重构，仍不引入任何外部 UI 库（图标全部手绘）。
  - 窗口：标题改为「韵律Music」；`with_decorations(false)` 去掉系统标题栏，自绘 44 px 标题栏（应用标记 + 名称 + 收起侧栏 + 最小化/最大化/关闭，拖动区双击最大化，四边四角自带缩放热区）；启动后用 DWM 补 Win11 圆角。
  - 分区：删掉导航右边线与播放条上边线，改「背景 + 16 px 圆角内容卡片 + 92 px 浮动播放条 + 极淡投影」的层次（UI-016）。
  - 主题：新增 `ThemeMode`（夜晚 / 白天 / 跟随时间）与 `Palette::light()`；跟随时间每帧读取本地小时，19:00 变暗、07:00 变亮，切换有 0.28s 过渡（UI-017）。
  - 播放条：左侧信息块在播放时显示当前歌词，`LRC` 逐字染色并跟随滚动（长句自动横向跟随），悬停切回歌名/作者，整块可点进播放页；背景用封面主色做极光，播放渐亮、暂停渐缓熄灭（UI-018/UI-019）。
  - 播放页：铺满整窗（含标题栏区域），从播放条位置放大进入、反向缩回；导航与浮动播放条不再出现，走带控件移入页面底部；参照 QQ 音乐重排，传输图标加大加亮（UI-020/UI-021）。
  - 导航：去掉「正在播放」，新增「最近播放」「我的喜欢」与自建列表（右侧 + 新建，右键曲目加入）；标题栏按钮可把侧栏收起为纯图标，状态持久化；点应用标记回音乐库（UI-022/UI-023）。
  - 曲库与播放：`store.rs` 统一持久化喜欢 / 最近播放 / 自建列表 / 在线元信息覆盖；启动可恢复上次曲目与进度（设置内可关），不自动出声。
  - 音乐库：首次启动在应用根目录创建 `music/`，支持把文件/文件夹拖进窗口或填路径导入（复制到音乐库，不移动原文件），无标签文件回退到「标题 - 艺术家」文件名并估算时长（UI-024）。
  - 在线匹配：新增 `net.rs`（WinHTTP，无 TLS 依赖）与 `online.rs`，用 iTunes Search 取封面与专辑信息、网易云公开接口取歌词；后台线程执行不阻塞界面，封面写 `<stem>.cover.jpg`、歌词写同名 `.lrc`，只改本地文件与显示覆盖，不改音频标签（UI-024）。
  - 绘制：`radial_glow` 从「几十层同心圆」改为三角扇顶点色插值，修掉浅色主题下极光的颗粒噪点；封面改用 `egui::Image` 圆角绘制。
  - 修正：行内小控件（心形）会抢走行 hovered 判定，导致图标逐帧闪烁并偶发点击无效，改用 `rect_contains_pointer` 并把命中区常驻；滚轮平滑动画在低频重绘下只滚 1~2 px，改为「收到滚轮后 0.8s 内保持 60fps」。
- 新增：`paths.rs`（调试=仓库根 / 发布=exe 目录）、`store.rs`、`net.rs`、`online.rs`、`wnd.rs`；`app.rs` 拆为 `app/{nav,library_view,player_bar,playing_view,settings_view,titlebar}.rs`。
- 测试：14 → 35 项（新增昼夜边界、主题插值、主色提取、URL 编码与解析、最近播放去重、列表命名、导入复制、文件名拆分等用例）。
- 版本：软件 0.4.0 → 0.6.0，文档 v1.2.0 → v1.4.0。
- 原因：用户逐项反馈窗口标题、原生标题栏、分隔线突兀、缺明暗主题、播放条信息与背景、播放页全屏化与视觉、导航结构、收起与记忆、音乐目录与在线补全。

## v1.2.0 — 2026-12-14

- 重做（v0.4.0）：整体视觉与布局重构，不引入任何外部 UI 库（图标仍为几何手绘）。
  - 骨架改为「底部播放条横贯整窗 + 左侧 232 px 导航 + 主内容区」，全部用 `egui::Panel` 显式占位；窗口默认 1200×760、最小 900×600，并按显示器尺寸自动收敛（修掉「默认窗口大于屏幕导致播放条被挤出可视区」）。
  - 曲库页不再在右侧挂空的播放面板：列表占满宽度，表头与行共用同一套列坐标（修掉列错位），文本统一省略裁剪。
  - 播放详情页重做：左侧大封面（径向光晕 + 柔和投影）、右侧「歌词 / 队列」分段切换，歌词按小数行号平滑滚动、上下渐隐。
  - 底部播放条重做：三区绝对定位（曲目信息 / 走带与进度 / 音量与设置），传输控件严格对称，窄窗口下自动收起音量滑杆。
  - 新增网格视图（UI-004）：按专辑聚合、封面卡片、悬停播放；状态持久化到 `config.toml`。
  - 设置页重做：卡片式分组（音乐库 / 外观 / 播放 / 歌词 / 关于），强调色为四色色卡，默认播放模式为分段控件。
- 实现（v0.4.0）：UI-003 悬停操作、UI-008 主题强调色、UI-009 留白与投影、UI-010 平滑歌词、UI-011 歌词偏移、UI-012 快捷键、UI-013 静音记忆、ENG-002 用户提示分级（新增右下角浮动提示，6 秒自动消失）。
- 新增：`src/widgets.rs` 通用控件层（图标按钮、文字按钮、分段控件、滑块、卡片、空状态），`theme.rs` 增加渐变 / 光晕 / 投影 / 省略文本等绘制工具。
- 修正：`theme::accent_alpha` 改用非预乘构造，使其语义与测试一致（透明度取值正确，不再出现颜色偏暗）。
- 调整：软件版本号 0.1.0 → 0.4.0，与界面标注一致；测试数 9 → 14（新增主题色/配置兼容性用例）。
- 原因：用户反馈界面「太丑、各种不协调」；定位到四个具体成因——默认窗口大于屏幕、播放条分区把控件挤出边界、曲库页右侧常驻空面板、表头与行各算一套列坐标。

## v1.1.0 — 2026-12-14

- 实现（v0.2.0）：UI-001 可交互左侧导航（音乐库 / 正在播放，带选中态）。
- 实现（v0.2.0）：UI-002 播放模式按钮从左侧下沉到底部播放条。
- 实现（v0.2.0）：UI-006 播放详情页，大封面 + 歌词/播放队列标签切换，底部迷你封面可点击进入；切歌/暂停按钮在底部常驻可用。
- 实现（v0.2.0）：UI-007 专辑封面读取（内嵌标签 + 外置 cover.jpg/folder.jpg）与按需解码缓存（上限 200 张）。
- 部分实现（v0.2.0）：UI-003 曲库列表增加序号与封面缩略图；悬停操作留在 v0.3.0。
- 修正：日志时间戳从 UTC 改为本地时区 + UTC 偏移（微秒精度），原有 `08:xxZ` 实为北京时间 16:xx。
- 降噪：symphonia 解码器对 mp3 的 main_data_begin 告警降到 ERROR 级别，避免污染日志。
- 原因：用户反馈播放控制与播放页缺失、日志时间差 8 小时；按 REQ-001 的 v0.2.0 路线图落地。

## v1.0.0 — 2026-12-14

- 新增：创建 REQ-001 界面改进需求计划，建立 13 条需求（UI-001~UI-013、ENG-001~ENG-002），定义 v0.2.0~v0.5.0 路线图与验收标准。
- 新增：建立 `docs/` 版本化文档结构与维护规范（`docs/README.md`）。
- 原因：v0.1.0 基本功能完成，进入界面改进阶段，需要可追踪、可验收的需求基线。
