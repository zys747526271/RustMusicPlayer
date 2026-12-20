# 落盘缓存体系盘点与重构方案（提案）

| 文档信息 | 内容 |
| --- | --- |
| 文档编号 | PROP-CACHE-001 |
| 版本 | v1.6（v1.5 标记第一批；v1.6 标记 P0/P1 全部实施：功能优先目录、方案 B、派生快照拆分、统一服务层、文件头、清理分类；用户决定跳过旧目录物理迁移与 library.toml 拆分） |
| 状态 | P0/P1 已实施（代码见 v3.2.0）；旧哈希目录物理迁移与 library.toml 拆分按用户决定跳过；P2 验收 / 文档同步按用户指示不做 |
| 创建日期 | 2026-12-19 |
| 触发需求 | ① 逐字扫色改用 BetterLyrics 算法；② 缓存分门别类存到指定目录、缓存管理"灾难"；③ 热度/统计/每首歌因子落盘 + 再盘点；④ 按功能建文件夹、功能下按曲目分子目录；⑤ 统一命名、用抬头/结尾区分文件类型；⑥ 歌词文件头写自己的项目信息；⑦ 删掉无用的 favorites.txt；⑧ 后续"有缓存用缓存、没有才在线匹配"。 |

本文只做盘点和方案，**不含任何代码改动**。分两部分：第一部分逐字扫色，第二部分落盘缓存重构。

---

## 本轮确认的用户决策（2026-12-19）

| # | 决策 | 落实位置 |
| --- | --- | --- |
| 1 | 播放热度、用户统计、每首歌的因子都要落盘；继续盘点其它该落盘的功能 | §2.2、§2.4、§2.7 |
| 2 | **按功能建一级文件夹**（歌曲信息 / 歌词 / 专辑图 …），每个功能文件夹下**再按曲目建子文件夹**放该曲目的对应文件——不是"每首歌一个大杂烩目录" | §2.4、§2.5 |
| 3 | 命名统一：主体一致，靠**抬头（功能目录 / 身份名）或结尾（类型后缀）**区分是什么文件 | §2.4「统一命名规范」 |
| 4 | 歌词原件带文件头，写**我们自己的项目信息**（不是 BetterLyrics） | §2.4、§2.8 |
| 5 | `favorites.txt` 删除；歌单/喜欢/最近播放等用户数据**已落盘且作为资料永久保留** | §2.3 |
| 6 | 不要哈希编码命名，改能看懂的格式 | §2.4「统一命名规范」 |
| 7 | 在线匹配记忆（lyric-hits / mappings）采用**方案 B：按曲目分文件**，不用三个全局 json；并复查其它落盘是否有同类单文件问题（见 §2.9） | §2.4、§2.9 |
| 8 | 再复查「确定要落盘的功能」有无一股脑乱塞：有则改。**已查出 5 处并全部重构**（recommend 五合一双重落盘、heat 两语义混存、stats 七类混存、factors 位置矛盾、sorts 塞 config） | §2.11 |

---

## 第一部分：逐字扫色改用 BetterLyrics 算法

### 1.1 关键事实：存储格式我们早已一致

用户提供的 `王铮亮 - 不凡2024.lrc` 是 BetterLyrics 导出的**逐字增强 LRC**：

```text
[00:28.325]<00:28.325>趁<00:28.485>年<00:28.661>少<00:29.128>别...
```

- 行首 `[mm:ss.mmm]` = 行开始时间；
- 行内 `<mm:ss.mmm>字` = 时间戳在字**前**，_mark 该字的开始时间；
- 一个字的结束时间 = 下一个时间戳（没有则到行尾）。

我们的 `src/core/word_lyrics.rs::render_lrc` 从酷狗 KRC / QQ QRC 解密后输出的**正是这一格式**，`parse_lrc` / `parse_inline_timestamps` 也按同样语义解析。**因此"存成这种格式"这件事已经做到**，差异只在扫色算法。用户在匹配窗口看到网易云/iTunes 无逐字，是因为那些源本身只返回行级 LRC，不是格式问题。

### 1.2 两种算法的差异

**BetterLyrics（`LyricsLine.cs` + `BaseLyrics.cs`）**：

```csharp
// 音节 = 一个时间戳标记的一段文字（通常一个字）
var avgCharDuration = syllable.DurationMs / syllable.Length;   // 音节时长 ÷ 字数
var charStartMs = syllable.StartMs + (charStartIndex - syllable.StartIndex) * avgCharDuration;
var charEndMs = charStartMs + avgCharDuration;
```

- 音节时长 = 下一音节起点 − 本音节起点（`EndMs` 由相邻音节起点推出）；
- 音节内按字符**均分**，字数 > 1 的词（如英文 "OneRepublic"）平均分配；
- **忠实原始时间戳，不做任何收敛 / clamp / 停顿修正**；
- 行尾无下一音节时，`EndMs` 为空 → `DurationMs = 0` → 该音节不产生字符进度（停在起点满色）。

