use std::{
    collections::VecDeque,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use rodio::{
    ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source,
};

const VISUALIZER_SAMPLES: usize = 4096;

struct SampleTap<S> {
    source: S,
    samples: Arc<Mutex<VecDeque<f32>>>,
    pending: Vec<f32>,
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
        self.pending.push(sample);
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
}

pub struct AudioPlayer {
    _device: MixerDeviceSink,
    player: Player,
    duration: Option<Duration>,
    current_path: Option<PathBuf>,
    samples: Arc<Mutex<VecDeque<f32>>>,
}

impl AudioPlayer {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let device = DeviceSinkBuilder::open_default_sink()?;
        let player = Player::connect_new(device.mixer());

        Ok(Self {
            _device: device,
            player,
            duration: None,
            current_path: None,
            samples: Arc::new(Mutex::new(VecDeque::with_capacity(VISUALIZER_SAMPLES))),
        })
    }

    pub fn play(&mut self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let file = File::open(path)?;
        let source = Decoder::new(BufReader::new(file))?;
        let duration = source.total_duration();

        self.player.stop();
        self.samples.lock().unwrap().clear();
        self.player.append(SampleTap {
            source,
            samples: self.samples.clone(),
            pending: Vec::with_capacity(256),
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
        self.player.append(SampleTap {
            source,
            samples: self.samples.clone(),
            pending: Vec::with_capacity(256),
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
        let samples = self.samples.lock().unwrap();
        if count == 0 || samples.is_empty() {
            return vec![0; count];
        }
        let chunk = (samples.len() / count).max(1);
        (0..count)
            .map(|i| {
                let start = i * chunk;
                if start >= samples.len() {
                    return 0;
                }
                let end = (start + chunk).min(samples.len());
                let rms = (samples
                    .iter()
                    .skip(start)
                    .take(end - start)
                    .map(|v| v * v)
                    .sum::<f32>()
                    / (end - start) as f32)
                    .sqrt();
                (rms * 48.0).clamp(0.0, 7.0) as u8
            })
            .collect()
    }

    pub fn is_paused(&self) -> bool {
        self.player.is_paused()
    }

    pub fn is_finished(&self) -> bool {
        self.player.empty()
    }
}
