use crate::equalizer::{Control, Equalized, Settings};
use std::{
    cell::RefCell,
    collections::VecDeque,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use rodio::{
    ChannelCount, CpalError, CpalErrorKind, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player,
    SampleRate, Source,
    cpal::traits::{DeviceTrait, HostTrait},
    stream::DeviceSinkError,
};

use rustfft::{Fft, FftPlanner, num_complex::Complex};
const VISUALIZER_SAMPLES: usize = 8192;

struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    buffer: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    window: Vec<f32>,
    levels: Vec<f32>,
    last: Instant,
}
impl Spectrum {
    fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(VISUALIZER_SAMPLES);
        Self {
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            buffer: vec![Complex::default(); VISUALIZER_SAMPLES],
            window: (0..VISUALIZER_SAMPLES)
                .map(|i| {
                    0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / VISUALIZER_SAMPLES as f32).cos()
                })
                .collect(),
            levels: Vec::new(),
            last: Instant::now(),
        }
    }
    fn update(&mut self, samples: &[f32], rate: u32, count: usize) -> Vec<u8> {
        let dt = self.last.elapsed().as_secs_f32().min(0.25);
        self.last = Instant::now();
        self.levels.resize(count, 0.0);
        self.buffer.fill(Complex::default());
        let offset = VISUALIZER_SAMPLES - samples.len();
        for (i, sample) in samples.iter().enumerate() {
            self.buffer[offset + i].re = sample * self.window[offset + i];
        }
        if !samples.is_empty() {
            self.fft
                .process_with_scratch(&mut self.buffer, &mut self.scratch);
        }
        let upper = 20000.0_f32.min(rate as f32 * 0.5);
        for i in 0..count {
            let edge = |j: usize| 30.0 * (upper / 30.0).powf(j as f32 / count as f32);
            let bin =
                |hz: f32| (hz * VISUALIZER_SAMPLES as f32 / rate.max(1) as f32).round() as usize;
            let lo = bin(edge(i)).clamp(1, VISUALIZER_SAMPLES / 2 - 1);
            let hi = bin(edge(i + 1)).clamp(lo + 1, VISUALIZER_SAMPLES / 2);
            let peak = if samples.is_empty() {
                0.0
            } else {
                self.buffer[lo..hi]
                    .iter()
                    .map(|v| v.norm())
                    .fold(0.0_f32, f32::max)
                    * 4.0
                    / VISUALIZER_SAMPLES as f32
            };
            let db = 20.0 * peak.max(1e-9).log10();
            let target = ((db + 65.0) / 65.0).clamp(0.0, 1.0) * 32.0;
            let tau = if target > self.levels[i] { 0.045 } else { 0.20 };
            self.levels[i] += (target - self.levels[i]) * (1.0 - (-dt / tau).exp());
        }
        self.levels.iter().map(|v| v.round() as u8).collect()
    }
}

struct SampleTap<S> {
    source: S,
    samples: Arc<Mutex<VecDeque<f32>>>,
    pending: Vec<f32>,
    frame_sum: f32,
    frame_count: u16,
}
impl<S> SampleTap<S> {
    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let mut samples = self.samples.lock().unwrap();
        for value in self.pending.drain(..) {
            if samples.len() >= VISUALIZER_SAMPLES {
                samples.pop_front();
            }
            samples.push_back(value);
        }
    }
}
impl<S: Source> Iterator for SampleTap<S> {
    type Item = S::Item;
    fn next(&mut self) -> Option<Self::Item> {
        let Some(sample) = self.source.next() else {
            self.flush();
            return None;
        };
        self.frame_sum += sample;
        self.frame_count += 1;
        if self.frame_count >= self.source.channels().get() {
            self.pending.push(self.frame_sum / self.frame_count as f32);
            self.frame_sum = 0.0;
            self.frame_count = 0;
        }
        if self.pending.len() >= 256 {
            self.flush();
        }
        Some(sample)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}
impl<S: Source> Source for SampleTap<S> {
    fn current_span_len(&self) -> Option<usize> {
        self.source.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.source.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.source.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.source.total_duration()
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.source.try_seek(pos)?;
        self.pending.clear();
        self.frame_sum = 0.0;
        self.frame_count = 0;
        self.samples.lock().unwrap().clear();
        Ok(())
    }
}

// Route audio backend notifications to the UI thread, never stdout/stderr.
// The bounded, non-blocking producer cannot flood the terminal or grow memory
// when a driver repeatedly reports the same underrun.
const STREAM_NOTICE_TIMEOUT: Duration = Duration::from_secs(5);
const STREAM_NOTICE_CAPACITY: usize = 8;

struct StreamNotices {
    receiver: mpsc::Receiver<CpalError>,
    current: Option<(String, Instant)>,
}

impl StreamNotices {
    fn channel() -> (Self, impl FnMut(CpalError) + Send + Clone + 'static) {
        let (sender, receiver) = mpsc::sync_channel(STREAM_NOTICE_CAPACITY);
        let callback = move |error| {
            let _ = sender.try_send(error);
        };
        (
            Self {
                receiver,
                current: None,
            },
            callback,
        )
    }