**我们当前（`src/core/lyrics.rs`）**：

- `char_runs` 把共享同一时间戳的字合成"词组"，窗口内按 `sung_len` 顺序铺开；
- `is_clause_end || is_line_end` 时用 `previous_word_span × 2`（clamp 180–900ms，下限 400ms）**收敛**末字区间；
- `run_at` + `word_progress` 里句间停顿停在满色等待。

这套启发式是为历史上"末字吞停顿 / 段首飞快 / 颜色跑到歌声前面"三轮反馈逐步加的补丁（见 `word_progress` / `previous_word_span` 及 8 个收敛测试用例）。

### 1.3 替换方案（用户已选择"直接换成 BetterLyrics 算法"）

1. 重写 `src/core/lyrics.rs` 的逐字进度计算：
   - 解析后每个字符的 `char_times[i]` 已是"该字开始时间"（与 BetterLyrics 的 syllable.StartMs 一一对应）；
   - 字符 `i` 的区间 = `[char_times[i], char_times[i+1])`，最后一个字符区间到 `line_end`（下一行时间）；
   - 扫色进度 = `(pos − 起点) / (终点 − 起点)`，clamp 0..1；整行进度 = 已完成字符数 + 当前字符进度，除以总字符数；
   - 共享时间戳的多字（英文词 / 分句空格组）按 BetterLyrics 方式在音节内均分。
2. 删除 `CharRun` / `char_runs` / `previous_word_span` / `run_at` 等收敛逻辑。
3. 更新测试：删除末字收敛相关断言，改为验证"忠实时间戳 + 字内均分 + 行尾停在满色"。

### 1.4 风险提示（需用户知晓）

- BetterLyrics 没有我们的末字收敛，所以历史上修过的"末字吞掉整段停顿导致段首字显快""颜色跑到歌声前"等问题**可能复现**。用户明确选择"直接换"，本方案按此执行；若复现再单独评估。
- 行尾多音节：BetterLyrics 把 `EndMs=null` 的音节视作时长 0，行尾字可能停在起点即满色。我们会用 `line_end` 给一个终点，行为略有差异——需确认是否严格对齐（严格对齐则行尾字瞬间满色）。
- 收益：算法大幅简化（删掉约 60 行启发式），扫色节奏与 BetterLyrics 观感一致。

---

## 第二部分：落盘缓存体系盘点与重构

### 2.1 现状全景：所有落盘点

**A. 应用内资产 `data/artwork/<key>/`**（key = 曲目绝对路径的 FNV-1a 64 哈希，16 位十六进制；`artifacts::key`）

| 文件 | 内容 | 写入方 | 读取方 |
| --- | --- | --- | --- |
| `source.txt` | 曲目原始绝对路径 | `ensure_dir` 每次写 | 调试/溯源 |
| `source.md5` | 入库前源文件 MD5（去重基准） | `write_source_hash` | `read_source_hash` |
| `cover.jpg` | 在线匹配下载的封面 | `write_cover` | `read_cover` |
| `lyrics.lrc` | 在线匹配的歌词（逐字增强 LRC） | `write_lyrics` | `read_lyrics` |
| `meta.toml` | 曲目信息（标题/歌手/专辑/来源/时间） | `write_meta` | `read_meta` |
| `search/<source_id>/items.json` | 在线搜索候选（标题/歌手/专辑/封面URL/歌词/逐字标记/分数） | `search_cache::save` | `search_cache::load` |

**B. 派生缓存 `data/cache`**（`config.cache_dir` 可改到别处）

| 路径 | 内容 | 命名规则 | key 体系 |
| --- | --- | --- | --- |
| `covers/<60\|240\|640>/<key>.jpg` | 三档缩放封面 | 裸哈希 | 路径哈希 |
| `lyrics/<语义名>.json` | 解析后的逐字歌词轴 + 源文件指纹 | `歌手 - 歌名 - 时长 - 歌名_qm.json` | 语义名 |
| `lyrics/<key>.json` | 同上（历史兼容裸哈希） | 裸哈希 | 路径哈希 |
| `cover_colors/<key>.json` | 封面取色快照（主色 + 四边色） | 裸哈希 | 路径哈希 |
| `recommend.json` | 推荐结果快照：**五合一**（每日/猜你喜欢/大家都在听/新歌/常听榜），带自然日 + 配方版本 | 固定名 | — |
| `shuffle.json` | 随机权重快照（曲目 key 序列 + 权重，队列级单文件） | 固定名 | — |

> ⚠️ v1.4 查出：`recommend.json` 与 `library.toml.recommend_cache` 是**同一份推荐数据的双重落盘**（详见 §2.11）。

**C. 数据/配置 `data/`**（不随 `cache_dir` 迁移）

