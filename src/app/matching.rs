//! 在线匹配：独立匹配窗口（多源候选）与后台自动匹配任务。
//!
//! 从 `app/mod.rs` 拆出；方法仍属于 `MusicApp`，仅作物理分层。
//! 网络与评分逻辑全部在 `crate::online` 内核，本层只负责状态、线程与界面模型。

use super::*;

impl MusicApp {
    /// 用曲库里已有的全部元数据构建查询（时长参与评分，避免同名版本错配）。
    pub(crate) fn match_query(&self, index: usize) -> online::Query {
        let Some(track) = self.tracks.get(index) else {
            return online::Query::default();
        };
        let mut query = online::Query::new(self.track_title(index), self.track_artist(index));
        query.album = track.album.clone();
        query.duration_ms = track.duration.as_millis().min(u32::MAX as u128) as u32;
        query
    }

    // ------------------------------------------------------------ 在线匹配窗口

    /// 打开独立匹配窗口（曲库右键调用）。
    /// 不自动请求任何来源：用户点到某个源才搜索，避免开窗瞬间打爆公开接口。
    pub(crate) fn open_match_picker(&mut self, index: usize) {
        if !self.config.online {
            self.notify("已在设置中关闭联网功能");
            return;
        }
        if self.tracks.get(index).is_none() {
            return;
        }
        let mut picker = MatchPicker::new(index);
        picker.status = "选择来源后开始搜索".to_string();
        self.match_picker = Some(picker);
    }

    /// 判断某源的拉取状态：未搜过且不在搜索中才需要发起请求（纯函数）。
    pub(crate) fn source_needs_fetch(
        searched: &BTreeSet<usize>,
        pending: &BTreeSet<usize>,
        key: usize,
    ) -> bool {
        !searched.contains(&key) && !pending.contains(&key)
    }

    /// 按需搜索单个来源：一个后台线程，只请求当前点的那个源。
    /// 信息与歌词统一为一次 `search_candidates`（候选自带歌词），不再分标签。
    /// 成功（含空结果）写入缓存；出错不写缓存，允许再次点击重试。
    pub(crate) fn fetch_match_source(&mut self, s: usize) {
        if !self.config.online {
            return;
        }
        let (index, tx, cancel, source) = {
            let Some(picker) = self.match_picker.as_mut() else {
                return;
            };
            if s >= online::Source::ALL.len() {
                return;
            }
            if !Self::source_needs_fetch(&picker.searched, &picker.pending, s) {
                return;
            }
            picker.pending.insert(s);
            let source = online::Source::ALL[s];
            picker.status = format!("正在搜索{}…", source.label());
            (
                picker.index,
                picker.tx.clone(),
                picker.cancel.clone(),
                source,
            )
        };
        let query = self.match_query(index);
        let track_path = self.tracks.get(index).map(|track| track.path.clone());
        let source_id = source.id().to_string();
        tracing::info!(
            source = source.label(),
            query = %format!("{} - {}", query.title, query.artist),
            "按需抓取匹配源"
        );

        std::thread::spawn(move || {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            // 一次搜索同时拿信息 + 封面 + 歌词，避免再单独发歌词搜索请求。
            let result: Result<Vec<MatchItem>, String> = online::search_candidates(source, &query)
                .map(|list| list.into_iter().map(MatchItem::from_info).collect());
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            // 搜索成功（含空结果）立即落盘：一首歌一个文件夹、按来源分目录，
            // 之后切回 / 重开都直接读盘，只有「重新搜索」才清掉重来。
            if let (Ok(items), Some(path)) = (&result, &track_path) {
                let cached: Vec<_> = items.iter().map(MatchItem::to_cached).collect();
                crate::media::search_cache::save(path, &source_id, &cached);
            }
            let _ = tx.send(MatchEvent::Fetched(MatchFetchDone { source: s, result }));
        });
    }

