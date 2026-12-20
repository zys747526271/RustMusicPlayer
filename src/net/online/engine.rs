//! 匹配编排：把「查询词回退、跨源顺序、歌词详情次数、缓存复用」收拢在一处。
//!
//! 一次自动匹配的固定流程：
//! 1. 查人工映射；纯音乐直接短路；否则用映射后的标题 / 艺术家 / 专辑查询，并优先尝试映射来源。
//! 2. 若只需要歌词且歌词缓存命中，直接返回，不发请求。
//! 3. 信息 / 封面阶段：按优先级逐源搜索（每源最多两级关键词），找到首个达到阈值的候选即停；
//!    命中来源的搜索候选会留到歌词阶段复用，不重复搜索同一个平台。
//! 4. 歌词阶段：先复用信息命中的候选，再按歌词源顺序尝试；高置信度候选没有歌词就换源，
//!    不浪费详情请求；低置信度最多试 2 首；成功写入持久歌词缓存。
//!
//! 任何单源错误（限流 / 网络 / 解析）都不会中断其它来源，只有真正的限流才让来源冷却。

use std::collections::HashMap;

use super::cache::Store;
use super::error::MatchError;
use super::model::{self, Candidate, MatchScore, Query, Source};
use super::providers::Providers;

/// 一次自动匹配希望补全的内容。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    pub cover: bool,
    pub lyric: bool,
    pub info: bool,
}

impl Wants {
    pub const ALL: Self = Self {
        cover: true,
        lyric: true,
        info: true,
    };

    #[cfg(test)]
    pub const fn new(cover: bool, lyric: bool, info: bool) -> Self {
        Self { cover, lyric, info }
    }
}

/// 自动匹配得到的曲目信息（UI 侧用来写元信息与日志）。
#[derive(Clone, Debug, Default)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: String,
    pub source: Source,
    pub score: u8,
    /// 该候选的歌词正文（搜索曲目信息时顺带拉取；无歌词时为空）。
    pub text: String,
    /// 歌词是否带逐字时间轴。
    pub word_lyric: bool,
}

/// 匹配窗口里的一条歌词候选。
///
/// # 说明
/// 匹配窗口已把信息与歌词统一为一次 `search_info`（候选自带歌词），这条独立歌词
/// 搜索路径不再用于界面；作为独立能力保留，`#[allow(dead_code)]` 避免 bin crate 的
/// 死代码告警（诊断测试与将来按歌词单独检索仍会用到）。
#[allow(dead_code)]
#[derive(Clone, Debug, Default)]
pub struct LyricChoice {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: Source,
    pub score: u8,
    pub text: String,
}

/// 一次匹配的结果。
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub cover: Option<Vec<u8>>,
    pub lyric: Option<String>,
    pub info: Option<TrackInfo>,
    pub notes: Vec<String>,
    /// 本次匹配中是否有来源返回了限流 / 风控错误（用于整库匹配及时刹车，
    /// 不锁死来源；单曲仍可立刻重试）。
    pub rate_limited: bool,
}

/// 各阶段允许使用的来源范围。
pub(crate) struct MatchPlan<'a> {
    pub info_sources: &'a [Source],
    pub lyric_sources: &'a [Source],
}

#[derive(Clone, Debug)]
struct RankedCandidate {
    candidate: Candidate,
    score: MatchScore,
}

#[derive(Clone, Debug)]
enum CachedSearch {
    Ok(Vec<RankedCandidate>),
    Err(MatchError),
}

#[derive(Default)]
struct Session {
    searches: HashMap<Source, CachedSearch>,
}

impl Session {
    fn search(
        &mut self,
        providers: &dyn Providers,
        query: &Query,
        source: Source,
    ) -> Result<Vec<RankedCandidate>, MatchError> {
        if let Some(cached) = self.searches.get(&source) {
            return match cached {
                CachedSearch::Ok(list) => Ok(list.clone()),
                CachedSearch::Err(error) => Err(error.clone()),
            };
        }
        let result = search_ranked(providers, query, source);
        let cached = match &result {
            Ok(list) => CachedSearch::Ok(list.clone()),
            Err(error) => CachedSearch::Err(error.clone()),
        };
        self.searches.insert(source, cached);
        result
    }
}

