use crate::effects::{self, EqSettings};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// 只创建一个输出设备句柄和一个 Player，切歌时复用，避免反复打开音频设备。
///
/// 音效链：解码器 → 十段均衡器 → 低音增强 → 混响 → Player。
/// 所有参数放在同一个 `Arc<RwLock<EqSettings>>` 里，界面调整立刻生效（无需重新载入音频）。
pub struct AudioEngine {
    _device: MixerDeviceSink,
    player: Player,
    volume: f32,
    eq: Arc<RwLock<EqSettings>>,
    /// 当前曲目，便于重新应用音效 / 恢复播放
    current: Option<PathBuf>,
}

impl AudioEngine {
    pub fn new() -> Result<Self, String> {
        let mut device = DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
        // 正常退出时不要打印 "Dropping DeviceSink..." 到 stderr
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());
        Ok(Self {
            _device: device,
            player,
            volume: 0.7,
            eq: Arc::new(RwLock::new(EqSettings::default())),
            current: None,
        })
    }

    pub fn play(&mut self, path: &Path) -> Result<(), String> {
        let file = File::open(path).map_err(|e| {
            tracing::error!(path = %path.display(), error = %e, "打开音频文件失败");
            e.to_string()
        })?;
        let decoder = Decoder::try_from(file).map_err(|e| {
            tracing::error!(path = %path.display(), error = %e, "音频解码失败（格式不支持或文件损坏）");
            e.to_string()
        })?;
        // 统一音效链：均衡 → 低音 → 混响 → 立体声展宽，阶段顺序与直通规则
        // 都集中在 effects::EffectChain，新增效果只改一处。
        let source = effects::EffectChain::new(decoder, self.eq.clone());
        self.player.clear();
        self.player.append(source);
        self.player.set_volume(self.volume);
        self.player.play();
        self.current = Some(path.to_path_buf());
        Ok(())
    }

    pub fn play_resume(&mut self) {
        self.player.play();
    }

    pub fn pause(&mut self) {
        self.player.pause();
    }

    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }

    pub fn empty(&self) -> bool {
        self.player.empty()
    }

    pub fn stop(&mut self) {
        self.player.clear();
        self.current = None;
    }

    pub fn position(&self) -> Duration {
        self.player.get_pos()
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.player.set_volume(self.volume);
    }

    pub fn seek(&mut self, pos: Duration) -> Result<(), String> {
        self.player.try_seek(pos).map_err(|e| e.to_string())
    }

    /// 更新均衡器参数（下一帧起生效）。
    pub fn set_eq(&mut self, settings: &EqSettings) {
        if let Ok(mut slot) = self.eq.write() {
            *slot = settings.clone();
        }
    }
}
