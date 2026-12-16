//! Windows 系统媒体控制（SMTC）：把播放器接入系统媒体浮层 / 锁屏 / 键盘媒体键。
//!
//! 设计要点：
//! - WinRT 对象（MediaPlayer / SystemMediaTransportControls）只能在创建它的线程使用，
//!   因此专门开一个 STA 工作线程持有它们；UI 线程只通过 channel 发「更新元数据」指令。
//! - 媒体键（播放 / 暂停 / 上一曲 / 下一曲）由 ButtonPressed 事件回调捕获，
//!   再经 channel 回传 UI 线程执行，绝不在 WinRT 回调里碰播放器状态。
//! - 全模块仅在 Windows 编译；非 Windows 平台提供空实现，调用方无需条件编译。

#[cfg(windows)]
mod imp {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::MediaPlaybackStatus;
    use windows::Media::Playback::MediaPlayer;
    use windows::Media::{
        MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
    };
    use windows::Storage::Streams::{
        DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
    };
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    use windows::core::HSTRING;

    /// 系统媒体键动作（回传 UI 线程执行）。
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SmtcButton {
        Play,
        Pause,
        Next,
        Previous,
        Stop,
    }

    /// UI 线程 → SMTC 工作线程的元数据更新指令。
    pub struct SmtcUpdate {
        pub title: String,
        pub artist: String,
        pub album: String,
        pub playing: bool,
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
            std::thread::Builder::new()
                .name("smtc-worker".to_string())
                .spawn(move || worker(rx, button_tx))
                .ok()?;
            Some(Self { tx })
        }

        /// 推送当前曲目信息；工作线程忙 / 已退出时静默丢弃，不影响播放。
        pub fn update(&self, update: SmtcUpdate) {
            let _ = self.tx.send(update);
        }
    }

    fn worker(rx: Receiver<SmtcUpdate>, button_tx: Sender<SmtcButton>) {
        // 用 MTA 初始化 COM：本线程阻塞在 recv() 上不会泵消息，STA 的媒体键回调
        // 会因无消息循环而丢失；MTA 的事件派发走 COM 线程池，无需消息泵。
        // 初始化失败则跳过 SMTC，绝不影响播放器本身。
        if let Err(reason) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            tracing::warn!(error = %reason, "SMTC COM 初始化失败，跳过系统媒体控制");
            return;
        }
        let controls = match init_controls(button_tx) {
            Some(controls) => controls,
            None => return,
        };
        let mut last_cover_key: Vec<u8> = Vec::new();
        while let Ok(update) = rx.recv() {
            apply_update(&controls, &update, &mut last_cover_key);
        }
        let _ = controls.SetIsEnabled(false);
    }

    /// 创建 MediaPlayer（持有 SMTC 的所有者）+ 注册媒体键回调。
    fn init_controls(button_tx: Sender<SmtcButton>) -> Option<SystemMediaTransportControls> {
        let player = match MediaPlayer::new() {
            Ok(player) => player,
            Err(reason) => {
                tracing::warn!(error = %reason, "SMTC MediaPlayer 创建失败");
                return None;
            }
        };
        let controls = match player.SystemMediaTransportControls() {
            Ok(controls) => controls,
            Err(reason) => {
                tracing::warn!(error = %reason, "SMTC 控件获取失败");
                return None;
            }
        };
        let _ = controls.SetIsEnabled(true);
        let _ = controls.SetIsPlayEnabled(true);
        let _ = controls.SetIsPauseEnabled(true);
        let _ = controls.SetIsStopEnabled(true);
        let _ = controls.SetIsNextEnabled(true);
        let _ = controls.SetIsPreviousEnabled(true);

        let handler = TypedEventHandler::new(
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
                    let _ = button_tx.send(action);
                }
                Ok(())
            },
        );
        if let Err(reason) = controls.ButtonPressed(&handler) {
            tracing::warn!(error = %reason, "SMTC 媒体键注册失败");
        }
        Some(controls)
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
        let _ = controls.SetPlaybackStatus(status);

        let Ok(updater) = controls.DisplayUpdater() else {
            return;
        };
        let _ = updater.SetType(MediaPlaybackType::Music);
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
            } else if let Some(reference) = thumbnail_from_bytes(cover) {
                let _ = updater.SetThumbnail(&reference);
            }
            *last_cover = cover.clone();
        }
        let _ = updater.Update();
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

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum SmtcButton {
        Play,
        Pause,
        Next,
        Previous,
        Stop,
    }

    pub struct SmtcUpdate {
        pub title: String,
        pub artist: String,
        pub album: String,
        pub playing: bool,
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
