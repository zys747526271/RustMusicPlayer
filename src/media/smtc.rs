//! Windows 系统媒体控制（SMTC）：把播放器接入系统媒体浮层 / 锁屏 / 键盘媒体键。
//!
//! 设计要点：
//! - WinRT 对象（MediaPlayer / SystemMediaTransportControls）只能在创建它的线程使用，
//!   因此专门开一个 MTA 工作线程持有它们；UI 线程只通过 channel 发「更新元数据」指令。
//! - `MediaPlayer` 必须一直存活，否则它拥有的 SMTC 会被系统撤销，Win+A 不会显示卡片。
//! - 媒体键与进度跳转由事件回调捕获，再经 channel 回传 UI 线程执行。
//! - 全模块仅在 Windows 编译；非 Windows 平台提供空实现，调用方无需条件编译。

#[cfg(windows)]
mod imp {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::Duration;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::MediaPlaybackStatus;
    use windows::Media::Playback::MediaPlayer;
    use windows::Media::{
        MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs, SystemMediaTransportControls,
        SystemMediaTransportControlsButton, SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::{
        DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::core::HSTRING;

    /// 进程级 AppUserModelID + SMTC 卡片上显示的应用名。
    /// 未打包的 Win32 程序不设置 AUMID 时，Win+A 媒体卡片会显示「未知应用」。
    const APP_USER_MODEL_ID: &str = "Yunlv.Music.Player";
    const APP_DISPLAY_NAME: &str = "韵律Music";

    /// 系统媒体键动作（回传 UI 线程执行）。
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SmtcButton {
        Play,
        Pause,
        Next,
        Previous,
        Stop,
        Seek(Duration),
    }

    /// UI 线程 → SMTC 工作线程的元数据更新指令。
    pub struct SmtcUpdate {
        pub title: String,
        pub artist: String,
        pub album: String,
        pub playing: bool,
        pub position: Duration,
        pub duration: Duration,
        /// 封面字节（JPEG/PNG）；None 表示保留上一张，Some(空) 表示清除。
        pub cover: Option<Vec<u8>>,
    }

    /// 可克隆的句柄，供 UI 线程更新媒体信息；析构即关闭工作线程。
    pub struct SmtcHandle {
        tx: Sender<SmtcUpdate>,
    }

    impl SmtcHandle {
        /// 初始化 SMTC；失败（旧系统 / WinRT 不可用）时返回 None，程序仍可正常播放。
        pub fn start(button_tx: Sender<SmtcButton>) -> Option<Self> {
            let (tx, rx) = channel();
            let worker = std::thread::Builder::new()
                .name("smtc-worker".to_string())
                .spawn(move || worker(rx, button_tx))
                .ok()?;
            tracing::info!(thread = ?worker.thread().id(), "SMTC 工作线程已启动");
            Some(Self { tx })
        }

        /// 推送当前曲目信息；工作线程忙 / 已退出时静默丢弃，不影响播放。
        pub fn update(&self, update: SmtcUpdate) {
            let _ = self.tx.send(update);
        }
    }

    struct SmtcState {
        // 必须保活：MediaPlayer 被 drop 后其 SMTC 实例会被系统撤销。
        _player: MediaPlayer,
        controls: SystemMediaTransportControls,
    }

    fn worker(rx: Receiver<SmtcUpdate>, button_tx: Sender<SmtcButton>) {
        // SMTC 的线程模型是 MTA；本线程阻塞在 recv() 上不会泵消息，
        // MTA 的事件派发走 COM 线程池，无需消息泵。
        if let Err(reason) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            tracing::warn!(error = %reason, "SMTC COM 初始化失败，跳过系统媒体控制");
            return;
        }
        // 未打包的 Win32 程序若不设置 AppUserModelID，Win+A 媒体卡片会把应用名显示成
        // 「未知应用」。这里在进程级设置一次稳定的 AUMID（整个进程只需一次，重复调用无害）。
        if let Err(reason) =
            unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(APP_USER_MODEL_ID)) }
        {
            tracing::warn!(error = %reason, "SMTC 设置 AppUserModelID 失败，卡片可能显示「未知应用」");
        }
        let state = match init_controls(button_tx) {
            Some(state) => state,
            None => return,
        };
        let mut last_cover_key: Vec<u8> = Vec::new();
        while let Ok(update) = rx.recv() {
            apply_update(&state.controls, &update, &mut last_cover_key);
        }
        let _ = state.controls.SetIsEnabled(false);
    }

    /// 创建 MediaPlayer（持有 SMTC 的所有者）+ 注册媒体键 / 进度跳转回调。
    fn init_controls(button_tx: Sender<SmtcButton>) -> Option<SmtcState> {
        let player = match MediaPlayer::new() {
            Ok(player) => player,
            Err(reason) => {
                tracing::warn!(error = %reason, "SMTC MediaPlayer 创建失败");
                return None;
            }
        };
        // 手动 SMTC 必须关掉 MediaPlayer 的自动命令管理，否则两者会互相抢占状态。
        if let Ok(manager) = player.CommandManager()
            && let Err(reason) = manager.SetIsEnabled(false)
        {
            tracing::warn!(error = %reason, "SMTC 关闭自动命令管理失败");
        }
        let controls = match player.SystemMediaTransportControls() {
            Ok(controls) => controls,
            Err(reason) => {
                tracing::warn!(error = %reason, "SMTC 控件获取失败");
                return None;
            }
        };
        for (name, result) in [
            ("IsEnabled", controls.SetIsEnabled(true)),
            ("IsPlayEnabled", controls.SetIsPlayEnabled(true)),
            ("IsPauseEnabled", controls.SetIsPauseEnabled(true)),
            ("IsStopEnabled", controls.SetIsStopEnabled(true)),
            ("IsNextEnabled", controls.SetIsNextEnabled(true)),
            ("IsPreviousEnabled", controls.SetIsPreviousEnabled(true)),
        ] {
            if let Err(reason) = result {
                tracing::warn!(field = name, error = %reason, "SMTC 启用控件字段失败");
            }
        }
        match controls.IsEnabled() {
            Ok(true) => tracing::info!("SMTC IsEnabled = true"),
            Ok(false) => tracing::warn!("SMTC IsEnabled 仍为 false，系统媒体卡片可能不显示"),
            Err(reason) => tracing::warn!(error = %reason, "SMTC 读取 IsEnabled 失败"),
        }

        // 两个事件处理器各自持有独立 Sender：button 用 clone，原始留给 seek。
        let button_tx_handler = button_tx.clone();
        let button_handler = TypedEventHandler::new(
            move |_: windows::core::Ref<'_, SystemMediaTransportControls>,
                  args: windows::core::Ref<
                '_,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >| {
                let Some(event) = &*args else {
                    return Ok(());
                };
                let button = match event.Button() {
                    Ok(button) => button,
                    Err(_) => return Ok(()),
                };
                let action = if button == SystemMediaTransportControlsButton::Play {
                    Some(SmtcButton::Play)
                } else if button == SystemMediaTransportControlsButton::Pause {
                    Some(SmtcButton::Pause)
                } else if button == SystemMediaTransportControlsButton::Next {
                    Some(SmtcButton::Next)
                } else if button == SystemMediaTransportControlsButton::Previous {
                    Some(SmtcButton::Previous)
                } else if button == SystemMediaTransportControlsButton::Stop {
                    Some(SmtcButton::Stop)
                } else {
                    None
                };
                if let Some(action) = action {
                    let _ = button_tx_handler.send(action);
                }
                Ok(())
            },
        );
        if let Err(reason) = controls.ButtonPressed(&button_handler) {
            tracing::warn!(error = %reason, "SMTC 媒体键注册失败");
        }

        let seek_tx = button_tx.clone();
        let seek_handler = TypedEventHandler::new(
            move |_: windows::core::Ref<'_, SystemMediaTransportControls>,
                  args: windows::core::Ref<'_, PlaybackPositionChangeRequestedEventArgs>| {
                let Some(event) = &*args else {
                    return Ok(());
                };
                if let Ok(span) = event.RequestedPlaybackPosition() {
                    let position = Duration::from_secs_f64(span.Duration as f64 / 10_000_000.0);
                    let _ = seek_tx.send(SmtcButton::Seek(position));
                }
                Ok(())
            },
        );
        if let Err(reason) = controls.PlaybackPositionChangeRequested(&seek_handler) {
            tracing::warn!(error = %reason, "SMTC 进度跳转注册失败");
        }

        Some(SmtcState {
            _player: player,
            controls,
        })
    }

    fn apply_update(
        controls: &SystemMediaTransportControls,
        update: &SmtcUpdate,
        last_cover: &mut Vec<u8>,
    ) {
        let status = if update.playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        };
        if let Err(reason) = controls.SetPlaybackStatus(status) {
            tracing::warn!(error = %reason, "SMTC 播放状态更新失败");
        }
        if let Err(reason) = update_timeline(controls, update) {
            tracing::warn!(error = %reason, "SMTC 进度更新失败");
        }

        let Ok(updater) = controls.DisplayUpdater() else {
            tracing::warn!("SMTC DisplayUpdater 获取失败");
            return;
        };
        if let Err(reason) = updater.SetType(MediaPlaybackType::Music) {
            tracing::warn!(error = %reason, "SMTC 设置音乐类型失败");
        }
        // 卡片左上角的应用显示名：未设置时系统回退成「未知应用」。
        if let Err(reason) = updater.SetAppMediaId(&HSTRING::from(APP_DISPLAY_NAME)) {
            tracing::warn!(error = %reason, "SMTC 设置应用显示名失败");
        }
        if let Ok(music) = updater.MusicProperties() {
            let _ = music.SetTitle(&HSTRING::from(update.title.as_str()));
            let _ = music.SetArtist(&HSTRING::from(update.artist.as_str()));
            let _ = music.SetAlbumTitle(&HSTRING::from(update.album.as_str()));
        }
        if let Some(cover) = update.cover.as_ref()
            && cover.as_slice() != last_cover.as_slice()
        {
            if cover.is_empty() {
                let _ = updater.SetThumbnail(None);
            } else if let Some(reference) = thumbnail_from_bytes(cover)
                && let Err(reason) = updater.SetThumbnail(&reference)
            {
                tracing::warn!(error = %reason, "SMTC 封面更新失败");
            }
            *last_cover = cover.clone();
        }
        if let Err(reason) = updater.Update() {
            tracing::warn!(error = %reason, "SMTC DisplayUpdater.Update 失败");
        } else {
            tracing::debug!(title = %update.title, playing = update.playing, "SMTC 元数据已推送");
        }
    }

    fn update_timeline(
        controls: &SystemMediaTransportControls,
        update: &SmtcUpdate,
    ) -> windows::core::Result<()> {
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        let ticks = |duration: Duration| (duration.as_secs_f64() * 10_000_000.0) as i64;
        timeline.SetStartTime(TimeSpan { Duration: 0 })?;
        timeline.SetMinSeekTime(TimeSpan { Duration: 0 })?;
        timeline.SetEndTime(TimeSpan {
            Duration: ticks(update.duration),
        })?;
        timeline.SetMaxSeekTime(TimeSpan {
            Duration: ticks(update.duration),
        })?;
        timeline.SetPosition(TimeSpan {
            Duration: ticks(update.position).min(ticks(update.duration)),
        })?;
        controls.UpdateTimelineProperties(&timeline)
    }

    /// 把封面字节包成 WinRT 内存流引用（系统媒体浮层显示的专辑图）。
    fn thumbnail_from_bytes(bytes: &[u8]) -> Option<RandomAccessStreamReference> {
        let stream = InMemoryRandomAccessStream::new().ok()?;
        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(bytes).ok()?;
        writer.StoreAsync().ok()?;
        writer.FlushAsync().ok()?;
        let _ = writer.Close();
        let reference = RandomAccessStreamReference::CreateFromStream(&stream).ok()?;
        Some(reference)
    }
}

#[cfg(windows)]
pub(crate) use imp::{SmtcButton, SmtcHandle, SmtcUpdate};

#[cfg(not(windows))]
#[allow(dead_code)]
mod stub {
    use std::sync::mpsc::Sender;
    use std::time::Duration;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SmtcButton {
        Play,
        Pause,
        Next,
        Previous,
        Stop,
        Seek(Duration),
    }

    pub struct SmtcUpdate {
        pub title: String,
        pub artist: String,
        pub album: String,
        pub playing: bool,
        pub position: Duration,
        pub duration: Duration,
        pub cover: Option<Vec<u8>>,
    }

    pub struct SmtcHandle;

    impl SmtcHandle {
        pub fn start(_button_tx: Sender<SmtcButton>) -> Option<Self> {
            None
        }
        pub fn update(&self, _update: SmtcUpdate) {}
    }
}

#[cfg(not(windows))]
pub(crate) use stub::{SmtcButton, SmtcHandle, SmtcUpdate};
