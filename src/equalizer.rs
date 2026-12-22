//! Live ten-band equalizer. Independent per-channel biquads, automatic
//! headroom, and a short crossfade when the controls change.
use crate::{locations, themes::Theme};
use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};
use rodio::{ChannelCount, SampleRate, Source, source::SeekError};
use std::{
    fs, io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

const BANDS: usize = 10;
const FREQUENCIES: [f64; BANDS] = [
    31.25, 62.5, 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
const LABELS: [&str; BANDS] = [
    "31 Hz", "62 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz",
];
const PRESETS: [(&str, [i8; BANDS]); 8] = [
    ("Flat", [0; BANDS]),
    ("Metal", [3, 3, 1, -1, -2, 0, 2, 3, 2, 1]),
    ("Rock", [3, 2, 1, -1, -1, 1, 2, 3, 2, 1]),
    ("Bass Boost", [6, 5, 3, 1, 0, 0, 0, 0, 0, 0]),
    ("Treble Boost", [0, 0, 0, 0, 0, 1, 2, 3, 5, 4]),
    ("Vocal", [-2, -2, -1, 0, 2, 3, 3, 2, 0, -1]),
    ("Electronic", [5, 4, 2, 0, -2, 0, 1, 3, 4, 3]),
    ("Classical", [2, 1, 0, 0, -1, 0, 1, 2, 2, 1]),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Settings {
    pub enabled: bool,
    pub preamp: i8,
    pub gains: [i8; BANDS],
}

impl Settings {
    fn from_json(data: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(data).ok()?;
        let mut s = Self {
            enabled: v["enabled"].as_bool().unwrap_or(false),
            preamp: v["preamp"].as_i64().unwrap_or(0).clamp(-12, 0) as i8,
            ..Self::default()
        };
        if let Some(gains) = v["gains"].as_array() {
            for (value, gain) in gains.iter().zip(s.gains.iter_mut()) {
                *gain = value.as_i64().unwrap_or(0).clamp(-12, 12) as i8;
            }
        }
        Some(s)
    }

    pub fn load() -> Self {
        locations::config_path()
            .ok()
            .and_then(|p| fs::read_to_string(p.with_file_name("equalizer.json")).ok())
            .and_then(|s| Self::from_json(&s))
            .unwrap_or_default()
    }

    pub fn save(self) -> io::Result<()> {
        let path = locations::config_path()?.with_file_name("equalizer.json");
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let data = serde_json::json!({"enabled": self.enabled, "preamp": self.preamp, "gains": self.gains});
        fs::write(&tmp, data.to_string())?;
        fs::rename(tmp, path)
    }

    fn preset_index(self) -> Option<usize> {
        PRESETS.iter().position(|(_, gains)| *gains == self.gains)
    }

    fn preset_name(self) -> &'static str {
        self.preset_index().map_or("Custom", |i| PRESETS[i].0)
    }
}

// UI writes settings infrequently. The audio thread checks the revision at
// frame boundaries and never waits for the mutex.
pub struct Control {
    settings: Mutex<Settings>,
    revision: AtomicU64,
}
impl Control {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings: Mutex::new(settings),
            revision: AtomicU64::new(0),
        }
    }
    pub fn get(&self) -> Settings {
        *self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set(&self, settings: Settings) {
        let mut guard = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        if *guard != settings {
            *guard = settings;
            self.revision.fetch_add(1, Ordering::Release);
        }
    }
    fn updated(&self, revision: u64) -> Option<(u64, Settings)> {
        if self.revision.load(Ordering::Acquire) == revision {
            return None;
        }
        let settings = self.settings.try_lock().ok()?;
        Some((self.revision.load(Ordering::Acquire), *settings))
    }
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    active: bool,
}
impl Biquad {
    const IDENTITY: Self = Self {
        b0: 1.,
        b1: 0.,
        b2: 0.,
        a1: 0.,
        a2: 0.,
        active: false,
    };

    fn peak(rate: u32, hz: f64, gain: i8) -> Self {
        // Do not design filters above the source's usable Nyquist range.
        if gain == 0 || hz >= rate as f64 * 0.48 || rate == 0 {
            return Self::IDENTITY;
        }
        let w = std::f64::consts::TAU * hz / rate as f64;
        let a = 10_f64.powf(gain as f64 / 40.);
        // Q ~= 1.4 gives useful overlap between the octave-spaced bands.
        let alpha = w.sin() / (2. * 1.4);
        let a0 = 1. + alpha / a;
        Self {
            b0: (1. + alpha * a) / a0,
            b1: -2. * w.cos() / a0,
            b2: (1. - alpha * a) / a0,
            a1: -2. * w.cos() / a0,
            a2: (1. - alpha / a) / a0,
            active: true,
        }
    }

    fn magnitude(self, w: f64) -> f64 {
        if !self.active {
            return 1.;
        }
        let (s, c) = w.sin_cos();
        let (s2, c2) = (2. * w).sin_cos();
        let num = (self.b0 + self.b1 * c + self.b2 * c2).hypot(self.b1 * s + self.b2 * s2);
        let den = (1. + self.a1 * c + self.a2 * c2).hypot(self.a1 * s + self.a2 * s2);
        num / den.max(1e-15)
    }
}

#[derive(Clone, Copy, Default)]
struct FilterState {
    z1: f64,
    z2: f64,
}

struct Bank {
    filters: [Biquad; BANDS],
    state: Vec<[FilterState; BANDS]>,
    gain: f64,
    bypass: bool,
}
impl Bank {
    fn new(channels: usize) -> Self {
        Self {
            filters: [Biquad::IDENTITY; BANDS],
            state: vec![[FilterState::default(); BANDS]; channels],
            gain: 1.,
            bypass: true,
        }
    }
    fn configure(&mut self, settings: Settings, rate: u32) {
        self.state.fill([FilterState::default(); BANDS]);
        self.filters = std::array::from_fn(|i| {
            if settings.enabled {
                Biquad::peak(rate, FREQUENCIES[i], settings.gains[i])
            } else {
                Biquad::IDENTITY
            }
        });
        self.bypass =
            !settings.enabled || (settings.preamp == 0 && self.filters.iter().all(|b| !b.active));
        self.gain = 1.;
        if self.bypass {
            return;
        }
        let manual = 10_f64.powf(settings.preamp as f64 / 20.);
        // Measure the combined response rather than summing every boosted
        // band's dB, which would attenuate the output far too aggressively.
        let mut peak = 1_f64;
        for i in 0..=256 {
            let hz = 10. * (rate as f64 * 0.5 / 10.).powf(i as f64 / 256.);
            let w = std::f64::consts::TAU * hz / rate as f64;
            peak = peak.max(self.filters.iter().map(|b| b.magnitude(w)).product());
        }
        for hz in FREQUENCIES {
            if hz < rate as f64 * 0.5 {
                let w = std::f64::consts::TAU * hz / rate as f64;
                peak = peak.max(self.filters.iter().map(|b| b.magnitude(w)).product());
            }
        }
        // Extra half dB keeps the estimated maximum below full scale.
        self.gain = manual.min(if peak > 1. {
            10_f64.powf(-0.5 / 20.) / peak
        } else {
            1.
        });
    }

    fn sample(&mut self, sample: f32, channel: usize) -> f32 {
        if self.bypass {
            return sample;
        }
        let mut x = sample as f64 * self.gain;
        for (filter, state) in self.filters.iter().zip(self.state[channel].iter_mut()) {
            if !filter.active {
                continue;
            }
            let y = filter.b0 * x + state.z1;
            state.z1 = filter.b1 * x - filter.a1 * y + state.z2;
            state.z2 = filter.b2 * x - filter.a2 * y;
            // Avoid tiny denormal numbers in the tail of a filter.
            if state.z1.abs() < 1e-25 {
                state.z1 = 0.;
            }
            if state.z2.abs() < 1e-25 {
                state.z2 = 0.;
            }
            x = y;
        }
        if !x.is_finite() {
            self.state[channel].fill(FilterState::default());
            return 0.;
        }
        // A smooth, bounded peak guard handles transient overshoot without
        // hard-clipping the ordinary signal.
        let abs = x.abs();
        if abs > 0.98 {
            let delta = abs - 0.98;
            x = x.signum() * (0.98 + 0.02 * delta / (delta + 0.02));
        }
        x as f32
    }
}

pub struct Equalized<S> {
    source: S,
    control: Arc<Control>,
    revision: u64,
    settings: Settings,
    active: Bank,
    next: Bank,
    rate: u32,
    channels: usize,
    channel: usize,
    check_in: u16,
    fade_left: u32,
    fade_frames: u32,
}
impl<S: Source> Equalized<S> {
    pub fn new(source: S, control: Arc<Control>) -> Self {
        let rate = source.sample_rate().get();
        let channels = source.channels().get() as usize;
        let revision = control.revision.load(Ordering::Acquire);
        let settings = control.get();
        let mut active = Bank::new(channels);
        active.configure(settings, rate);
        Self {
            source,
            control,
            revision,
            settings,
            active,
            next: Bank::new(channels),
            rate,
            channels,
            channel: 0,
            check_in: 0,
            fade_left: 0,
            fade_frames: (rate / 25).max(1),
        }
    }

    fn reset(&mut self) {
        self.rate = self.source.sample_rate().get();
        self.channels = self.source.channels().get() as usize;
        self.channel = 0;
        self.active = Bank::new(self.channels);
        if let Some((revision, settings)) = self.control.updated(self.revision) {
            self.settings = settings;
            self.revision = revision;
        }
        self.active.configure(self.settings, self.rate);
        self.next = Bank::new(self.channels);
        self.fade_frames = (self.rate / 25).max(1);
        self.fade_left = 0;
        self.check_in = 0;
    }
}
impl<S: Source> Iterator for Equalized<S> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.channel == 0 {
            if self.rate != self.source.sample_rate().get()
                || self.channels != self.source.channels().get() as usize
            {
                self.reset();
            }
            if self.check_in == 0 && self.fade_left == 0 {
                self.check_in = 127;
                if let Some((revision, settings)) = self.control.updated(self.revision) {
                    self.next.configure(settings, self.rate);
                    self.settings = settings;
                    self.revision = revision;
                    self.fade_left = self.fade_frames;
                }
            } else if self.check_in > 0 {
                self.check_in -= 1;
            }
        }
        let sample = self.source.next()?;
        let old = self.active.sample(sample, self.channel);
        let output = if self.fade_left > 0 {
            let new = self.next.sample(sample, self.channel);
            let mix = 1. - self.fade_left as f32 / self.fade_frames as f32;
            old + (new - old) * mix
        } else {
            old
        };
        self.channel += 1;
        if self.channel == self.channels {
            self.channel = 0;
            if self.fade_left > 0 {
                self.fade_left -= 1;
                if self.fade_left == 0 {
                    std::mem::swap(&mut self.active, &mut self.next);
                }
            }
        }
        Some(output)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.source.size_hint()
    }
}
impl<S: Source> Source for Equalized<S> {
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
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.source.try_seek(pos)?;
        self.reset();
        Ok(())
    }
}