| 文件 | 内容 |
| --- | --- |
| `config.toml` / `.bak` | 界面偏好（含 `cache_dir`、`cache_limit_mb`、音量、EQ/DSP、续播位置、单个 `sort`） |
| `library.toml` / `.bak` | **用户资料**（用户核实的实际字段）：`likes` 喜欢、`recent` 最近播放、`playlists` 歌单、`linked` 链接曲目、`plays` 播放次数、`history` 收听历史、`lyric_offsets` 歌词偏移、`saved_root`。⚠️ `recommend_cache` 推荐缓存也混在此处（与 `cache/recommend.json` 双重落盘），v1.4 决定迁出到缓存区 |
| `favorites.txt` | **0 字节空文件**：旧版收藏迁移后的遗留空壳，无任何读写价值（见 §2.3） |
| `match_cache.toml` | 在线匹配持久缓存：歌词缓存（按 query+source）+ 人工映射 + 纯音乐标记 |

**D. 其它**：`logs/*.log`（日志）、`single-instance.lock`（单实例锁）。

### 2.2 二次复查：完整落盘清单 vs 未落盘清单

> 纠正上一版的说法：`core/heat.rs` 是纯计算模块（无 IO），但它的**输入数据**已落盘在 `library.toml`：`history`（近 30 天收听事件）、`plays`（累计次数）。统计页 `stats_view` 也从 `history` 实时聚合。真正"没落盘"的是这些**派生结果**。

**A. 已落盘·用户资料（不可清理）**

| 功能 | 落盘位置 | 说明 |
| --- | --- | --- |
| 喜欢 / 歌单 / 最近播放 / 链接曲目 | `library.toml` | **已落盘**，删 favorites.txt 不受影响 |
| 播放热度原始事件 / 播放次数 | `library.toml.history` / `.plays` | 已落盘 |
| 歌词时间偏移 | `library.toml.lyric_offsets` | 已落盘 |
| 续播位置 / 音量 / EQ / DSP / 界面偏好 | `config.toml` | 已落盘 |

**B. 已落盘·派生缓存（可清理）**

| 功能 | 落盘位置 | 说明 |
| --- | --- | --- |
| 每日推荐结果 | `cache/recommend.json` | 带自然日 + 配方版本失效 |
| 随机跳转权重 | `cache/shuffle.json` | 曲目 key 序列 + 权重 |
| 封面取色 | `cache/cover_colors/<key>.json` | 主色 + 四边色 |
| 歌词解析轴 | `cache/lyrics/*.json` | 带源文件指纹 + 解析版本失效 |
| 三档封面 | `cache/covers/<60\|240\|640>/*.jpg` | — |
| 在线歌词 / 封面 / 信息 / 搜索候选 | `data/artwork/<key>/` | 一曲一目录（哈希名） |

**C. 未落盘 / 部分落盘（本次要补的）**

| 功能 | 现状 | 是否落盘 | 理由 |
| --- | --- | --- | --- |
| 每首歌的**派生热度因子**（次数/时长归一、亲和度、新近度、热度分） | 每次 `heat::rank()` 重算 | **要** | 用户明确要求；落盘为 `factors.json`，带计算日期，跨天/曲库变化失效 |
| 用户**口味画像** `TasteProfile` + 热度排序 `Ranked` | 每次 `build_taste()` / `rank()` 重算 | **要** | 落盘到 `heat.json` |
| **统计报表** `StatsReport`（次数/时长/歌手雷达/常听榜 Top10） | 每次打开统计页重算 | **要** | 用户明确"统计也要落盘"；落盘 `stats.json`，按自然日失效 |
| 每个集合的**排序偏好** `sorts` | 仅内存；只有"乐库" `sort` 写进 `config.toml` | **要** | 最近/喜欢/歌单排序重启即丢；写进 `config.toml.sorts` |
| 随机权重 `jump_weights` | 有 `shuffle.json` 快照，仅重算节点写 | 已有，纳入统一结构 | 保留根级 `shuffle.json`（§2.4、§2.11） |

> 派生因子落盘必须带**失效机制**：新近度依赖当前时间、热度分依赖同批候选峰值、统计报表依赖今日起点，快照记录 `computed_day` / 配方版本 / 曲库指纹，过期即重算，避免永远用旧值。

### 2.3 `favorites.txt` 与用户数据的落盘说明

- **`favorites.txt` 是什么**：旧版本（引入 `library.toml` 前）的收藏列表，每行一个路径。`data/favorites.txt` 现在是 **0 字节空文件**，代码里只剩 `store.rs::migrate_favorites()` 一处读取（仅当 `library.toml` 缺失/损坏时作迁移源）。
- **用户决定**：删除该文件及相关迁移代码。
- **歌单 / 喜欢 / 最近播放等会不会受影响**：**不会**。已核实 `data/library.toml` 里 `likes`、`recent`、`playlists`、`plays`、`history`、`lyric_offsets` 等字段完整存在且正常读写。这些是**用户资料**，不是可清理缓存——永久保留，清缓存功能不会碰它们。

