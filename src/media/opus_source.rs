//! OGG-Opus 流式解码源。
//!
//! symphonia（rodio 默认后端）没有 Opus 解码器，这里用纯 Rust 的 `opus-pure`
//! 逐 packet 解码，包装成 rodio 的 `Source` 接入统一音效链。
//!
//! 关键设计：
//! - 不在 UI 线程整首解码：解码发生在音频线程拉取 sample 时（Iterator::next）。
//! - seek 通过 `rewind` + 重置解码器/Trim + 跳过到目标采样实现；Ogg 不支持任意
//!   位置直接跳转，但 seek 只在用户拖动进度条时发生，重解开销可接受。
//! - Trim 负责去掉编码器预延迟（pre-skip）和末页尾部裁剪，避免首尾爆音/缝隙。

use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OpusDecoder, OpusHead, Trim};
use rodio::source::SeekError;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;
use std::time::Duration;

/// Opus 固定按 48kHz 解码（容器记录的 input_sample_rate 仅作参考）。
pub const OPUS_DECODE_RATE: i32 = 48_000;

pub struct OpusSource {
    reader: OggOpusReader<BufReader<File>>,
    decoder: OpusDecoder,
    head: OpusHead,
    trim: Trim,
    /// 解码输出缓冲：最长 packet（120ms）× 声道数
    block: Vec<f32>,
    /// 当前 packet 经 Trim 后待输出的交错采样
    queue: Vec<f32>,
    queue_pos: usize,
    /// 本次起点之后已输出的「每声道」采样数，用于 seek 跳过
    emitted: u64,
    channels: usize,
    finished: bool,
}

impl OpusSource {
    /// 从一个已定位到首个音频页的 reader 构造解码源。
    pub fn new(reader: OggOpusReader<BufReader<File>>) -> Result<Self, String> {
        let head = reader.head().clone();
        let channels = head.channel_count as usize;
        if channels == 0 {
            return Err("OGG-Opus 头部声道数为 0".to_string());
        }
        let decoder = head
            .decoder(OPUS_DECODE_RATE)
            .map_err(|e| format!("创建 Opus 解码器失败：{e}"))?;
        let trim = Trim::new(&head, OPUS_DECODE_RATE, channels)
            .map_err(|e| format!("创建 Opus Trim 失败：{e}"))?;
        Ok(Self {
            reader,
            decoder,
            head,
            trim,
            block: vec![0.0f32; MAX_PACKET_SAMPLES * channels],
            queue: Vec::new(),
            queue_pos: 0,
            emitted: 0,
            channels,
            finished: false,
        })
    }

    /// 读取并解码下一个 packet，把有效采样写入 queue。
    fn decode_next(&mut self) -> bool {
        let packet = match self.reader.read_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => {
                self.finished = true;
                return false;
            }
            Err(reason) => {
                tracing::warn!(error = %reason, "OGG-Opus 读取 packet 失败，停止解码");
                self.finished = true;
                return false;
            }
        };
        let samples = match self
            .decoder
            .decode(&packet.data, MAX_PACKET_SAMPLES, &mut self.block)
        {
            Ok(n) => n,
            Err(reason) => {
                tracing::warn!(error = %reason, "OGG-Opus 解码 packet 失败，停止解码");
                self.finished = true;
                return false;
            }
        };
        let kept = self
            .trim
            .keep(&packet, &self.block[..samples * self.channels]);
        self.queue.clear();
        self.queue.extend_from_slice(kept);
        self.queue_pos = 0;
        true
    }

    fn seek_error(reason: impl std::fmt::Display) -> SeekError {
        SeekError::Other(Arc::new(std::io::Error::other(reason.to_string())))
    }
}

impl Iterator for OpusSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.queue_pos < self.queue.len() {
                let sample = self.queue[self.queue_pos];
                self.queue_pos += 1;
                if self.queue_pos.is_multiple_of(self.channels) {
                    self.emitted += 1;
                }
                return Some(sample);
            }
            if self.finished || !self.decode_next() {
                return None;
            }
            // 空 packet（被 Trim 全部裁掉）时继续取下一个
        }
    }
}

impl Source for OpusSource {
    fn current_span_len(&self) -> Option<usize> {
        // 采样率与声道数恒定，返回 None 表示 span 直到流结束。
        None
    }