    fn poll(&mut self, now: Instant) -> Option<&str> {
        // Limit work per frame even if a failing backend is very noisy.
        if let Some(error) = self.receiver.try_iter().take(STREAM_NOTICE_CAPACITY).last() {
            let message = match error.kind() {
                CpalErrorKind::Xrun => "Audio buffer underrun/overrun".to_string(),
                CpalErrorKind::DeviceChanged => "Audio output changed".to_string(),
                _ => format!("Audio: {}", error.kind()),
            };
            self.current = Some((message, now + STREAM_NOTICE_TIMEOUT));
        }
        if self
            .current
            .as_ref()
            .is_some_and(|(_, until)| now >= *until)
        {
            self.current = None;
        }
        self.current.as_ref().map(|(message, _)| message.as_str())
    }
}

// Preserve Rodio's default-device-first and alternate-device/config fallback
// behavior, but attach our callback to every stream opening attempt.
fn open_audio_device(
    callback: impl FnMut(CpalError) + Send + Clone + 'static,
) -> Result<MixerDeviceSink, DeviceSinkError> {
    DeviceSinkBuilder::from_default_device()
        .and_then(|builder| builder.with_error_callback(callback.clone()).open_stream())
        .or_else(|original_error| {
            let Ok(devices) = rodio::cpal::default_host().output_devices() else {
                return Err(original_error);
            };
            devices
                .filter(|device| {
                    device
                        .description()
                        .map(|desc| desc.driver().is_some_and(|driver| driver != "null"))
                        .unwrap_or(false)
                })
                .find_map(|device| {
                    DeviceSinkBuilder::from_device(device)
                        .and_then(|builder| {
                            builder
                                .with_error_callback(callback.clone())
                                .open_sink_or_fallback()
                        })
                        .ok()
                })
                .ok_or(original_error)
        })
}

pub struct AudioPlayer {
    _device: MixerDeviceSink,
    stream_notices: StreamNotices,
    player: Player,
    duration: Option<Duration>,
    current_path: Option<PathBuf>,
    sample_rate: AtomicU32,
    spectrum: RefCell<Spectrum>,
    equalizer: Arc<Control>,
    samples: Arc<Mutex<VecDeque<f32>>>,
}

impl AudioPlayer {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let (stream_notices, callback) = StreamNotices::channel();
        let mut device = open_audio_device(callback)?;
        device.log_on_drop(false);
        let player = Player::connect_new(device.mixer());

        Ok(Self {
            _device: device,
            stream_notices,
            player,
            duration: None,
            current_path: None,
            sample_rate: AtomicU32::new(44100),
            spectrum: RefCell::new(Spectrum::new()),
            equalizer: Arc::new(Control::new(Settings::load())),
            samples: Arc::new(Mutex::new(VecDeque::with_capacity(VISUALIZER_SAMPLES))),
        })
    }

    pub fn play(&mut self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let file = File::open(path)?;
        let source = Decoder::new(BufReader::new(file))?;
        let duration = source.total_duration();

        self.player.stop();
        self.samples.lock().unwrap().clear();
        self.sample_rate
            .store(source.sample_rate().get(), Ordering::Relaxed);
        self.player.append(SampleTap {
            source: Equalized::new(source, self.equalizer.clone()),
            samples: self.samples.clone(),
            pending: Vec::with_capacity(256),
            frame_sum: 0.0,
            frame_count: 0,
        });
        self.player.play();

        self.duration = duration;
        self.current_path = Some(path.to_path_buf());

        Ok(())
    }

    pub fn seek_forward(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let target = self.position().saturating_add(Duration::from_secs(10));

        let target = self
            .duration
            .map(|total| target.min(total))
            .unwrap_or(target);

        self.seek_to(target)
    }

    pub fn seek_backward(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let target = self.position().saturating_sub(Duration::from_secs(10));

        self.seek_to(target)
    }

