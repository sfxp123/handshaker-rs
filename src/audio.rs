use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SRC_RATE: f32 = 48000.0;
const PREBUFFER_FRAMES: usize = 4096;
const MAX_FRAMES: usize = 48000;

/// Plays raw s16le stereo 48 kHz PCM from scrcpy (`audio_codec=raw`).
/// Must be run on a single dedicated thread (`run_player_loop`).
pub struct RawAudioPlayer {
    _stream: Option<cpal::Stream>,
    queue: Arc<Mutex<VecDeque<i16>>>,
}

impl RawAudioPlayer {
    pub fn new() -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "未找到默认音频输出设备".to_string())?;
        let supported = device
            .default_output_config()
            .map_err(|e| format!("获取音频配置失败: {}", e))?;
        let out_rate = supported.sample_rate().0 as f32;
        let out_channels = supported.channels() as usize;
        let config: cpal::StreamConfig = supported.config();

        let queue: Arc<Mutex<VecDeque<i16>>> = Arc::new(Mutex::new(VecDeque::with_capacity(MAX_FRAMES * 2)));
        let cb_queue = queue.clone();
        let started = Arc::new(AtomicBool::new(false));
        let cb_started = started.clone();

        let mut phase: f32 = 0.0;
        let mut last_l: f32 = 0.0;
        let mut last_r: f32 = 0.0;

        let stream = device
            .build_output_stream::<i16, _, _>(
                &config,
                move |data: &mut [i16], _| {
                    let mut q = cb_queue.lock().unwrap_or_else(|e| e.into_inner());
                    if !cb_started.load(Ordering::Relaxed) {
                        if q.len() >= PREBUFFER_FRAMES * 2 {
                            cb_started.store(true, Ordering::Relaxed);
                        } else {
                            for s in data.iter_mut() {
                                *s = 0;
                            }
                            return;
                        }
                    }
                    let step = SRC_RATE / out_rate;
                    for frame in data.chunks_mut(out_channels) {
                        let avail_frames = q.len() / 2;
                        if avail_frames >= 2 {
                            let i0 = ((phase as usize).min(avail_frames - 2)) * 2;
                            let l0 = q[i0] as f32;
                            let r0 = q[i0 + 1] as f32;
                            let l1 = q[i0 + 2] as f32;
                            let r1 = q[i0 + 3] as f32;
                            let frac = phase - phase.floor();
                            let l = (l0 + (l1 - l0) * frac) * (1.0 / 32768.0);
                            let r = (r0 + (r1 - r0) * frac) * (1.0 / 32768.0);
                            last_l = l0;
                            last_r = r0;
                            for (c, out) in frame.iter_mut().enumerate() {
                                let v = if c % 2 == 0 { l } else { r };
                                *out = (v * 32767.0).clamp(-32768.0, 32767.0) as i16;
                            }
                            phase += step;
                            while phase >= 1.0 && q.len() >= 2 {
                                q.pop_front();
                                q.pop_front();
                                phase -= 1.0;
                            }
                        } else {
                            // Underrun: keep playing quiet hold briefly, re-prime jitter buffer
                            for out in frame.iter_mut() {
                                *out = 0;
                            }
                            if avail_frames == 0 {
                                cb_started.store(false, Ordering::Relaxed);
                            }
                            let _ = (last_l, last_r);
                        }
                    }
                },
                move |_err| {},
                None,
            )
            .map_err(|e| format!("打开音频输出流失败: {}", e))?;
        stream.play().map_err(|e| format!("启动音频流失败: {}", e))?;
        Ok(Self { _stream: Some(stream), queue })
    }

    pub fn push_pcm(&self, bytes: &[u8]) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        for pair in bytes.chunks_exact(2) {
            q.push_back(i16::from_le_bytes([pair[0], pair[1]]));
        }
        let max_samples = MAX_FRAMES * 2;
        while q.len() > max_samples {
            q.pop_front();
        }
    }
}

pub fn run_player_loop(pcm_rx: Receiver<Vec<u8>>, stop: Arc<AtomicBool>) {
    let player = match RawAudioPlayer::new() {
        Ok(p) => Some(p),
        Err(_) => None,
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match pcm_rx.recv_timeout(Duration::from_millis(20)) {
            Ok(bytes) => {
                if let Some(p) = &player {
                    p.push_pcm(&bytes);
                }
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(player);
}