### 2.4 目标架构：功能优先 + 一曲一子目录 + 统一命名

**核心纠正**：不做"每首歌一个大杂烩目录"，而是**先按功能分一级文件夹，每个功能文件夹下再按曲目建子文件夹**放该曲目的对应文件。这样点"歌词缓存"就知道删 `lyrics/`，点"封面缓存"就知道删 `artwork/`，清理分类与物理目录一一对应。

```text
<cache_root>/                              # = config.cache_dir；默认 data/cache
├── info/                                  # ① 歌曲信息：所有曲目的信息 + 自动匹配记忆（方案 B）
│   └── <歌手 - 歌名 - 时长>/              #    每首歌一个子文件夹
│       ├── info.toml                      #       标题/歌手/专辑/来源/匹配时间/匹配度
│       ├── match-hits.json                #       该曲目各来源的歌词命中记录（原 match_cache.lyrics 拆分）
│       └── mapping.json                   #       该曲目的人工映射（原 match_cache.mappings 拆分）
├── lyrics/                                # ② 歌词：所有曲目的歌词缓存
│   └── <歌手 - 歌名 - 时长>/
│       ├── source.lrc                     #       逐字 LRC 原件（自有文件头）
│       └── parsed.json                    #       解析后的逐字时间轴 + 指纹
├── artwork/                               # ③ 专辑图：所有曲目的封面
│   └── <歌手 - 歌名 - 时长>/
│       ├── original.jpg                   #       原始封面
│       ├── cover-60.jpg                   #       三档缩略
│       ├── cover-240.jpg
│       ├── cover-640.jpg
│       └── colors.json                    #       取色快照
├── search/                                # ④ 搜索候选：所有曲目的在线搜索结果
│   └── <歌手 - 歌名 - 时长>/
│       └── <source_id>.json               #       qq / netease / kugou … 各自一个文件
├── recom/                                 # ⑤ 推荐：一卡一文件（不再五合一）
│   ├── daily.json                         #       每日推荐卡
│   ├── guess-like.json                    #       猜你喜欢卡
│   ├── also-listen.json                   #       大家都在听卡（独立 day/seed）
│   └── new-songs.json                     #       新歌推荐卡
├── ranking/                               # ⑥ 热度/排行：一语义一文件
│   ├── taste.json                         #       口味画像（歌手/专辑权重）
│   ├── ranked.json                        #       全局热度排序
│   └── factors/<曲目>/factors.json        #       每曲派生因子（位置在此，不再悬空）
├── stats/                                 # ⑦ 统计：一维度一文件
│   ├── overview.json                      #       次数/时长（今日 + 累计）
│   ├── songs.json                         #       歌曲维度
│   ├── artists.json                       #       歌手维度
│   ├── albums.json                        #       专辑维度
│   └── playlists.json                     #       歌单维度
├── shuffle.json                           # ⑧ 随机权重（队列级，保留单文件，见 §2.11）
├── catalog.json                           #    可读名 → 曲目路径 的总索引（唯一全局文件，只读一次）
└── CACHE-MANIFEST.md                      #    人可读：每个目录放什么、清理影响
```

**v1.4 关键改动：派生快照按「一功能一文件」拆开**——原 `recommend.json`（五合一）、`heat.json`（两语义）、`stats.json`（七类）、悬空的 `factors.json` 全部按上表重排；`library.toml.recommend_cache` 迁出，推荐数据只在 `recom/` 存一份（消除双重落盘）；`sorts` 从 `config.toml` 迁到独立 `view-prefs.toml`（见 §2.11）。

**方案 B 说明（用户确认）**：在线匹配记忆（原 `match_cache.toml`）**不**做三个全局 json，而是拆到各曲目的 `info/<身份名>/` 下（`match-hits.json` + `mapping.json`），全局只留 `catalog.json` 索引。理由：
- 全局单文件（`lyric-hits.json` 约 1.8MB）每次匹配都整份重写 → **写放大**；按曲目分文件后每次只写当前曲目约 18KB。
- 全局单文件损坏 → 所有曲目匹配记忆丢失；按曲目分文件后一处损坏只影响一首歌。
- 读性能不是问题：匹配缓存启动时全量载入内存、读是内存哈希查找；播放读歌词只读当前曲目的 `parsed.json`，与库内歌曲总数无关。
- 文件数增多（100 首约 1000 个小文件）由程序按目录遍历 + `catalog.json` 索引管理，人不手动维护；清理按功能目录整删，反而更清晰。

**统一命名规范**（回答"是不是靠抬头/结尾区分"——是，规则如下）：

