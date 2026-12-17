//! Teclas multimedia y controles del sistema (MPNowPlaying, SMTC, MPRIS).

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, Clone, Copy)]
pub enum MediaEvent {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekTo(f64),
}

pub struct Media {
    controls: Option<MediaControls>,
}

impl Media {
    /// En Windows hace falta el identificador de la ventana.
    pub fn new(events: UnboundedSender<MediaEvent>, hwnd: Option<*mut std::ffi::c_void>) -> Media {
        let config = PlatformConfig { dbus_name: "net.duomusic.desktop", display_name: "DuoMusic", hwnd };
        let controls = MediaControls::new(config).ok().and_then(|mut c| {
            c.attach(move |e| {
                let ev = match e {
                    MediaControlEvent::Play => Some(MediaEvent::Play),
                    MediaControlEvent::Pause => Some(MediaEvent::Pause),
                    MediaControlEvent::Toggle => Some(MediaEvent::Toggle),
                    MediaControlEvent::Next => Some(MediaEvent::Next),
                    MediaControlEvent::Previous => Some(MediaEvent::Previous),
                    MediaControlEvent::Stop => Some(MediaEvent::Stop),
                    MediaControlEvent::SetPosition(MediaPosition(p)) => Some(MediaEvent::SeekTo(p.as_secs_f64())),
                    _ => None,
                };
                if let Some(ev) = ev {
                    let _ = events.send(ev);
                }
            })
            .ok()?;
            Some(c)
        });
        if controls.is_none() {
            log::info!("controles multimedia del sistema no disponibles");
        }
        Media { controls }
    }

    pub fn set_track(&mut self, title: &str, artist: &str, album: &str, cover: Option<&str>, duration: f64) {
        if let Some(c) = &mut self.controls {
            let _ = c.set_metadata(MediaMetadata {
                title: Some(title),
                artist: Some(artist),
                album: Some(album),
                cover_url: cover,
                duration: (duration > 0.0).then(|| Duration::from_secs_f64(duration)),
            });
        }
    }

    pub fn set_state(&mut self, playing: bool, position: f64) {
        if let Some(c) = &mut self.controls {
            let progress = Some(MediaPosition(Duration::from_secs_f64(position.max(0.0))));
            let _ = c.set_playback(if playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            });
        }
    }

    pub fn clear(&mut self) {
        if let Some(c) = &mut self.controls {
            let _ = c.set_playback(MediaPlayback::Stopped);
        }
    }
}