fn rank_candidates(query: &Query, candidates: Vec<Candidate>) -> Vec<RankedCandidate> {
    let mut ranked: Vec<RankedCandidate> = candidates
        .into_iter()
        .map(|candidate| {
            let score = model::score(query, &candidate);
            RankedCandidate { candidate, score }
        })
        .collect();
    ranked.sort_by_key(|item| std::cmp::Reverse(item.score.percent()));
    let mut seen = std::collections::HashSet::new();
    ranked.retain(|item| {
        let identity = if item.candidate.id.is_empty() {
            format!("{}|{}", item.candidate.title, item.candidate.artist)
        } else {
            item.candidate.id.clone()
        };
        seen.insert(identity)
    });
    ranked
}

fn top_percent(list: &[RankedCandidate]) -> u8 {
    list.first().map_or(0, |item| item.score.percent())
}

/// 单个来源搜索：先试「歌名 艺术家」，结果不可信且为空 / 低分时回退到「仅歌名」。
/// 限流与非限流错误都直接返回，不在同源上反复换关键词消耗配额。
fn search_ranked(
    providers: &dyn Providers,
    query: &Query,
    source: Source,
) -> Result<Vec<RankedCandidate>, MatchError> {
    let keywords = query.search_keywords();
    if keywords.is_empty() {
        return Ok(Vec::new());
    }
    let mut best: Option<Vec<RankedCandidate>> = None;
    for keyword in &keywords {
        match providers.search(source, query, keyword) {
            Ok(candidates) => {
                let ranked = rank_candidates(query, candidates);
                if ranked.first().is_some_and(|item| item.score.accepted()) {
                    return Ok(ranked);
                }
                if best
                    .as_ref()
                    .is_none_or(|previous| top_percent(&ranked) > top_percent(previous))
                {
                    best = Some(ranked);
                }
            }
            Err(MatchError::RateLimited(message)) => {
                return Err(MatchError::RateLimited(message));
            }
            Err(MatchError::NotFound) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(best.unwrap_or_default())
}

fn user_error(source: Source, error: &MatchError) -> String {
    match error {
        MatchError::NotFound => format!("{}：没有找到结果", source.label()),
        other => format!("{}：{}", source.label(), other.message()),
    }
}

fn ordered_sources(preferred: Option<Source>, sources: &[Source]) -> Vec<Source> {
    let mut out = Vec::new();
    if let Some(preferred) = preferred
        && sources.contains(&preferred)
    {
        out.push(preferred);
    }
    for source in sources {
        if !out.contains(source) {
            out.push(*source);
        }
    }
    out
}

fn lyric_source_order(
    preferred: Option<Source>,
    plan: &[Source],
    hit: Option<Source>,
) -> Vec<Source> {
    let mut out = Vec::new();
    let mut push = |source: Source| {
        if source.provides_lyrics() && !out.contains(&source) {
            out.push(source);
        }
    };
    if let Some(source) = hit {
        push(source);
    }
    if let Some(source) = preferred {
        push(source);
    }
    for source in plan {
        push(*source);
    }
    out
}

fn to_track_info(source: Source, item: &RankedCandidate) -> TrackInfo {
    TrackInfo {
        title: item.candidate.title.clone(),
        artist: item.candidate.artist.clone(),
        album: item.candidate.album.clone(),
        cover_url: item.candidate.cover_url.clone(),
        source,
        score: item.score.percent(),
        text: String::new(),
        word_lyric: false,
    }
}

#[allow(dead_code)]
fn to_lyric_choice(source: Source, item: &RankedCandidate, text: String) -> LyricChoice {
    LyricChoice {
        title: item.candidate.title.clone(),
        artist: item.candidate.artist.clone(),
        album: item.candidate.album.clone(),
        source,
        score: item.score.percent(),
        text,
    }
}

pub(crate) fn run_match(
    providers: &dyn Providers,
    store: &Store,
    original: &Query,
    wants: Wants,
    plan: &MatchPlan<'_>,
) -> Outcome {
    let mut outcome = Outcome::default();
    let mapping = store.mapping(original);
    let mut effective = original.clone();
    let mut preferred: Option<Source> = None;
    if let Some(record) = &mapping {
        if record.pure_music {
            outcome
                .notes
                .push("已标记为纯音乐，跳过在线匹配".to_string());
            return outcome;
        }
        effective = record.apply(original);
        preferred = record.preferred_source();
        outcome.notes.push("已套用人工确认的搜索映射".to_string());
    }

    let mut session = Session::default();

    // 歌词缓存优先：只认带逐字时间轴的缓存，避免旧版普通 LRC 抢先命中导致逐字扫色失效。
    // 普通 LRC 缓存记为兜底，等所有源都没有逐字结果时再用。
    let mut plain_fallback: Option<String> = None;
    if wants.lyric {
        for source in lyric_source_order(preferred, plan.lyric_sources, None) {
            if let Some(record) = store.lyric(original, source)
                && !record.text.trim().is_empty()
            {
                if crate::lyrics::has_word_timeline(&record.text) {
                    outcome.lyric = Some(record.text);
                    outcome
                        .notes
                        .push(format!("{} 逐字歌词缓存命中", source.label()));
                    break;
                }
                if plain_fallback.is_none() {
                    plain_fallback = Some(record.text);
                }
            }
        }
    }

    // 信息 / 封面阶段
    let mut info_hit: Option<(Source, RankedCandidate)> = None;
    if wants.info || wants.cover {
        for source in ordered_sources(preferred, plan.info_sources) {
            match session.search(providers, &effective, source) {
                Ok(ranked) => {
                    let Some(best) = ranked.into_iter().find(|item| item.score.accepted()) else {
                        continue;
                    };
                    let info = to_track_info(source, &best);
                    outcome.notes.push(format!(
                        "{} 命中（匹配度 {}%）",
                        source.label(),
                        info.score
                    ));
                    if wants.cover && !info.cover_url.is_empty() {
                        match providers.cover(&info.cover_url) {
                            Ok(bytes) => outcome.cover = Some(bytes),
                            Err(error) => outcome
                                .notes
                                .push(format!("封面下载失败：{}", error.message())),
                        }
                    }
                    if wants.info {
                        outcome.info = Some(info);
                    }
                    info_hit = Some((source, best));
                    break;
                }
                Err(MatchError::NotFound) => {}
                Err(error) => {
                    if matches!(error, MatchError::RateLimited(_)) {
                        outcome.rate_limited = true;
                    }
                    outcome.notes.push(user_error(source, &error));
                }
            }
        }
    }

    // 歌词阶段
    if wants.lyric && outcome.lyric.is_none() {
        let hit: Option<(Source, String)> = info_hit
            .as_ref()
            .filter(|(source, _)| source.provides_lyrics())
            .map(|(source, item)| (*source, item.candidate.id.clone()));
        let hit_source = hit.as_ref().map(|(source, _)| *source);
        'sources: for source in lyric_source_order(preferred, plan.lyric_sources, hit_source) {
            let ranked = match session.search(providers, &effective, source) {
                Ok(ranked) => ranked,
                Err(MatchError::NotFound) => continue,
                Err(error) => {
                    if matches!(error, MatchError::RateLimited(_)) {
                        outcome.rate_limited = true;
                    }
                    outcome.notes.push(user_error(source, &error));
                    continue;
                }
            };
            let mut accepted: Vec<&RankedCandidate> =
                ranked.iter().filter(|item| item.score.accepted()).collect();
            if let Some((hit_source, hit_id)) = &hit
                && *hit_source == source
                && let Some(position) = accepted
                    .iter()
                    .position(|item| item.candidate.id == *hit_id)
            {
                accepted.swap(0, position);
            }
            if accepted.is_empty() {
                continue;
            }
            let mut last_error: Option<MatchError> = None;
            for item in accepted.into_iter().take(2) {
                match providers.lyrics(source, &effective, &item.candidate) {
                    Ok(Some(text)) if !text.trim().is_empty() => {
                        let text = text.trim().to_string();
                        store.put_lyric(
                            original,
                            source,
                            &item.candidate.title,
                            &item.candidate.artist,
                            &item.candidate.album,
                            item.score.percent(),
                            &text,
                        );
                        let word = crate::lyrics::has_word_timeline(&text);
                        outcome.notes.push(format!(
                            "{} {}歌词命中（匹配度 {}%）",
                            source.label(),
                            if word { "逐字" } else { "普通" },
                            item.score.percent()
                        ));
                        if word {
                            outcome.lyric = Some(text);
                            break 'sources;
                        }
                        // 普通 LRC 只作兜底：继续找下一个源的逐字版本，别让普通 LRC 抢先占位。
                        if plain_fallback.is_none() {
                            plain_fallback = Some(text);
                        }
                    }
                    Ok(_) => {
                        // 高置信度候选没有歌词就换源；低置信度才尝试下一条候选。
                        if item.score.strong() {
                            break;
                        }
                    }
                    Err(MatchError::NotFound) => {
                        if item.score.strong() {
                            break;
                        }
                    }
                    Err(error) => {
                        last_error = Some(error);
                        break;
                    }
                }
            }
            if let Some(error) = last_error {
                match error {
                    MatchError::NotFound => {}
                    MatchError::RateLimited(_) => {
                        outcome.rate_limited = true;
                        outcome.notes.push(user_error(source, &error));
                    }
                    other => outcome.notes.push(user_error(source, &other)),
                }
            }
        }
        // 所有源都没有逐字结果时，退回普通 LRC 兜底，保证仍有歌词可用。
        if outcome.lyric.is_none() {
            outcome.lyric = plain_fallback;
        }
    }

    outcome
}

/// 匹配窗口：某来源的曲目信息候选（按匹配度降序，最多 8 条）。
///
/// 信息与歌词不再分两次搜索：这里搜到候选后，直接复用同一候选顺带拉取歌词，
/// 一并塞进 `TrackInfo.text`，界面在封面下方即可预览，应用时一次写入。
/// 歌词策略：搜到逐字就用逐字，没有逐字就用普通 LRC；两者都要能在预览里显示。
/// 因此不要求候选达到高置信度（网易云榜首常是翻唱 / 标注版，评分低但歌词仍可用），
/// 逐条尝试拉取，取到 2 条有效歌词即停以控制风控；源不提供歌词时跳过。
pub(crate) fn search_info(
    providers: &dyn Providers,
    query: &Query,
    source: Source,
) -> Result<Vec<TrackInfo>, String> {
    if !source.supports_info() {
        return Err(format!("{} 不提供曲目信息", source.label()));
    }
    let ranked =
        search_ranked(providers, query, source).map_err(|error| user_error(source, &error))?;
    let can_lyric = source.provides_lyrics();
    let mut infos: Vec<TrackInfo> = ranked
        .iter()
        .take(8)
        .map(|item| to_track_info(source, item))
        .collect();

    if can_lyric {
        let mut lyric_hits = 0usize;
        for (info, item) in infos.iter_mut().zip(ranked.iter().take(8)) {
            if lyric_hits >= 2 {
                break;
            }
            // 匹配窗口是用户主动查看预览，低分候选的歌词也有参考价值（翻唱版歌词通常
            // 与原版一致），所以这里不做 accepted 门槛，只按匹配度顺序逐条尝试。
            if let Ok(Some(text)) = providers.lyrics(source, query, &item.candidate)
                && !text.trim().is_empty()
            {
                let text = text.trim().to_string();
                info.word_lyric = crate::lyrics::has_word_timeline(&text);
                info.text = text;
                lyric_hits += 1;
            }
        }
    }
    Ok(infos)
}

/// 匹配窗口：某来源的歌词候选（最多取 2 条可用歌词，最多尝试 3 条候选）。
/// 界面已统一走 `search_info`，此路径保留作独立歌词检索能力（诊断测试在用）。
#[allow(dead_code)]
pub(crate) fn search_lyrics(
    providers: &dyn Providers,
    query: &Query,
    source: Source,
) -> Result<Vec<LyricChoice>, String> {
    if !source.provides_lyrics() {
        return Err(format!("{} 不提供歌词", source.label()));
    }
    let ranked =
        search_ranked(providers, query, source).map_err(|error| user_error(source, &error))?;
    if ranked.is_empty() {
        return Err(format!("{}：没有找到匹配曲目", source.label()));
    }
    let mut out = Vec::new();
    for item in ranked.iter().take(3) {
        if out.len() >= 2 {
            break;
        }
        match providers.lyrics(source, query, &item.candidate) {
            Ok(Some(text)) if !text.trim().is_empty() => {
                out.push(to_lyric_choice(source, item, text.trim().to_string()));
            }
            Ok(_) | Err(MatchError::NotFound) => {}
            Err(error) => {
                if out.is_empty() {
                    return Err(user_error(source, &error));
                }
                break;
            }
        }
    }
    if out.is_empty() {
        return Err(format!("{}：候选曲目没有可用歌词", source.label()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    type SearchHook = Box<
        dyn Fn(Source, &Query, &model::SearchKeyword) -> Result<Vec<Candidate>, MatchError>
            + Send
            + Sync,
    >;
    type LyricsHook =
        Box<dyn Fn(Source, &Query, &Candidate) -> Result<Option<String>, MatchError> + Send + Sync>;
    type CoverHook = Box<dyn Fn(&str) -> Result<Vec<u8>, MatchError> + Send + Sync>;

    struct FakeProviders {
        search_fn: SearchHook,
        lyrics_fn: LyricsHook,
        cover_fn: CoverHook,
        searches: Mutex<Vec<(Source, String)>>,
        lyric_calls: Mutex<Vec<(Source, String)>>,
    }

    impl FakeProviders {
        fn new(
            search: impl Fn(Source, &Query, &model::SearchKeyword) -> Result<Vec<Candidate>, MatchError>
            + Send
            + Sync
            + 'static,
            lyrics: impl Fn(Source, &Query, &Candidate) -> Result<Option<String>, MatchError>
            + Send
            + Sync
            + 'static,
        ) -> Self {
            Self {
                search_fn: Box::new(search),
                lyrics_fn: Box::new(lyrics),
                cover_fn: Box::new(|_| Ok(vec![7u8; 600])),
                searches: Mutex::new(Vec::new()),
                lyric_calls: Mutex::new(Vec::new()),
            }
        }

        fn with_cover(
            mut self,
            cover: impl Fn(&str) -> Result<Vec<u8>, MatchError> + Send + Sync + 'static,
        ) -> Self {
            self.cover_fn = Box::new(cover);
            self
        }

        fn searches(&self) -> Vec<(Source, String)> {
            self.searches.lock().unwrap().clone()
        }

        fn lyric_calls(&self) -> Vec<(Source, String)> {
            self.lyric_calls.lock().unwrap().clone()
        }
    }

    impl Providers for FakeProviders {
        fn search(
            &self,
            source: Source,
            query: &Query,
            keyword: &model::SearchKeyword,
        ) -> Result<Vec<Candidate>, MatchError> {
            self.searches.lock().unwrap().push((source, keyword.text()));
            (self.search_fn)(source, query, keyword)
        }

        fn lyrics(
            &self,
            source: Source,
            query: &Query,
            candidate: &Candidate,
        ) -> Result<Option<String>, MatchError> {
            self.lyric_calls
                .lock()
                .unwrap()
                .push((source, candidate.id.clone()));
            (self.lyrics_fn)(source, query, candidate)
        }

        fn cover(&self, url: &str) -> Result<Vec<u8>, MatchError> {
            (self.cover_fn)(url)
        }
    }

    fn cand(
        _source: Source,
        id: &str,
        title: &str,
        artist: &str,
        album: &str,
        duration_ms: u32,
    ) -> Candidate {
        Candidate {
            title: title.into(),
            artist: artist.into(),
            artists: model::split_artists(artist),
            album: album.into(),
            duration_ms,
            cover_url: "https://img.test/cover.jpg".into(),
            id: id.into(),
            numeric_id: String::new(),
        }
    }

    fn plan_both() -> MatchPlan<'static> {
        MatchPlan {
            info_sources: &Source::ALL,
            lyric_sources: &Source::LYRIC_ALL,
        }
    }

    #[test]
    fn auto_match_reuses_info_search_for_lyrics_and_caches() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| {
                if source == Source::Netease {
                    Ok(vec![cand(
                        Source::Netease,
                        "n1",
                        "稻香",
                        "周杰伦",
                        "魔杰座",
                        223_000,
                    )])
                } else {
                    Ok(Vec::new())
                }
            },
            // 返回带逐字时间轴的 LRC：逐字优先命中后不再跨源搜索，保持本用例「复用信息搜索」语义。
            |_, _, candidate| Ok(Some(format!("[00:01.00]<00:01.00>{}", candidate.id))),
        );
        let store = Store::memory();
        let query = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let outcome = run_match(&providers, &store, &query, Wants::ALL, &plan_both());
        assert_eq!(outcome.info.as_ref().unwrap().source, Source::Netease);
        assert_eq!(outcome.info.as_ref().unwrap().score, 100);
        assert!(outcome.cover.is_some());
        assert_eq!(outcome.lyric.as_deref(), Some("[00:01.00]<00:01.00>n1"));
        // 信息阶段搜索一次网易云，歌词阶段复用同一来源候选，不再搜索其它来源。
        assert_eq!(
            providers.searches(),
            vec![(Source::Netease, "稻香 周杰伦".into())]
        );
        assert_eq!(
            providers.lyric_calls(),
            vec![(Source::Netease, "n1".into())]
        );

        // 只补歌词时直接命中持久缓存，不再发任何请求。
        let lyric_only = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, true, false),
            &plan_both(),
        );
        assert_eq!(lyric_only.lyric.as_deref(), Some("[00:01.00]<00:01.00>n1"));
        assert!(
            lyric_only
                .notes
                .iter()
                .any(|note| note.contains("歌词缓存命中"))
        );
        assert_eq!(providers.searches().len(), 1);
        assert_eq!(providers.lyric_calls().len(), 1);
    }

    #[test]
    fn search_falls_back_to_title_only_when_first_keyword_finds_nothing() {
        let providers = FakeProviders::new(
            |source, _query, keyword| {
                if source == Source::Netease && keyword.text() == "稻香" {
                    Ok(vec![cand(Source::Netease, "n1", "稻香", "周杰伦", "", 0)])
                } else {
                    Ok(vec![Candidate::default()])
                }
            },
            |_, _, _| Ok(None),
        );
        // 空标题候选会被过滤：上面默认 Candidate 的 title 为空，打分 0。
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, false, true),
            &MatchPlan {
                info_sources: &[Source::Netease],
                lyric_sources: &[],
            },
        );
        assert_eq!(outcome.info.as_ref().unwrap().title, "稻香");
        let searches = providers.searches();
        assert_eq!(searches.len(), 2);
        assert_eq!(searches[0].1, "稻香 周杰伦");
        assert_eq!(searches[1].1, "稻香");
    }

    #[test]
    fn rate_limited_source_falls_through_to_next_provider() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| match source {
                Source::Netease => Err(MatchError::RateLimited("触发访问频率限制".into())),
                Source::Kugou => Ok(vec![cand(Source::Kugou, "k1", "稻香", "周杰伦", "", 0)]),
                _ => Ok(Vec::new()),
            },
            |_, _, _| Ok(None),
        );
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, false, true),
            &MatchPlan {
                info_sources: &[Source::Netease, Source::Kugou],
                lyric_sources: &[],
            },
        );
        let info = outcome.info.clone().unwrap();
        assert_eq!(info.source, Source::Kugou);
        assert!(outcome.rate_limited, "限流来源应被标记，便于整库匹配刹车");
        assert!(outcome.notes.iter().any(|note| note.contains("网易云")));
        assert_eq!(
            providers.searches(),
            vec![
                (Source::Netease, "稻香 周杰伦".to_string()),
                (Source::Kugou, "稻香 周杰伦".to_string()),
            ]
        );
    }

    #[test]
    fn old_plain_kugou_cache_is_refreshed_for_word_timeline() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| match source {
                Source::Kugou => Ok(vec![cand(Source::Kugou, "k1", "稻香", "周杰伦", "", 0)]),
                _ => Ok(Vec::new()),
            },
            |_, _, _| Ok(Some("[00:01.00]<00:01.00>稻<00:01.50>香".into())),
        );
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        store.put_lyric(
            &query,
            Source::Kugou,
            "稻香",
            "周杰伦",
            "",
            100,
            "[00:01.00]稻香",
        );
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, true, false),
            &MatchPlan {
                info_sources: &[],
                lyric_sources: &[Source::Kugou],
            },
        );
        assert!(
            outcome
                .lyric
                .as_deref()
                .is_some_and(|text| text.contains("<00:01.00>"))
        );
        assert_eq!(providers.lyric_calls(), vec![(Source::Kugou, "k1".into())]);
    }

    #[test]
    fn pure_music_mapping_skips_all_requests() {
        let providers = FakeProviders::new(
            |_, _, _| Err(MatchError::Unavailable("不应发起请求".into())),
            |_, _, _| Err(MatchError::Unavailable("不应发起请求".into())),
        );
        let store = Store::memory();
        let query = Query::new("River Flows in You", "Yiruma");
        store.mark_pure_music(&query);
        let outcome = run_match(&providers, &store, &query, Wants::ALL, &plan_both());
        assert!(outcome.info.is_none() && outcome.lyric.is_none() && outcome.cover.is_none());
        assert!(outcome.notes.iter().any(|note| note.contains("纯音乐")));
        assert!(providers.searches().is_empty());
        assert!(providers.lyric_calls().is_empty());
    }

    #[test]
    fn mapping_rewrites_keyword_and_prefers_recorded_source() {
        let providers = FakeProviders::new(
            |source, _query, keyword| {
                if source == Source::QQMusic {
                    assert!(keyword.text().starts_with("晴天"));
                    Ok(vec![cand(
                        Source::QQMusic,
                        "q1",
                        "晴天",
                        "周杰伦",
                        "叶惠美",
                        269_000,
                    )])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, _| Ok(None),
        );
        let store = Store::memory();
        let query = Query::new("晴天 (Live)", "周杰伦");
        store.remember_mapping(&query, "晴天", "周杰伦", "叶惠美", Source::QQMusic);
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, false, true),
            &MatchPlan {
                info_sources: &[Source::Netease, Source::QQMusic],
                lyric_sources: &[],
            },
        );
        assert_eq!(outcome.info.unwrap().source, Source::QQMusic);
        // 记录来源排在最前，命中后不再搜索排在前面的网易云。
        assert_eq!(providers.searches().len(), 1);
        assert_eq!(providers.searches()[0].0, Source::QQMusic);
        assert_eq!(providers.searches()[0].1, "晴天 周杰伦");
    }

    #[test]
    fn strong_candidate_without_lyrics_moves_to_next_source() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| match source {
                Source::Netease => Ok(vec![cand(Source::Netease, "n1", "稻香", "周杰伦", "", 0)]),
                Source::Kugou => Ok(vec![cand(Source::Kugou, "k1", "稻香", "周杰伦", "", 0)]),
                _ => Ok(Vec::new()),
            },
            |source, _, candidate| match (source, candidate.id.as_str()) {
                (Source::Netease, "n1") => Ok(None),
                (Source::Kugou, "k1") => Ok(Some("[00:01.00]kugou".into())),
                _ => Ok(None),
            },
        );
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, true, false),
            &MatchPlan {
                info_sources: &[],
                lyric_sources: &[Source::Netease, Source::Kugou],
            },
        );
        assert_eq!(outcome.lyric.as_deref(), Some("[00:01.00]kugou"));
        assert_eq!(
            providers.lyric_calls(),
            vec![
                (Source::Netease, "n1".to_string()),
                (Source::Kugou, "k1".to_string()),
            ]
        );
    }

    #[test]
    fn weak_candidate_tries_second_candidate_before_switching_source() {
        let providers = FakeProviders::new(
            |source, _query, keyword| {
                if source == Source::Kugou && keyword.artist.is_empty() {
                    // 两首都只是低置信度（标题差一字 / 多一位艺人，时长偏差大）。
                    Ok(vec![
                        cand(Source::Kugou, "first", "稻香2", "周杰伦", "", 300_000),
                        cand(
                            Source::Kugou,
                            "second",
                            "稻香3",
                            "周杰伦 / 某人",
                            "",
                            300_000,
                        ),
                    ])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, candidate| {
                if candidate.id == "second" {
                    Ok(Some("[00:01.00]second".into()))
                } else {
                    Ok(None)
                }
            },
        );
        let store = Store::memory();
        let query = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: String::new(),
            duration_ms: 223_000,
        };
        let outcome = run_match(
            &providers,
            &store,
            &query,
            Wants::new(false, true, false),
            &MatchPlan {
                info_sources: &[],
                lyric_sources: &[Source::Kugou],
            },
        );
        // 两首低置信度候选按分数排序：第一首没有歌词，试第二首命中。
        assert_eq!(outcome.lyric.as_deref(), Some("[00:01.00]second"));
        assert_eq!(
            providers.lyric_calls(),
            vec![
                (Source::Kugou, "first".to_string()),
                (Source::Kugou, "second".to_string()),
            ]
        );
    }

    #[test]
    fn cover_failure_still_returns_info_and_lyrics() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| {
                if source == Source::Netease {
                    Ok(vec![cand(Source::Netease, "n1", "稻香", "周杰伦", "", 0)])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, _| Ok(Some("[00:01.00]hi".into())),
        )
        .with_cover(|_| Err(MatchError::NotFound));
        let store = Store::memory();
        let query = Query::new("稻香", "周杰伦");
        let outcome = run_match(&providers, &store, &query, Wants::ALL, &plan_both());
        assert!(outcome.info.is_some());
        assert!(outcome.cover.is_none());
        assert!(outcome.lyric.is_some());
        assert!(
            outcome
                .notes
                .iter()
                .any(|note| note.contains("封面下载失败"))
        );
    }

    #[test]
    fn picker_search_api_returns_scores_and_errors() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| {
                if source == Source::Netease {
                    Ok(vec![cand(
                        Source::Netease,
                        "n1",
                        "稻香",
                        "周杰伦",
                        "魔杰座",
                        223_000,
                    )])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, _| Ok(Some("[00:01.00]hi".into())),
        );
        let query = Query {
            title: "稻香".into(),
            artist: "周杰伦".into(),
            album: "魔杰座".into(),
            duration_ms: 223_000,
        };
        let info = search_info(&providers, &query, Source::Netease).unwrap();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].score, 100);
        // 信息与歌词统一为一次搜索：候选自带歌词正文，不再单独搜一遍。
        assert_eq!(info[0].text, "[00:01.00]hi");
        let lyrics = search_lyrics(&providers, &query, Source::Netease).unwrap();
        assert_eq!(lyrics.len(), 1);
        assert_eq!(lyrics[0].score, 100);
        assert_eq!(lyrics[0].text, "[00:01.00]hi");

        let empty = search_info(&providers, &query, Source::Kugou).unwrap();
        assert!(empty.is_empty());
        assert!(search_lyrics(&providers, &query, Source::ITunes).is_err());
        assert!(search_lyrics(&providers, &query, Source::Kugou).is_err());
    }

    #[test]
    fn search_info_previews_lyrics_even_for_low_score_candidates() {
        // 网易云搜索榜首常是翻唱 / 标注版（如「晴天 (原唱 周杰伦) RyaVocal」），
        // 评分不达 accepted。匹配窗口是用户主动查看预览，这类候选的普通歌词也要能显示。
        let providers = FakeProviders::new(
            |source, _query, _keyword| {
                if source == Source::Netease {
                    Ok(vec![cand(
                        Source::Netease,
                        "n1",
                        "晴天 (原唱 周杰伦)",
                        "RyaVocal",
                        "",
                        0,
                    )])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, _| Ok(Some("[00:01.00]故事的小黄花".into())),
        );
        let query = Query::new("晴天", "周杰伦");
        let info = search_info(&providers, &query, Source::Netease).unwrap();
        assert_eq!(info.len(), 1);
        // 低分候选（歌手不匹配、时长未知）依然带回普通 LRC 供预览。
        assert_eq!(info[0].text, "[00:01.00]故事的小黄花");
        assert!(!info[0].word_lyric, "普通 LRC 不应被标记为逐字");
        assert!(
            model::score(
                &query,
                &cand(
                    Source::Netease,
                    "n1",
                    "晴天 (原唱 周杰伦)",
                    "RyaVocal",
                    "",
                    0
                )
            )
            .accepted()
                == false
        );
    }

    #[test]
    fn search_info_brings_lyrics_without_second_search() {
        let providers = FakeProviders::new(
            |source, _query, _keyword| {
                if source == Source::Kugou {
                    Ok(vec![
                        cand(Source::Kugou, "k1", "稻香", "周杰伦", "魔杰座", 223_000),
                        cand(Source::Kugou, "k2", "稻香", "周杰伦", "魔杰座", 223_000),
                        cand(Source::Kugou, "k3", "稻香", "周杰伦", "魔杰座", 223_000),
                    ])
                } else {
                    Ok(Vec::new())
                }
            },
            |_, _, candidate| {
                if candidate.id == "k1" || candidate.id == "k2" {
                    Ok(Some("[00:00.000]<00:00.000>稻<00:00.500>香".into()))
                } else {
                    Ok(None)
                }
            },
        );
        let query = Query::new("稻香", "周杰伦");
        let info = search_info(&providers, &query, Source::Kugou).unwrap();

        // 信息 + 歌词一次带回，前两条带逐字歌词，第三条因达到上限不再拉歌词。
        assert_eq!(info.len(), 3);
        assert_eq!(info[0].text, "[00:00.000]<00:00.000>稻<00:00.500>香");
        assert!(info[0].word_lyric, "行内时间轴应被识别为逐字歌词");
        assert_eq!(info[1].text, "[00:00.000]<00:00.000>稻<00:00.500>香");
        assert!(info[2].text.is_empty(), "取到 2 条歌词后停止，控制风控");

        // 只发了一次搜索（复用同一候选拉歌词），没有为歌词再搜一遍。
        assert_eq!(providers.searches().len(), 1, "一次搜索不应拆成两次");
        // 歌词详情复用搜索候选 id，取到 2 条即停，第三条不再请求。
        assert_eq!(
            providers.lyric_calls(),
            vec![(Source::Kugou, "k1".into()), (Source::Kugou, "k2".into())]
        );
    }
}