1. **身份名（抬头/主体）全项目统一**：每首歌的文件夹名统一为 `<歌手> - <歌名>`，必要时追加 `- <时长秒>` 消歧，例：`周杰伦 - 晴天 - 269`。非法字符（`\ / : * ? " < > |`）清洗成 `_`，过长截断。
2. **一级目录=功能抬头**：`info` / `lyrics` / `artwork` / `search` 表明"这是什么类别的东西"。
3. **二级目录=身份名**：表明"这是哪首歌"。
4. **文件名=类型结尾**：同一个身份名下，用固定语义后缀表明"这是该曲目的哪个文件"——`info.toml`、`source.lrc`、`parsed.json`、`original.jpg`、`cover-240.jpg`、`colors.json`、`qq.json`。
5. **冲突才加 hash 结尾**：仅当"同名歌手+同名歌+同时长"仍冲突（不同文件）时，末尾追加 8 位短 hash。hash 从"主目录名"退为"极端冲突兜底"，正常一眼可读。
6. **为什么保留身份映射**：曲目绝对路径才是唯一身份（歌名会重名、被元数据改写、含非法字符），故用 `catalog.json` + 各功能目录下的身份映射保存"可读名 ↔ 路径"，曲目搬迁/改名后可找回。

**去重基准另放资料区**：`source.md5`（去重基准）属资料，移到 `data/index/`，不进可清理的 `cache_root`——避免"清缓存把去重基准删了"。

### 2.5 清理分类重新映射（与功能文件夹一一对应）

| 清理分类（UI） | 对应物理目录 | 清理影响 |
| --- | --- | --- |
| 歌曲信息 + 匹配记忆缓存 | `info/`（含各曲 `match-hits.json` / `mapping.json`） | 曲目信息回到音频内嵌标签；下次匹配需重新联网 |
| 歌词缓存 | `lyrics/` | 下次需重新在线匹配歌词 |
| 封面缓存 | `artwork/` | 下次显示需重新下载/解码 |
| 搜索候选缓存 | `search/` | 下次打开匹配窗口需重新搜索 |
| 推荐缓存 | `recom/`（每日/猜你喜欢/大家都在听/新歌各一文件） | 下次重算；**不再与 library.toml 双重落盘** |
| 热度/排行缓存 | `ranking/`（口味画像 / 全局排序 / 各曲 factors） | 下次重算（原始数据仍在 library.toml） |
| 统计报表缓存 | `stats/`（概览/歌曲/歌手/专辑/歌单各一文件） | 下次打开统计页重算 |
| 随机权重缓存 | `shuffle.json` | 下次重算 |
| 过期最近播放 / 无效数据 | library.toml 条目 | 保留类别，属资料非磁盘（不删用户资料） |

每项 UI 直接显示"对应文件夹路径"，点清理时明确告知删哪个目录。**用户资料（喜欢/歌单/最近播放/收听历史）不在清理范围内。**

### 2.6 "有缓存用缓存、没有才在线匹配"的统一读取链路

抽一个统一的缓存服务层（建议 `src/core/cache_store.rs` 或扩展 `media/artifacts.rs`）：

```text
get_lyrics(track):
  1. 内存（当前已加载）
  2. <root>/lyrics/<身份名>/source.lrc + parsed.json（指纹校验）
  3. 历史 data/artwork/<key>/lyrics.lrc + data/cache/lyrics/<语义名>.json（迁移兼容）
  4. None → 触发在线匹配

get_artwork(track):
  1. 内嵌标签 → 2. <root>/artwork/<身份名>/ → 3. 历史目录 → 4. 在线匹配

get_info(track):
  1. <root>/info/<身份名>/info.toml → 2. library.toml overrides
  3. 音频内嵌标签 → 4. 在线匹配

get_match_memory(track):                   # 方案 B：按曲目读，不扫全局
  <root>/info/<身份名>/match-hits.json + mapping.json（存在即命中，只读这一首）

get_recommend(card):                       # 一卡一文件，互不影响
  <root>/recom/<card>.json（day+配方版本校验）→ 缺失/过期只重算这一张卡

get_factors(track):                        # 按曲目读
  <root>/ranking/factors/<身份名>/factors.json（computed_day/曲库指纹校验）→ 重算这一首

get_ranking():                             # 一语义一文件
  <root>/ranking/taste.json + ranking/ranked.json（computed_day 校验）→ 重算

get_stats(dim):                            # 一维度一文件
  <root>/stats/<dim>.json（computed_day 校验）→ 从 library.toml 原始事件重算这一维度
```

在线匹配成功后，一次性写入对应功能目录，更新 `catalog.json`。"下载过一次就不再联网"成为默认行为。

### 2.7 迁移兼容（保护已有数据 + 去哈希命名）