pub enum KeyAction {
    None,
    Changed,
    Close,
}
pub fn key(settings: &mut Settings, selected: &mut usize, code: KeyCode) -> KeyAction {
    let old = *settings;
    match code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Char('E') => {
            return KeyAction::Close;
        }
        KeyCode::Up | KeyCode::Char('k') => *selected = selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => *selected = (*selected + 1).min(BANDS),
        KeyCode::Left | KeyCode::Right | KeyCode::Char('h' | 'l') => {
            let step = if matches!(code, KeyCode::Right | KeyCode::Char('l')) {
                1
            } else {
                -1
            };
            if *selected == 0 {
                settings.preamp = (settings.preamp + step).clamp(-12, 0);
            } else {
                settings.gains[*selected - 1] =
                    (settings.gains[*selected - 1] + step).clamp(-12, 12);
            }
            settings.enabled = true;
        }
        KeyCode::Char(' ') => settings.enabled = !settings.enabled,
        KeyCode::Char('p' | 'P') => {
            let index = settings
                .preset_index()
                .map_or(0, |i| (i + 1) % PRESETS.len());
            settings.gains = PRESETS[index].1;
            settings.enabled = true;
        }
        KeyCode::Char('r' | 'R') => {
            *settings = Settings {
                enabled: settings.enabled,
                ..Settings::default()
            }
        }
        _ => {}
    }
    if *settings != old {
        KeyAction::Changed
    } else {
        KeyAction::None
    }
}