    /// 为当前选中的曲目信息候选按需下载封面。
    /// 打开候选后每帧由主循环调用：封面未到位且 URL 非空时只启动一次后台请求，
    /// 成功写回缓存与当前列表，失败记入 `cover_failed` 不反复重试。
    pub(crate) fn ensure_match_cover(&mut self) {
        let Some(picker) = self.match_picker.as_ref() else {
            return;
        };
        let Some(item) = picker.items.get(picker.selected) else {
            return;
        };
        let url = item.cover_url.clone();
        if url.is_empty()
            || item.cover.is_some()
            || picker.cover_pending.contains(&url)
            || picker.cover_failed.contains(&url)
        {
            return;
        }
        let tx = picker.tx.clone();
        if let Some(picker) = self.match_picker.as_mut() {
            picker.cover_pending.insert(url.clone());
        }
        std::thread::spawn(move || {
            let result = online::fetch_cover(&url);
            let _ = tx.send(MatchEvent::Cover { url, result });
        });
    }

    /// 收取各源的后台结果与封面下载结果；同时把当前源的结果派生到 items。
    pub(crate) fn poll_match_fetch(&mut self) {
        let mut events: Vec<MatchEvent> = Vec::new();
        if let Some(picker) = self.match_picker.as_ref() {
            while let Ok(event) = picker.rx.try_recv() {
                events.push(event);
            }
        }
        if events.is_empty() {
            return;
        }
        let Some(picker) = self.match_picker.as_mut() else {
            return;
        };
        for event in events {
            match event {
                MatchEvent::Fetched(done) => {
                    let key = done.source;
                    picker.pending.remove(&key);
                    let current = key == picker.source;
                    match done.result {
                        Ok(items) => {
                            let count = items.len();
                            picker.searched.insert(key);
                            picker.cache.insert(key, items);
                            if current {
                                picker.items = picker.cache.get(&key).cloned().unwrap_or_default();
                                picker.selected = 0;
                                picker.status = if count == 0 {
                                    "该来源没有匹配结果".to_string()
                                } else {
                                    format!("找到 {count} 条候选")
                                };
                            }
                        }
                        Err(reason) => {
                            // 失败不入 searched / cache：再次点击该来源即可重试。
                            picker.searched.remove(&key);
                            picker.cache.remove(&key);
                            if current {
                                picker.items.clear();
                                picker.selected = 0;
                                picker.status = reason;
                            }
                        }
                    }
                }
                MatchEvent::Cover { url, result } => {
                    picker.cover_pending.remove(&url);
                    match result {
                        Ok(bytes) => {
                            for list in picker.cache.values_mut() {
                                for item in list {
                                    if item.cover_url == url {
                                        item.cover = Some(bytes.clone());
                                    }
                                }
                            }
                            for item in &mut picker.items {
                                if item.cover_url == url {
                                    item.cover = Some(bytes.clone());
                                }
                            }
                        }
                        Err(reason) => {
                            tracing::debug!(url = %url, error = %reason, "候选封面下载失败");
                            picker.cover_failed.insert(url);
                        }
                    }
                }
            }
        }
    }