1. 首次启动检测旧布局：`data/artwork/<key>/{cover.jpg,lyrics.lrc,meta.toml,source.md5,search/}`、`data/cache/{covers,lyrics,cover_colors}`、`data/match_cache.toml`。
2. 从旧 `meta.toml` / `source.txt` / 音频标签读出歌手/歌名/时长，生成**可读身份名**；填不出的用"未知歌手 - 文件名"兜底，保留旧 hash 作内部身份。
3. 按功能把文件分派到新目录：`lyrics.lrc`→`lyrics/`、`cover.jpg`+`covers/*`+`cover_colors/*`→`artwork/`、`meta.toml`→`info/`、`search/*`→`search/`。
4. **拆分 `match_cache.toml`（方案 B）**：按 `query.cache_key()` 归属到对应曲目的 `info/<身份名>/match-hits.json`（原 `lyrics` 表）与 `mapping.json`（原 `mappings` 表）；归属不到曲目的映射保留在全局 `catalog.json` 的遗留段，不丢数据。
5. 迁移采用"复制 + 校验后删旧"，失败保留旧文件；读取链路永久保留历史路径回退（§2.6）。
6. `favorites.txt`（0 字节）直接删除，不迁移。
7. `source.md5` 去重基准移到 `data/index/`。
8. `config.cache_dir` 变更时新结构整体跟随；旧 `data` 目录不删（用户可手动清理）。
9. 现有 60+ 个哈希 artwork 目录全部迁移并改成可读功能结构，全过程可回滚。

### 2.8 歌词文件头写我们自己的项目信息（用户第 4 点）

`lyrics/<身份名>/source.lrc` 保存时写入我们自己的元数据头（替代 `[re:BetterLyrics]`）：

```text
[ti:歌名]
[ar:歌手]
[al:专辑]
[re:韵律Music]
[ve:RustMusicPlayer 0.9.0]
[by:https://github.com/zys747526271/RustMusicPlayer]
[length:时长]
```

- `[re:]` / `[ve:]` / `[by:]` 是 LRC 通用扩展头，其它播放器忽略未知字段，不影响逐字解析；
- 信息来源：`Cargo.toml` 的 `description`（韵律Music）、`version`（0.9.0）、`repository`；
- 只写缓存原件，不写回用户音乐目录（沿用早先"不碰用户曲库"的要求）。

### 2.9 专项复查：单文件写放大 / 单点故障（用户第 7 点要求）

用户担心"单文件反复全量重写 + 一处损坏全丢"，逐项复查所有落盘点：

| 落盘点 | 写入频率 | 是否单文件反复重写 | 损坏后果 | 结论 |
| --- | --- | --- | --- | --- |
| `match_cache.toml`（匹配记忆） | 每次自动匹配 / 人工确认 | **是**（全量 `toml::to_string_pretty`） | 全部匹配记忆丢失 | **改方案 B**：拆到各曲 `info/<身份名>/`，已定 |
| `library.toml`（用户资料） | 每次收藏/歌单/切歌/收听结算（约 20+ 处 `store.save()`） | **是**（全量重写，含增长的 `history`） | 喜欢/歌单/最近播放/统计全丢 | **风险最高，需处理**（见下） |
| `config.toml`（偏好） | 改设置时（约 20+ 处 `config.save()`） | 是（但文件小 ~1KB、低频） | 界面偏好回退默认 | 可接受，保留单文件 + `.bak` |
| `recommend.json` | 每天一次（含"大家都在听"独立刷新） | 是（**五合一 + 双重落盘**，见 §2.11） | 推荐全丢 | **改为 `recom/` 一卡一文件 + 从 library.toml 迁出** |
| `shuffle.json` | 每 10 首一次 | 是（队列级单文件，文件小） | 下次重算 | 可接受，保留（见 §2.11 说明） |
| `lyrics/<曲>/parsed.json` | 单曲歌词变化时 | 否（一曲一文件） | 单曲歌词重解析 | 已是分文件，OK |
| `artwork/<曲>/` 封面三档 | 单曲封面变化时 | 否（一曲一文件） | 单曲封面重下 | 已是分文件，OK |

**重点：`library.toml` 的处理方案（需要用户拍板，见 §2.10）**

- 现状：它是**用户资料**（不可清理），但和匹配缓存一样是"单文件 + 高频全量重写"。当前 4KB、约 20 首歌；若涨到上千首 + `history` 累积，每次切歌/收藏都整份重写，写放大明显；文件损坏则资料全丢（虽有 `.bak` 兜底）。
- 三种改法：
  1. **拆分**：把高频变动的 `history`（收听事件）、`plays`（次数）按曲目拆到 `data/stats/<曲目>.json`，喜欢/歌单/最近播放仍留 `library.toml`。好处：切歌结算只写单曲小文件，且统计资产随曲目走；代价：多一套目录 + 迁移。
  2. **保留单文件 + 加固**：维持 `library.toml`，但改为"只在真正变更时写"（已有节流空间）+ 双 `.bak` 轮换 + 写入前校验。代价小，但写放大仍在。
  3. **不动**：用户资料体量增长有限（远小于歌词缓存），当前 4KB 级别，写入有 `.bak` 保护，接受现状。