pub fn draw(frame: &mut Frame, theme: Theme, settings: Settings, selected: usize) {
    let a = frame.area();
    let width = a.width.min(66);
    let height = a.height.min(17);
    let popup = Rect::new(
        a.x + (a.width - width) / 2,
        a.y + (a.height - height) / 2,
        width,
        height,
    );
    let block = Block::default()
        .title(" EQUALIZER ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(theme.border));
    let inner = block.inner(popup);
    frame.render_widget(Clear, popup);
    frame.render_widget(block, popup);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let mut lines = vec![Line::from(vec![
        Span::styled(
            if settings.enabled { "ON" } else { "OFF" },
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(format!("  |  {}  |  Auto headroom", settings.preset_name())),
    ])];
    let visible = usize::from(inner.height.saturating_sub(3)).min(BANDS + 1);
    let start = selected.saturating_add(1).saturating_sub(visible);
    let half = usize::from(inner.width.saturating_sub(22) / 2).min(12);
    for index in start..(start + visible).min(BANDS + 1) {
        let (label, value) = if index == 0 {
            ("Preamp", settings.preamp)
        } else {
            (LABELS[index - 1], settings.gains[index - 1])
        };
        let length = (usize::from(value.unsigned_abs()) * half).div_ceil(12);
        let mut bar = String::new();
        for i in 0..half {
            bar.push(if value < 0 && i >= half - length {
                '━'
            } else {
                '─'
            });
        }
        bar.push('┼');
        for i in 0..half {
            bar.push(if value > 0 && i < length {
                '━'
            } else {
                '─'
            });
        }
        let style = if index == selected {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "{} {:>6} ",
                    if index == selected { '▸' } else { ' ' },
                    label
                ),
                style,
            ),
            Span::styled(
                bar,
                Style::default().fg(if index == selected {
                    theme.accent
                } else {
                    theme.border
                }),
            ),
            Span::styled(format!(" {value:>+3} dB"), style),
        ]));
    }
    lines.push(Line::styled(
        "↑↓ Select  ←→ Adjust  Space On/Off",
        Style::default().fg(theme.muted),
    ));
    lines.push(Line::styled(
        "P Preset  R Reset  Esc Close",
        Style::default().fg(theme.muted),
    ));
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().fg(theme.text)),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_bypass_bit_exactly_and_json_is_clamped() {
        let mut bank = Bank::new(2);
        bank.configure(Settings::default(), 48000);
        for v in [-1.2_f32, -0.5, 0., 0.95, 1.2] {
            assert_eq!(bank.sample(v, 0).to_bits(), v.to_bits());
        }
        let s = Settings::from_json(r#"{"enabled":true,"preamp":50,"gains":[99,-99,1]}"#).unwrap();
        assert_eq!(s.preamp, 0);
        assert_eq!(&s.gains[..3], &[12, -12, 1]);
    }

    #[test]
    fn targeted_band_changes_relative_response() {
        let filter = Biquad::peak(48000, 1000., 6);
        let at = |hz| filter.magnitude(std::f64::consts::TAU * hz / 48000.);
        assert!((at(1000.) - 10_f64.powf(6. / 20.)).abs() < 1e-6);
        assert!(at(100.) < 1.05 && at(10000.) < 1.05);
        assert!(!Biquad::peak(22050, 16000., 12).active);
    }

    #[test]
    fn boosted_stereo_is_finite_and_channels_do_not_bleed() {
        let mut bank = Bank::new(2);
        bank.configure(
            Settings {
                enabled: true,
                gains: [12; BANDS],
                preamp: 0,
            },
            48000,
        );
        assert!(bank.gain < 1.);
        for i in 0..48000 {
            let signal = (std::f32::consts::TAU * i as f32 * 1000. / 48000.).sin();
            let left = bank.sample(signal, 0);
            let right = bank.sample(0., 1);
            assert!(left.is_finite() && left.abs() <= 1.);
            assert_eq!(right, 0.);
        }
    }

    #[test]
    fn live_source_update_crossfades_and_survives_seek() {
        use rodio::buffer::SamplesBuffer;
        use std::num::NonZero;
        let input = vec![0.25_f32; 16000];
        let source = SamplesBuffer::new(
            NonZero::new(2).unwrap(),
            NonZero::new(48000).unwrap(),
            input,
        );
        let control = Arc::new(Control::new(Settings::default()));
        let mut eq = Equalized::new(source, control.clone());
        assert_eq!(eq.next(), Some(0.25));
        assert_eq!(eq.next(), Some(0.25));
        control.set(Settings {
            enabled: true,
            preamp: -6,
            gains: [0; BANDS],
        });
        let samples: Vec<_> = eq.by_ref().take(6000).collect();
        let target = 0.25 * 10_f32.powf(-6. / 20.);
        assert!((samples[5999] - target).abs() < 1e-5);
        assert!(samples.windows(2).all(|w| (w[0] - w[1]).abs() < 0.001));
        assert!(samples.chunks_exact(2).all(|w| w[0] == w[1]));
        eq.try_seek(Duration::ZERO).unwrap();
        assert!((eq.next().unwrap() - target).abs() < 1e-5);
        control.set(Settings::default());
        let bypass: Vec<_> = eq.by_ref().take(6000).collect();
        assert_eq!(bypass.last().copied(), Some(0.25));
    }

    #[test]
    fn live_controls_keep_preset_and_band_ranges_safe() {
        let mut s = Settings::default();
        let mut row = 0;
        assert!(matches!(
            key(&mut s, &mut row, KeyCode::Char('p')),
            KeyAction::Changed
        ));
        assert_eq!(s.preset_name(), "Metal");
        for _ in 0..30 {
            key(&mut s, &mut row, KeyCode::Left);
        }
        assert_eq!(s.preamp, -12);
        key(&mut s, &mut row, KeyCode::Down);
        for _ in 0..30 {
            key(&mut s, &mut row, KeyCode::Right);
        }
        assert_eq!(s.gains[0], 12);
        key(&mut s, &mut row, KeyCode::Char('r'));
        assert_eq!(s.gains, [0; BANDS]);
        assert_eq!(s.preamp, 0);
    }
}
