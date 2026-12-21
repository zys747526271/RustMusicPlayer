use crate::effects::{self, DspMode, EqSettings};
use crate::media::analysis::{AnalysisSnapshot, AnalysisTap, GlowDriver};
use crate::media::fx_engine::{self, DSP_EQ, DSP_FX, DSP_OFF, FxControl, SharedFxControl};
use crate::media::opus_source::OpusSource;
use opus_pure::OggOpusReader;
use rodio::source::SeekError;
use rodio::{
    ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Sample, SampleRate, Source,
};
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// 统一解码源：symphonia 支持的常规格式 + 纯 Rust OGG-Opus。
enum AudioSource {
    Native(Decoder<BufReader<File>>),
    /// OpusSource 内含 108KB 的解码缓冲，装箱避免把整个枚举撑大。
    Opus(Box<OpusSource>),
}

impl Iterator for AudioSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            AudioSource::Native(decoder) => decoder.next(),
            AudioSource::Opus(opus) => opus.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            AudioSource::Native(decoder) => decoder.size_hint(),
            AudioSource::Opus(opus) => opus.size_hint(),
        }
    }
}

impl Source for AudioSource {
    fn current_span_len(&self) -> Option<usize> {
        match self {
            AudioSource::Native(decoder) => decoder.current_span_len(),
            AudioSource::Opus(opus) => opus.current_span_len(),
        }
    }

    fn channels(&self) -> ChannelCount {
        match self {
            AudioSource::Native(decoder) => decoder.channels(),
            AudioSource::Opus(opus) => opus.channels(),
        }
    }

    fn sample_rate(&self) -> SampleRate {
        match self {
            AudioSource::Native(decoder) => decoder.sample_rate(),
            AudioSource::Opus(opus) => opus.sample_rate(),
        }
    }

    fn total_duration(&self) -> Option<Duration> {
        match self {
            AudioSource::Native(decoder) => decoder.total_duration(),
            AudioSource::Opus(opus) => opus.total_duration(),
        }
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        match self {
            AudioSource::Native(decoder) => decoder.try_seek(pos),
            AudioSource::Opus(opus) => opus.try_seek(pos),
        }
    }
}

/// 嗅探文件是否为 Ogg 容器且首段为 Opus 流（"OggS" + "OpusHead"）。
fn is_ogg_opus(file: &mut File) -> std::io::Result<bool> {
    let mut head = [0u8; 64];
    let n = file.read(&mut head)?;
    let block = &head[..n];
    Ok(block.windows(4).any(|w| w == b"OggS") && block.windows(8).any(|w| w == b"OpusHead"))
}