    pub fn seek_to(&mut self, target: Duration) -> Result<(), Box<dyn std::error::Error>> {
        let Some(path) = self.current_path.as_ref() else {
            return Ok(());
        };

        let file = File::open(path)?;
        let source = Decoder::new(BufReader::new(file))?;

        let was_paused = self.player.is_paused();

        self.player.stop();
        self.samples.lock().unwrap().clear();
        self.sample_rate
            .store(source.sample_rate().get(), Ordering::Relaxed);
        self.player.append(SampleTap {
            source: Equalized::new(source, self.equalizer.clone()),
            samples: self.samples.clone(),
            pending: Vec::with_capacity(256),
            frame_sum: 0.0,
            frame_count: 0,
        });

        // Seek the newly loaded decoder.
        self.player.try_seek(target)?;

        if was_paused {
            self.player.pause();
        } else {
            self.player.play();
        }

        Ok(())
    }

    pub fn eq_settings(&self) -> Settings {
        self.equalizer.get()
    }

    pub fn set_eq(&self, settings: Settings) {
        self.equalizer.set(settings);
    }

    pub fn toggle_pause(&self) {
        if self.player.is_paused() {
            self.player.play();
        } else {
            self.player.pause();
        }
    }

    pub fn stop(&mut self) {
        self.player.stop();
        self.duration = None;
        self.current_path = None;
    }

    pub fn position(&self) -> Duration {
        self.player.get_pos()
    }

    pub fn duration(&self) -> Option<Duration> {
        self.duration
    }

    pub fn set_duration(&mut self, duration: Duration) {
        if !duration.is_zero() {
            self.duration = Some(duration);
        }
    }

    pub fn visualizer_bars(&self, count: usize) -> Vec<u8> {
        let samples: Vec<f32> = if self.is_paused() || self.is_finished() {
            Vec::new()
        } else {
            self.samples.lock().unwrap().iter().copied().collect()
        };
        self.spectrum
            .borrow_mut()
            .update(&samples, self.sample_rate.load(Ordering::Relaxed), count)
    }

    pub fn stream_notice(&mut self) -> Option<&str> {
        self.stream_notices.poll(Instant::now())
    }

    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }

    pub fn is_finished(&self) -> bool {
        self.player.empty()
    }
}

#[cfg(test)]
mod spectrum_tests {
    use super::*;
    #[test]
    fn audio_underrun_notice_expires_and_repeated_errors_refresh_it() {
        let (mut notices, mut callback) = StreamNotices::channel();
        let now = Instant::now();
        assert_eq!(notices.poll(now), None);
        callback(CpalError::new(CpalErrorKind::Xrun));
        assert_eq!(notices.poll(now), Some("Audio buffer underrun/overrun"));
        assert!(notices.poll(now + Duration::from_secs(4)).is_some());
        callback(CpalError::new(CpalErrorKind::Xrun));
        assert!(notices.poll(now + Duration::from_secs(4)).is_some());
        assert!(notices.poll(now + Duration::from_secs(8)).is_some());
        assert_eq!(notices.poll(now + Duration::from_secs(9)), None);
    }

    #[test]
    fn audio_error_flood_is_bounded_and_does_not_block() {
        let (mut notices, mut callback) = StreamNotices::channel();
        for _ in 0..1000 {
            callback(CpalError::new(CpalErrorKind::Xrun));
        }
        let now = Instant::now();
        assert!(notices.poll(now).is_some());
        assert_eq!(notices.receiver.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert_eq!(notices.poll(now + STREAM_NOTICE_TIMEOUT), None);
        callback(CpalError::new(CpalErrorKind::DeviceChanged));
        assert_eq!(
            notices.poll(now + STREAM_NOTICE_TIMEOUT),
            Some("Audio output changed")
        );
    }

    #[test]
    fn tone_is_localized_and_not_saturated() {
        let mut spectrum = Spectrum::new();
        let samples: Vec<f32> = (0..VISUALIZER_SAMPLES)
            .map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin())
            .collect();
        spectrum.last = Instant::now() - Duration::from_millis(250);
        let bars = spectrum.update(&samples, 48000, 48);
        let peak = bars.iter().enumerate().max_by_key(|(_, v)| *v).unwrap().0;
        assert!((24..29).contains(&peak), "peak band {peak}");
        assert!(bars[peak] > 20 && bars[peak] < 32);
        assert!(bars.iter().filter(|&&v| v > 10).count() < 8);
        spectrum.last = Instant::now() - Duration::from_millis(250);
        let decay = spectrum.update(&[], 48000, 48);
        assert!(decay[peak] < bars[peak]);
    }
}