    /// 把选中的候选应用到当前曲目。
    pub(crate) fn apply_match_item(&mut self) {
        let Some(picker) = self.match_picker.as_ref() else {
            return;
        };
        let Some(item) = picker.items.get(picker.selected).cloned() else {
            self.notify("请先选择一个匹配结果");
            return;
        };
        let index = picker.index;
        if self.tracks.get(index).is_none() {
            return;
        }
        let path = self.tracks[index].path.clone();
        let query = self.match_query(index);
        let mut pending_cover_url: Option<String> = None;

        // 一次应用：封面 + 曲目信息 + 歌词，歌词随候选一起返回，不再分标签两步走。
        // 开窗时只预取了首条候选的封面；其它候选的封面改为后台下载，
        // 应用信息本身立即完成，不因慢图片请求卡住界面。
        let cover = item.cover.clone();
        if cover.is_none() && !item.cover_url.is_empty() {
            pending_cover_url = Some(item.cover_url.clone());
        }
        if let Some(bytes) = cover.as_ref() {
            let (artist, title, album) = {
                let track = &self.tracks[index];
                (
                    track.artist.clone(),
                    track.title.clone(),
                    track.album.clone(),
                )
            };
            let duration_ms = self.tracks[index].duration.as_secs().saturating_mul(1000) as u32;
            match crate::cache_store::put_artwork(
                &path,
                &artist,
                &title,
                &album,
                duration_ms,
                bytes,
            ) {
                Ok(target) => {
                    self.tracks[index].cover_bytes = Some(bytes.clone());
                    self.covers.invalidate(&path);
                    self.bar_colors_key = None;
                    tracing::info!(path = %target.display(), "封面已缓存");
                }
                Err(reason) => tracing::warn!(error = %reason, "写入封面失败"),
            }
        }
        let meta = crate::artifacts::Meta {
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: item.album.clone(),
            source: item.source.label().to_string(),
            at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        };
        let duration_ms = self.tracks[index].duration.as_secs().saturating_mul(1000) as u32;
        crate::cache_store::put_info(
            &path,
            &meta.artist,
            &meta.title,
            &meta.album,
            duration_ms,
            &meta,
        );
        {
            if !item.title.is_empty() {
                self.tracks[index].title = item.title.clone();
            }
            if !item.artist.is_empty() {
                self.tracks[index].artist = item.artist.clone();
            }
            if !item.album.is_empty() {
                self.tracks[index].album = item.album.clone();
            }
        }
        // 歌词随候选一起应用：有歌词就写本地缓存，没有就只应用信息。
        if !item.text.trim().is_empty() {
            let duration_ms = self.tracks[index]
                .duration
                .as_secs()
                .saturating_mul(1000)
                .min(u32::MAX as u64) as u32;
            match crate::cache_store::put_lyrics_source(
                &path,
                &item.text,
                &item.title,
                &item.artist,
                &item.album,
                duration_ms,
            ) {
                Ok(_) => {
                    self.tracks[index].lyrics = lyrics::parse_lrc(&item.text);
                    self.lyric_ready = false;
                }
                Err(reason) => tracing::warn!(error = %reason, "写入歌词失败"),
            }
        }

        // 人工确认的候选写入缓存：信息进搜索映射（下次自动匹配按修正后的信息搜索
        // 并优先该来源）；有歌词时同时进歌词缓存。
        online::remember_mapping(&query, &item.title, &item.artist, &item.album, item.source);
        if !item.text.trim().is_empty() {
            online::remember_lyric(
                &query,
                item.source,
                &item.title,
                &item.artist,
                &item.album,
                item.score,
                &item.text,
            );
        }
        // 歌词 / 封面 / 信息只落到应用内缓存，不再内嵌改写用户的音频文件。
        if let Some(url) = pending_cover_url {
            let (tx, rx) = channel();
            let cover_path = path.clone();
            std::thread::spawn(move || {
                let result = online::fetch_cover(&url).map_err(|error| error.to_string());
                let _ = tx.send(CoverApplyDone {
                    path: cover_path,
                    result,
                });
            });
            self.cover_apply = Some(rx);
        }
        self.rebuild_visible();
        // 应用后保持窗口打开：用户常需对比多个候选，关闭时机交给用户自己决定。
        let message = if self.cover_apply.is_some() {
            "曲目信息与歌词已应用，封面正在后台下载…"
        } else {
            "曲目信息与歌词已缓存到本地，可继续对比其它候选"
        };
        self.notify(message);
    }