    fn channels(&self) -> ChannelCount {
        std::num::NonZero::new(self.channels as u16).unwrap_or(std::num::NonZero::new(1).unwrap())
    }

    fn sample_rate(&self) -> SampleRate {
        std::num::NonZero::new(OPUS_DECODE_RATE as u32).unwrap()
    }

    fn total_duration(&self) -> Option<Duration> {
        // UI 进度分母来自 lofty 读取的曲目元数据，这里无需重复扫描整页求时长。
        None
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let target = (pos.as_secs_f64() * OPUS_DECODE_RATE as f64).max(0.0) as u64;
        self.reader
            .rewind()
            .map_err(|e| Self::seek_error(format!("OGG-Opus 回退失败：{e}")))?;
        self.decoder
            .reset_state()
            .map_err(|e| Self::seek_error(format!("OGG-Opus 解码器重置失败：{e}")))?;
        self.trim = Trim::new(&self.head, OPUS_DECODE_RATE, self.channels)
            .map_err(|e| Self::seek_error(format!("OGG-Opus Trim 重置失败：{e}")))?;
        self.queue.clear();
        self.queue_pos = 0;
        self.emitted = 0;
        self.finished = false;

        // Ogg 无法直接跳到任意 packet，重新解码并丢弃到目标位置。
        while self.emitted < target {
            if !self.decode_next() {
                break;
            }
            let per_channel = (self.queue.len() / self.channels) as u64;
            if self.emitted + per_channel <= target {
                self.emitted += per_channel;
                continue;
            }
            let skip = ((target - self.emitted) as usize) * self.channels;
            self.queue.drain(..skip.min(self.queue.len()));
            self.queue_pos = 0;
            self.emitted = target;
            break;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_decode_rate_is_supported() {
        assert!(matches!(
            OPUS_DECODE_RATE,
            8_000 | 12_000 | 16_000 | 24_000 | 48_000
        ));
    }

    /// 用 opus-pure 自己编码一段正弦，再走 OpusSource 全流程解码，
    /// 验证「编码 → Ogg 容器 → 解码 → rodio Source」闭环可用。
    #[test]
    fn round_trip_decode_produces_audio() {
        use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusWriter, OpusEncoder, OpusHead};

        const RATE: i32 = 48_000;
        const FRAME: usize = 960; // 20ms
        let mut encoder = OpusEncoder::new(RATE, 1, Application::Audio).unwrap();
        encoder.bitrate_bps = 64_000;
        let head = OpusHead::for_encoder(&encoder, RATE as u32);
        let mut writer = OggOpusWriter::new(Vec::new(), head).unwrap();

        // 约 1 秒 440Hz 正弦（50 帧 × 960）。
        let pcm: Vec<f32> = (0..FRAME * 50)
            .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin())
            .collect();
        let mut packet = vec![0u8; MAX_PACKET_BYTES];
        for block in pcm.as_chunks::<FRAME>().0 {
            let n = encoder.encode(block, FRAME, &mut packet).unwrap();
            writer.write_packet(&packet[..n]).unwrap();
        }
        let bytes = writer.finish().unwrap();

        let path = std::env::temp_dir().join(format!("rmp_opus_rt_{}.opus", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();

        let file = BufReader::new(File::open(&path).unwrap());
        let reader = OggOpusReader::new(file).unwrap();
        let mut source = OpusSource::new(reader).unwrap();
        assert_eq!(source.channels().get(), 1);
        assert_eq!(source.sample_rate().get(), RATE as u32);

        let decoded: Vec<f32> = std::iter::from_fn(|| source.next()).collect();
        // Trim 会去掉 pre-skip 的编码器预延迟，因此略少于 1 秒属正常。
        assert!(
            decoded.len() > 40_000 && decoded.len() < 52_000,
            "解码采样数异常：{}",
            decoded.len()
        );
        let peak = decoded.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.05, "解码后不应接近静音：peak={peak}");

        // seek 到 0.5 秒不应 panic，且仍可继续取到采样。
        source.try_seek(Duration::from_millis(500)).unwrap();
        assert!(source.next().is_some());
        drop(source);
        let _ = std::fs::remove_file(&path);
    }
}