- 本方案倾向 **改法 1**（与"按曲目分文件"的整体原则一致，且统计因子按曲目落盘时天然需要这个结构），但需用户确认——因为它动的是用户资料，比缓存更敏感。

### 2.10 待用户拍板

1. `library.toml` 的写放大 / 单点故障：采用改法 1（拆分统计到按曲目文件）、改法 2（保留但加固）、还是改法 3（不动）？

### 2.11 专项复查：派生快照"一股脑乱塞"（用户第 8 点要求）

用户要求复查"确定要落盘的功能有没有一股脑乱塞，有就改"。逐项核实结构体与写入方式，**查出 5 处并全部给出改法**：

| # | 落盘点 | 实际查出的问题（有代码/数据佐证） | 改法 |
| --- | --- | --- | --- |
| 1 | **推荐** | `RecommendCache` 一个结构塞 5 个功能（每日/猜你喜欢/大家都在听/新歌/常听榜）+ 独立刷新状态；且 `library.toml.recommend_cache` 与 `cache/recommend.json` **同一份数据双重落盘**，刷新"大家都在听"要整份重写 | 拆成 `recom/daily.json`、`guess-like.json`、`also-listen.json`、`new-songs.json`（一卡一文件）；**从 library.toml 彻底迁出**，推荐数据只留缓存区一份 |
| 2 | **热度** | 计划中的 `heat.json` 塞两种语义：口味画像 `TasteProfile`（歌手/专辑权重）+ 全局排序 `Ranked` | 拆成 `ranking/taste.json` + `ranking/ranked.json`，一语义一文件 |
| 3 | **统计** | `StatsReport` 一个结构塞 7 类（今日次数/时长、累计次数/时长、Top10、全量歌曲、歌手、专辑、歌单）；今日数据每次打开都变，却和周/月低频数据绑一起重写 | 拆成 `stats/overview.json` + `songs.json` / `artists.json` / `albums.json` / `playlists.json`；今日字段单独文件，避免牵连低频维度 |
| 4 | **因子** | 方案自相矛盾：§2.4 目录树里没有 `factors.json`，但 §2.5/§2.6 却写"各曲 factors.json" | 明确定位 `ranking/factors/<身份名>/factors.json`，按曲目分文件（与方案 B 一致） |
| 5 | **排序偏好** | `sorts` 计划塞进 `config.toml`，与音量/EQ/界面偏好混在一起 | 独立到 `data/view-prefs.toml`（属用户资料，不进可清理缓存），与界面偏好分离 |

**两处"看似一股脑但保留"的说明**（避免为拆而拆）：

- **`shuffle.json` 保留单文件**：它是**队列级**整体权重（`keys` 序列 + `weights`），语义上就是"当前播放队列这一整份"，拆成按曲目文件反而破坏整体重算逻辑；文件小、每 10 首才写一次、无双重落盘。保留。
- **`catalog.json` 保留单文件**：全局索引，启动只读一次、几乎不写，是"一一对应"的索引而非业务数据。保留。

**统一原则（写进 CACHE-MANIFEST.md）**：
1. 一个功能/一类时效 = 一个文件；不同刷新周期的数据不混存。
2. 用户资料（喜欢/歌单/最近播放/历史/偏移/排序偏好）与可清理缓存**物理分离**，同一份数据只落一处。
3. 目录名 = 功能（抬头），文件名 = 类型（结尾），每首歌的按曲目子目录，全程不裸用哈希当目录名。

### 2.12 建议实施顺序（确认后）

1. 扫色算法替换（第一部分，独立、风险可控，先做）。
2. 统一缓存服务层 `get_lyrics/get_artwork/get_info/get_factors/get_stats/get_recommend` + 读取链路改造。
3. 新功能目录落盘（功能优先 + 可读身份名 + 统一命名）+ 写入方改造。
4. 派生快照落盘（§2.11 的 `recom/` `ranking/` `stats/` + `view-prefs.toml`）+ 时效失效 + **消除 recommend 双重落盘**。
5. 匹配记忆按曲目拆分（方案 B）+ `match_cache.toml` 迁移。
6. `library.toml` 按 §2.10 拍板结果处理（含迁出 `recommend_cache`）。
7. 迁移 + 历史回退 + `favorites.txt` 删除 + `source.md5` 移资料区。
8. 清理分类重映射（与功能文件夹一一对应）+ UI 显示文件夹路径 + 写 CACHE-MANIFEST.md。
9. 全量测试 + GUI 肉眼验收（目录迁移、清缓存、匹配缓存命中、扫色效果）。

---

## 附：本轮调研的证据来源