    /// 收取后台封面下载结果：写入资产、刷新曲库显示。
    pub(crate) fn poll_cover_apply(&mut self) {
        let Some(rx) = self.cover_apply.as_ref() else {
            return;
        };
        let done = match rx.try_recv() {
            Ok(done) => done,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.cover_apply = None;
                self.notify("封面下载任务已中断");
                return;
            }
        };
        self.cover_apply = None;
        match done.result {
            Ok(bytes) => {
                let Some(index) = self.tracks.iter().position(|track| track.path == done.path)
                else {
                    return;
                };
                let path = done.path.clone();
                let (artist, title, album) = {
                    let track = &self.tracks[index];
                    (
                        track.artist.clone(),
                        track.title.clone(),
                        track.album.clone(),
                    )
                };
                let duration_ms = self.tracks[index].duration.as_secs().saturating_mul(1000) as u32;
                match crate::cache_store::put_artwork(
                    &path,
                    &artist,
                    &title,
                    &album,
                    duration_ms,
                    &bytes,
                ) {
                    Ok(_) => {
                        self.tracks[index].cover_bytes = Some(bytes.clone());
                        self.covers.invalidate(&path);
                        self.bar_colors_key = None;
                        // 封面只落应用内缓存，不再内嵌改写音频文件。
                        self.rebuild_visible();
                        self.notify("封面已缓存到本地");
                    }
                    Err(reason) => self.notify(format!("写入封面失败：{reason}")),
                }
            }
            Err(reason) => {
                tracing::warn!(error = %reason, "后台下载封面失败");
                self.notify(format!("封面下载失败：{reason}（曲目信息已生效）"));
            }
        }
    }

    /// 切换「曲目信息 / 歌词」标签：只换标签并恢复该标签上次选的源，
    /// 不自动向任何来源发请求；用户点来源按钮才按需搜索。
    /// 用户点击某个来源：内存缓存 → 落盘缓存 → 联网搜索，逐级回退。
    /// 落盘缓存命中即视为「搜过」，不再联网——只有点「重新搜索」才刷新。
    pub(crate) fn switch_match_view(&mut self, source: usize) {
        if source >= online::Source::ALL.len() {
            return;
        }
        let source_enum = online::Source::ALL[source];
        let path = self
            .match_picker
            .as_ref()
            .map(|picker| {
                self.tracks
                    .get(picker.index)
                    .map(|track| track.path.clone())
            })
            .flatten();
        let (mem_cached, pending, needs_fetch) = {
            let Some(picker) = self.match_picker.as_ref() else {
                return;
            };
            (
                picker.cache.get(&source).cloned(),
                picker.pending.contains(&source),
                Self::source_needs_fetch(&picker.searched, &picker.pending, source),
            )
        };
        // 内存没有时读落盘缓存；命中后同时写入内存缓存与 searched，切回不再联网。
        let disk_hit = mem_cached.is_none() && needs_fetch && path.is_some();
        let disk_cached = if disk_hit {
            path.as_deref()
                .and_then(|p| crate::media::search_cache::load(p, source_enum.id()))
                .map(|records| {
                    records
                        .into_iter()
                        .filter_map(MatchItem::from_cached)
                        .collect::<Vec<_>>()
                })
        } else {
            None
        };
        if let Some(picker) = self.match_picker.as_mut() {
            picker.source = source;
            picker.selected = 0;
            let from_disk = disk_cached.is_some();
            let items = mem_cached.or(disk_cached);
            if let Some(items) = items {
                if from_disk {
                    // 落盘命中：补记 searched 与内存缓存，后续切换直接走内存。
                    picker.searched.insert(source);
                    picker.cache.insert(source, items.clone());
                }
                picker.status = if items.is_empty() {
                    "该来源没有匹配结果".to_string()
                } else {
                    format!("找到 {} 条候选", items.len())
                };
                picker.items = items;
            } else {
                picker.items.clear();
                picker.status = if pending {
                    "该来源搜索中…".to_string()
                } else {
                    "正在准备搜索…".to_string()
                };
            }
        }
        // 只有内存与落盘都没有、且未在搜索中，才真正联网。
        let still_needs = {
            let picker = self.match_picker.as_ref().unwrap();
            Self::source_needs_fetch(&picker.searched, &picker.pending, source)
        };
        if still_needs {
            self.fetch_match_source(source);
        }
    }

    /// 重试当前源：清除该源缓存后重新发起单个源搜索。
    pub(crate) fn retry_match_source(&mut self) {
        let Some((source, index)) = self
            .match_picker
            .as_ref()
            .map(|picker| (picker.source, picker.index))
        else {
            return;
        };
        if self
            .match_picker
            .as_ref()
            .is_some_and(|picker| picker.pending.contains(&source))
        {
            if let Some(picker) = self.match_picker.as_mut() {
                picker.status = "该来源正在搜索中…".to_string();
            }
            return;
        }
        // 「重新搜索」才清落盘缓存并重新联网刷新。
        let source_enum = online::Source::ALL[source];
        if let Some(path) = self.tracks.get(index).map(|track| track.path.clone()) {
            crate::media::search_cache::clear(&path, source_enum.id());
        }
        let query = self.match_query(index);
        tracing::info!(
            source,
            query = %format!("{} - {}", query.title, query.artist),
            "重试匹配源"
        );
        if let Some(picker) = self.match_picker.as_mut() {
            picker.cache.remove(&source);
            picker.searched.remove(&source);
            picker.items.clear();
            picker.selected = 0;
            // 显式重试时允许重新尝试之前失败的封面。
            picker.cover_failed.clear();
            picker.status = "正在重试…".to_string();
        }
        self.fetch_match_source(source);
    }

    // ------------------------------------------------------------ 在线匹配（自动）

    /// 整库匹配时跳过已经配过的曲目：已有歌词且有封面（磁盘资产或内嵌）即视为已匹配。
    /// 两者只要缺一项仍需补；纯函数部分便于单测。
    pub(crate) fn track_needs_match(has_lyrics: bool, has_cover: bool) -> bool {
        !(has_lyrics && has_cover)
    }

    pub(crate) fn is_already_matched(&self, index: usize) -> bool {
        let Some(track) = self.tracks.get(index) else {
            return true;
        };
        let path = &track.path;
        let has_lyrics = !track.lyrics.is_empty()
            || crate::cache_store::has_cached_lyrics(
                path,
                &track.artist,
                &track.title,
                track.duration.as_secs().saturating_mul(1000) as u32,
            )
            || crate::artifacts::read_lyrics(path).is_some();
        // 新布局优先，再退历史资产目录与曲库同目录的 cover.jpg。
        let has_cover = track.cover_bytes.is_some()
            || crate::cache_store::has_cached_artwork(path)
            || crate::artifacts::read_cover(path).is_some();
        !Self::track_needs_match(has_lyrics, has_cover)
    }

    /// 从整曲库收集需要匹配的曲目，跳过已经配过的。
    pub(crate) fn library_match_targets(&self) -> Vec<(PathBuf, online::Query)> {
        (0..self.tracks.len())
            .filter(|&i| !self.is_already_matched(i))
            .filter_map(|i| {
                let track = self.tracks.get(i)?;
                Some((track.path.clone(), self.match_query(i)))
            })
            .collect()
    }

    /// 用用户选定的源启动整库匹配（全部曲目，跳过已配过的）。
    pub(crate) fn start_library_match(&mut self, source: online::Source) {
        if self.online.is_some() {
            self.notify("已有匹配任务在进行中");
            return;
        }
        if !self.config.online {
            self.notify("已在设置中关闭联网功能");
            return;
        }
        let targets = self.library_match_targets();
        let total = targets.len();
        if total == 0 {
            self.notify("整库曲目都已匹配过，无需重复匹配");
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_thread = cancel.clone();
        let (tx, rx) = channel();
        let label = format!("整库匹配（{}）", source.label());
        tracing::info!(total, source = source.label(), "开始整库匹配");
        std::thread::spawn(move || {
            let mut stop: Option<String> = None;
            for (path, query) in targets {
                if cancel_thread.load(Ordering::Relaxed) {
                    stop = Some("已中止批量匹配".to_string());
                    break;
                }
                let outcome = online::match_track_with_source(source, &query, online::Wants::ALL);
                // 来源本轮返回限流且没有任何结果时停止整库匹配，避免逐首空跑；
                // 这是批量任务自己的刹车，不锁死来源，单曲之后仍可立刻重试。
                let rate_limited = outcome.rate_limited
                    && outcome.cover.is_none()
                    && outcome.lyric.is_none()
                    && outcome.info.is_none();
                let _ = tx.send(OnlineEvent::Done(MatchDone {
                    path,
                    task: MatchTask::All,
                    outcome,
                }));
                if rate_limited {
                    tracing::warn!(source = source.label(), "匹配源返回限流，整库匹配提前停止");
                    stop = Some(format!(
                        "{} 返回访问频率限制，已停止批量匹配（可稍后重试）",
                        source.label()
                    ));
                    break;
                }
                if cancel_thread.load(Ordering::Relaxed) {
                    stop = Some("已中止批量匹配".to_string());
                    break;
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            let reason = stop.unwrap_or_else(|| "批量匹配完成".to_string());
            let _ = tx.send(OnlineEvent::BatchEnded(reason));
        });
        self.online = Some(OnlineState {
            rx,
            batch: Some(BatchState {
                total,
                done: 0,
                ok: 0,
                fail: 0,
                cancel,
                label: label.clone(),
            }),
        });
        self.online_status = Some(format!("{label}：0 / {total}"));
    }

    pub(crate) fn cancel_batch(&mut self) {
        if let Some(state) = &self.online
            && let Some(batch) = &state.batch
        {
            batch.cancel.store(true, Ordering::Relaxed);
            self.online_status = Some("正在中止…".to_string());
        }
    }

    pub(crate) fn poll_online(&mut self) {
        if self.online.is_none() {
            return;
        }
        // 先把事件收干，再逐条应用：apply_online 需要 &mut self，不能与接收器借用共存。
        let mut events: Vec<OnlineEvent> = Vec::new();
        let mut disconnected = false;
        let single = self
            .online
            .as_ref()
            .is_some_and(|state| state.batch.is_none());
        if let Some(state) = self.online.as_mut() {
            loop {
                match state.rx.try_recv() {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                }
            }
        }

        let mut finished = false;
        let mut ended: Option<String> = None;
        let mut done_seen = false;
        for event in events {
            match event {
                OnlineEvent::Done(done) => {
                    done_seen = true;
                    let task = done.task;
                    let changed = self.apply_online(done);
                    if single {
                        let note = if changed {
                            format!("{} 已更新", task.label())
                        } else {
                            format!("{} 没有匹配到结果", task.label())
                        };
                        tracing::info!(note = %note, "在线匹配完成");
                        self.online_status = Some(note);
                        finished = true;
                    } else if let Some(state) = self.online.as_mut()
                        && let Some(batch) = state.batch.as_mut()
                    {
                        batch.done += 1;
                        if changed {
                            batch.ok += 1;
                        } else {
                            batch.fail += 1;
                        }
                        self.online_status = Some(format!(
                            "{}：{} / {}（成功 {}，失败 {}）",
                            batch.label, batch.done, batch.total, batch.ok, batch.fail
                        ));
                    }
                }
                OnlineEvent::BatchEnded(reason) => {
                    ended = Some(reason);
                    finished = true;
                }
            }
        }
        // 线程异常退出（未发结束事件）：弹出提示并释放任务槽，避免界面永久忙碌。
        if disconnected && ended.is_none() {
            finished = true;
            if single {
                if !done_seen {
                    self.online_status = Some("匹配任务已中断".to_string());
                }
            } else {
                ended = Some("批量匹配已结束".to_string());
            }
        }
        if !finished {
            return;
        }
        let Some(state) = self.online.take() else {
            return;
        };
        let note = match state.batch {
            Some(batch) => match ended {
                Some(reason) => format!(
                    "{reason}（成功 {}，失败 {}，共 {}）",
                    batch.ok, batch.fail, batch.total
                ),
                None => format!(
                    "批量匹配结束：成功 {}，失败 {}（共 {}）",
                    batch.ok, batch.fail, batch.total
                ),
            },
            None => self
                .online_status
                .clone()
                .unwrap_or_else(|| "在线匹配已结束".to_string()),
        };
        tracing::info!(note = %note, "在线匹配任务结束");
        self.online_status = Some(note.clone());
        self.notify(note);
    }

    /// 把一次匹配结果落到磁盘与内存，返回是否有实际写入。
    pub(crate) fn apply_online(&mut self, done: MatchDone) -> bool {
        let Some(index) = self.tracks.iter().position(|track| track.path == done.path) else {
            return false;
        };
        let outcome = done.outcome;
        if outcome.cover.is_none() && outcome.lyric.is_none() && outcome.info.is_none() {
            if !outcome.notes.is_empty() {
                tracing::debug!(
                    path = %done.path.display(),
                    notes = ?outcome.notes,
                    "匹配未命中"
                );
            }
            return false;
        }
        let mut changed = false;

        if let Some(bytes) = outcome.cover.as_ref() {
            let (artist, title, album) = {
                let track = &self.tracks[index];
                (
                    track.artist.clone(),
                    track.title.clone(),
                    track.album.clone(),
                )
            };
            let duration_ms = self.tracks[index].duration.as_secs().saturating_mul(1000) as u32;
            match crate::cache_store::put_artwork(
                &done.path,
                &artist,
                &title,
                &album,
                duration_ms,
                bytes,
            ) {
                Ok(target) => {
                    changed = true;
                    self.tracks[index].cover_bytes = Some(bytes.clone());
                    self.covers.invalidate(&done.path);
                    self.bar_colors_key = None;
                    tracing::info!(path = %target.display(), "封面已写入");
                }
                Err(reason) => tracing::warn!(error = %reason, "写入封面失败"),
            }
        }

        if let Some(text) = outcome.lyric.as_ref() {
            let track = &self.tracks[index];
            let duration_ms = track
                .duration
                .as_secs()
                .saturating_mul(1000)
                .min(u32::MAX as u64) as u32;
            match crate::cache_store::put_lyrics_source(
                &done.path,
                text,
                &track.title,
                &track.artist,
                &track.album,
                duration_ms,
            ) {
                Ok(target) => {
                    changed = true;
                    self.tracks[index].lyrics = lyrics::parse_lrc(text);
                    self.lyric_ready = false;
                    tracing::info!(path = %target.display(), "歌词已写入");
                }
                Err(reason) => tracing::warn!(error = %reason, "写入歌词失败"),
            }
        }

        if let Some(info) = outcome.info.as_ref() {
            let meta = crate::artifacts::Meta {
                title: info.title.clone(),
                artist: info.artist.clone(),
                album: info.album.clone(),
                source: info.source.label().to_string(),
                at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            };
            let duration_ms = self.tracks[index].duration.as_secs().saturating_mul(1000) as u32;
            crate::cache_store::put_info(
                &done.path,
                &meta.artist,
                &meta.title,
                &meta.album,
                duration_ms,
                &meta,
            );
            if !info.title.is_empty() {
                self.tracks[index].title = info.title.clone();
            }
            if !info.artist.is_empty() {
                self.tracks[index].artist = info.artist.clone();
            }
            if !info.album.is_empty() {
                self.tracks[index].album = info.album.clone();
            }
            changed = true;
        }

        // 在线匹配的歌词 / 封面 / 信息只落应用内缓存，不再内嵌改写用户的音频文件。
        if changed {
            self.rebuild_visible();
        }
        changed
    }
}
