#[cfg(target_os = "linux")]
use mpris_server::{Metadata, PlaybackStatus, Player, Time, TrackId};
use std::sync::{Arc, Mutex, mpsc};
#[derive(Clone, Default)]
pub struct State {
    pub track: Option<(String, String, String, String, i64)>,
    pub playing: bool,
    pub position: i64,
    pub art_url: Option<String>,
}
pub enum Command {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
    Seek(i64),
    Position(String, i64),
}
pub fn track_id(path: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "/audrune/track/{}",
        Sha256::digest(path.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
#[cfg(target_os = "linux")]
pub fn start() -> (Arc<Mutex<State>>, mpsc::Receiver<Command>) {
    let state = Arc::new(Mutex::new(State::default()));
    let shared = state.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        tokio::task::LocalSet::new().block_on(&rt, async move {
            let Ok(p) = Player::builder("audrune")
                .identity("Audrune")
                .can_control(true)
                .build()
                .await
            else {
                return;
            };
            macro_rules! hook {
                ($method:ident,$cmd:expr) => {{
                    let tx = tx.clone();
                    p.$method(move |_| {
                        let _ = tx.send($cmd);
                    });
                }};
            }
            hook!(connect_play, Command::Play);
            hook!(connect_pause, Command::Pause);
            hook!(connect_play_pause, Command::Toggle);
            hook!(connect_stop, Command::Stop);
            hook!(connect_next, Command::Next);
            hook!(connect_previous, Command::Previous);
            let t = tx.clone();
            p.connect_seek(move |_, v| {
                let _ = t.send(Command::Seek(v.as_micros()));
            });
            p.connect_set_position(move |_, id, v| {
                let _ = tx.send(Command::Position(id.as_str().to_owned(), v.as_micros()));
            });
            tokio::task::spawn_local(p.run());
            let mut last = None;
            let mut last_art_url: Option<String> = None;
            loop {
                let s = shared.lock().unwrap().clone();
                if s.track != last || s.art_url != last_art_url {
                    let meta = match &s.track {
                        Some((path, artist, album, title, len)) => {
                            let mut builder = Metadata::builder()
                                .trackid(TrackId::try_from(track_id(path)).unwrap())
                                .artist([artist.clone()])
                                .album(album.clone())
                                .title(title.clone())
                                .length(Time::from_micros(*len));
                            if let Some(url) = &s.art_url {
                                builder = builder.art_url(url.clone());
                            }
                            builder.build()
                        }
                        None => Metadata::builder().trackid(TrackId::NO_TRACK).build(),
                    };
                    let _ = p.set_metadata(meta).await;
                    last = s.track.clone();
                    last_art_url = s.art_url.clone();
                }
                let active = s.track.is_some();
                let _ = p.set_can_play(active).await;
                let _ = p.set_can_pause(active).await;
                let _ = p.set_can_seek(active).await;
                let _ = p.set_can_go_next(active).await;
                let _ = p.set_can_go_previous(active).await;
                let _ = p
                    .set_playback_status(if !active {
                        PlaybackStatus::Stopped
                    } else if s.playing {
                        PlaybackStatus::Playing
                    } else {
                        PlaybackStatus::Paused
                    })
                    .await;
                p.set_position(Time::from_micros(s.position));
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        });
    });
    (state, rx)
}

#[cfg(not(target_os = "linux"))]
pub fn start() -> (Arc<Mutex<State>>, mpsc::Receiver<Command>) {
    let (_, rx) = mpsc::channel();
    (Arc::new(Mutex::new(State::default())), rx)
}