/// 只创建一个输出设备句柄和一个 Player，切歌时复用，避免反复打开音频设备。
///
/// 音效链：解码器 → EffectChain（FX 预设 / 十段均衡 / APO 原生链）→ Player。
/// 参数经 `Arc<FxControl>` 原子快照无锁同步，界面调整立刻生效（无需重新载入音频）。
pub struct AudioEngine {
    _device: MixerDeviceSink,
    player: Player,
    volume: f32,
    /// 无锁参数控制块：UI 写原子，音频回调只读原子。
    control: SharedFxControl,
    /// 当前曲目，便于重新应用音效 / 恢复播放
    current: Option<PathBuf>,
    /// 呼吸光圈分析结果（音频线程写、UI 线程读）
    snapshot: Arc<AnalysisSnapshot>,
    /// 当前驱动模式，可在设置里切换而无需重新播放
    driver: Arc<RwLock<GlowDriver>>,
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
            control: Arc::new(FxControl::new()),
            current: None,
            snapshot: Arc::new(AnalysisSnapshot::default()),
            driver: Arc::new(RwLock::new(GlowDriver::Off)),
        })
    }

    /// 供 UI 读取的分析快照（驱动为 Off 时读到的值恒为 0）。
    pub fn analysis(&self) -> Arc<AnalysisSnapshot> {
        self.snapshot.clone()
    }

    /// 切换呼吸光圈驱动，立即对正在播放的曲目生效。
    pub fn set_glow_driver(&self, driver: GlowDriver) {
        if let Ok(mut slot) = self.driver.write() {
            *slot = driver;
        }
    }

    pub fn play(&mut self, path: &Path) -> Result<(), String> {
        let mut file = File::open(path).map_err(|e| {
            tracing::error!(path = %path.display(), error = %e, "打开音频文件失败");
            e.to_string()
        })?;
        let opus = is_ogg_opus(&mut file).unwrap_or(false);
        // File::read 会移动游标，回到文件头再交给对应解码器。
        file.rewind().map_err(|e| e.to_string())?;
        let source: AudioSource = if opus {
            tracing::info!(path = %path.display(), "使用纯 Rust OGG-Opus 解码器");
            let reader = OggOpusReader::new(BufReader::new(file)).map_err(|e| {
                tracing::error!(path = %path.display(), error = %e, "OGG-Opus 容器解析失败");
                e.to_string()
            })?;
            AudioSource::Opus(Box::new(OpusSource::new(reader).map_err(|e| {
                tracing::error!(path = %path.display(), error = %e, "OGG-Opus 解码器初始化失败");
                e
            })?))
        } else {
            // 关键：显式给出 byte_len + coarse seek + seekable。
            // `Decoder::try_from` 默认走 Accurate seek，MP3/Vorbis 这类没有 time base 的文件
            // 在向后跳转（拖回已播放位置、点歌词跳回）时会报
            // "Symphonia decoder returned an error: AccurateSeekNotSupported"，且不知道字节长度时
            // 无法向后 seek。给出文件长度并改用粗粒度 seek 后，绝大多数格式可双向跳转。
            let byte_len = file.metadata().map(|m| m.len()).unwrap_or(0);
            let decoder = rodio::Decoder::builder()
                .with_data(BufReader::new(file))
                .with_byte_len(byte_len)
                .with_coarse_seek(true)
                .with_seekable(true)
                .build()
                .map_err(|e| {
                    tracing::error!(path = %path.display(), error = %e, "音频解码失败（格式不支持或文件损坏）");
                    e.to_string()
                })?;
            AudioSource::Native(decoder)
        };
        // 统一音效链：按模式分派到 FX 预设 / 十段均衡 / APO 原生参数链，
        // 全部集中在 effects::EffectChain + fx_engine，新增效果只改一处。
        let source = effects::EffectChain::new(source, self.control.clone());
        // 呼吸光圈分析挂在最外层：Off 模式下这一层只透传采样，不读文件也不算频谱。
        let source = AnalysisTap::new(source, self.snapshot.clone(), self.driver.clone());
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

    #[allow(dead_code)]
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

    /// 更新 DSP 参数（下一帧起生效）。把 EqSettings 拆包发布到原子快照，
    /// 音频回调只读原子、零锁；「音效」与「均衡器」由 mode 天然互斥。
    pub fn set_eq(&mut self, settings: &EqSettings) {
        let (mode, preset) = match settings.dsp_mode {
            DspMode::Fx => (DSP_FX, fx_engine::index_for_key(settings.fx.key)),
            DspMode::Eq => (DSP_EQ, 0),
            DspMode::Off => (DSP_OFF, 0),
        };
        // 前置增益（仅 EQ 模式）：
        // - auto_gain 开启：传**原始** preamp。防削波与响度对齐由 K 加权 AGC +
        //   真峰值 Limiter 承担；若再叠加启发式前置衰减会双重压低音量
        //   （AGC 把输出对齐到已衰减的参考，开 EQ 反而整体轻 3~6dB）。
        // - auto_gain 关闭：无 AGC，用启发式衰减预留限幅余量。
        // FX 模式由引擎相对 AGC 处理，这里传 0。
        let preamp = if settings.dsp_mode == DspMode::Eq {
            if settings.auto_gain {
                settings.preamp
            } else {
                settings.compensated_preamp_db()
            }
        } else {
            0.0
        };
        let apo_active = settings.dsp_mode == DspMode::Eq && settings.apo_active;
        self.control.publish_full(
            mode,
            preset,
            settings.enabled,
            settings.auto_gain,
            &settings.gains,
            preamp,
            apo_active,
            &settings.apo_filters,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn probe(bytes: &[u8], tag: &str) -> bool {
        let path =
            std::env::temp_dir().join(format!("rmp_sniff_{}_{}.bin", std::process::id(), tag));
        let mut file = File::create(&path).unwrap();
        file.write_all(bytes).unwrap();
        drop(file);
        let mut file = File::open(&path).unwrap();
        let result = is_ogg_opus(&mut file).unwrap();
        let _ = std::fs::remove_file(&path);
        result
    }

    #[test]
    fn detects_ogg_opus_by_magic() {
        // Ogg 页头 "OggS" + 头包 "OpusHead" 同时出现即判定为 Opus。
        let mut bytes = b"OggS".to_vec();
        bytes.extend_from_slice(&[0u8; 24]);
        bytes.extend_from_slice(b"OpusHead");
        assert!(probe(&bytes, "opus"));
    }

    #[test]
    fn does_not_mistake_mp3_or_vorbis_for_opus() {
        assert!(!probe(b"ID3\x03\x00\x00mp3 frame data here", "mp3"));
        // Ogg Vorbis 有 OggS 但没有 OpusHead。
        let mut bytes = b"OggS".to_vec();
        bytes.extend_from_slice(&[0u8; 24]);
        bytes.extend_from_slice(b"\x01vorbis");
        assert!(!probe(&bytes, "vorbis"));
    }
}