- 逐字格式与算法：`E:/1/音乐/music/王铮亮 - 不凡2024.lrc`；BetterLyrics 仓库 `dev` 分支 `Models/Lyrics/LyricsLine.cs`、`BaseLyrics.cs`、`Helpers/ContentParser/LyricsContentParser.Lrc.cs`、`LyricsSynchronizer.cs`、`LyricsGapHelper.cs`。
- 我们的算法：v1.5 起 `src/core/lyrics.rs` 的扫色改为 BetterLyrics 直接均分（`word_progress` / `char_spans`），旧的 `char_runs` / `previous_word_span` 已删除；`src/core/word_lyrics.rs`（`render_lrc` / `krc_to_lrc` / `qrc_to_lrc`）负责解密成逐字 LRC。
- 落盘清单：`src/core/paths.rs`、`src/core/cache.rs`、`src/core/store.rs`、`src/core/heat.rs`、`src/core/stats.rs`、`src/core/config.rs`、`src/media/artifacts.rs`、`src/media/search_cache.rs`、`src/media/cover.rs`、`src/net/online/cache.rs`、`src/app/mod.rs`（`jump_weights` / `sorts`）。
- 清理现状：`src/app/settings_view.rs`（"存储与缓存"页，7 类分类 + LRU + 一键清空 + 改目录）。
- 项目信息：`Cargo.toml`、`README.md`。
- 用户数据落盘核实：`data/library.toml`（`likes` / `recent` / `playlists` / `plays` / `history` / `lyric_offsets`）、`data/favorites.txt`（0 字节）、`src/core/store.rs::migrate_favorites()`。

---

## 附二：实施状态（v1.5 / 2026-12-19）

用户 2026-12-19 指示"可以开工"后，按风险从低到高分批实施。

### 第一批（已实施，见 CHANGELOG v3.1.0）

| 项 | 方案位置 | 状态 | 代码落点 |
| --- | --- | --- | --- |
| 逐字扫色改 BetterLyrics 直接均分 | §1.3 | ✅ 完成 | `core/lyrics.rs`：`char_spans` + `word_progress` 重写，删 `CharRun`/`char_runs`/`run_at`/`previous_word_span`，6 个收敛测试改写 |
| 缓存清理页卡顿修复（明细快照落盘） | 本次新增诉求 | ✅ 完成 | `core/cache.rs`：`CacheDetailSnapshot` + `write/read/remove_cache_detail`；`settings_view.rs`：进入算一次、刷新重算、离开销毁；新增 2 个快照测试 |
| `sorts` 全集合落盘 | §2.11 #5 | ✅ 完成 | `core/config.rs`：`sorts: BTreeMap`；`mod.rs`：初始化恢复 + `set_sort` 写回；兼容旧 `config.sort` |
| `recommend_cache` 迁出 library.toml | §2.11 #1 | ✅ 完成 | `core/store.rs`：`#[serde(skip)]`；`mod.rs`：快照整体恢复，去掉内存覆盖 |

### 第二批（P0/P1 已实施，见 CHANGELOG v3.2.0）

| 项 | 方案位置 | 状态 | 代码落点 |
| --- | --- | --- | --- |
| 功能优先目录 + 可读身份名 + catalog.json | §2.4、§2.7 | ✅ 完成（新写入生效，旧目录不物理迁移） | `core/cache_layout.rs`；`paths.rs` 初始化骨架 |
| 匹配记忆按曲目分文件（方案 B） | §2.4、§2.9 | ✅ 完成 | `net/online/cache.rs`：每曲 `match-hits.json` + `mapping.json` |
| `recom/` `ranking/` `stats/` 一功能一文件 | §2.11 #2/#3 | ✅ 完成 | `core/cache.rs` 通用快照 + `app/mod.rs` / `app/stats_view.rs` 写入 |
| 统一缓存服务层 + 读取链路 | §2.6 | ✅ 完成 | `core/cache_store.rs`；`library.rs` / `cover.rs` / `matching.rs` 接入 |
| 歌词文件头 + 删 `favorites.txt` 迁移 + `source.md5` 移资料区 | §2.3、§2.8 | ✅ 完成 | `media/artifacts.rs` / `core/store.rs` / `media/artifacts.rs` |
| 清理分类按功能目录重做 | §2.5 | ✅ 完成 | `core/cache.rs` 8 类 `CacheKind` + `settings_view.rs` 显示目录 |
| 60+ 旧哈希目录物理迁移 | §2.7 | ⏭ 用户决定跳过 | 手动删目录重置，不做历史迁移 |
| `library.toml` history/plays 拆分 | §2.10 | ⏭ 用户决定跳过 | 保留单文件 + `.bak` |
| `shuffle.json` / `catalog.json` 保留单文件 | §2.11 | 已论证合理，无需改 | — |

### 验证与风险提示

- P0/P1 全部通过：`cargo test` 339 passed / 0 failed / 3 ignored；`cargo check --all-targets`、`cargo build --release` 零警告。
- 扫色算法风险：BetterLyrics 无末字收敛，历史"末字吞停顿 / 段首飞快"问题可能复现（§1.4），需 GUI 肉眼确认。
- GUI 截图验收（桌面授权）按用户指示不做（P2）。
