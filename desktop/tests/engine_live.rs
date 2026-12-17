//! Pruebas del motor de audio contra un servidor real. Se ejecutan con:
//!
//! ```sh
//! DUOMUSIC_TEST_SERVER=http://127.0.0.1:3457 DUOMUSIC_TEST_USER=tester DUOMUSIC_TEST_PASS=… \
//!   cargo test --test engine_live -- --ignored --test-threads=1
//! ```
//!
//! Abren la salida de audio real, pero con el volumen a cero: no suena nada.

use duomusic_desktop::api::{self, Api};
use duomusic_desktop::audio::{Engine, Event, LoadError, TrackRequest};
use duomusic_desktop::model::Track;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

async fn api() -> Api {
    let origin = std::env::var("DUOMUSIC_TEST_SERVER").expect("DUOMUSIC_TEST_SERVER");
    let user = std::env::var("DUOMUSIC_TEST_USER").expect("DUOMUSIC_TEST_USER");
    let pass = std::env::var("DUOMUSIC_TEST_PASS").expect("DUOMUSIC_TEST_PASS");
    let reply = api::login(&origin, &user, &pass).await.expect("login");
    Api::new(&origin, &reply.session.token.expect("token"))
}

async fn all_tracks(api: &Api) -> Vec<Track> {
    api.tracks(0).await.expect("tracks").items
}

fn find(tracks: &[Track], title: &str) -> Track {
    tracks.iter().find(|t| t.title == title).unwrap_or_else(|| panic!("falta {title}")).clone()
}

fn request(api: &Api, t: &Track, quality: &str) -> TrackRequest {
    let fallback = (quality == "original").then(|| api.audio_url(&t.id, "320", false));
    TrackRequest { token: t.id.clone(), url: api.audio_url(&t.id, quality, false), fallback_url: fallback, auth: api.bearer(), local: None }
}

fn engine() -> (Engine, UnboundedReceiver<Event>) {
    let (tx, rx) = unbounded_channel();
    let e = Engine::start(tx);
    e.set_volume(0.0);
    (e, rx)
}

/// Espera un evento que cumpla `want`; falla si llega un error o se agota el tiempo.
async fn wait_for(rx: &mut UnboundedReceiver<Event>, secs: u64, want: impl Fn(&Event) -> bool) -> Event {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let ev = tokio::time::timeout(left, rx.recv()).await.expect("tiempo agotado").expect("canal");
        if let Event::Error { error, token } = &ev {
            panic!("error inesperado en {token}: {error:?}");
        }
        if want(&ev) {
            return ev;
        }
    }
}

async fn plays_and_advances(title: &str, quality: &str, expected_codec: &str) {
    let api = api().await;
    let t = find(&all_tracks(&api).await, title);
    let (e, mut rx) = engine();
    e.play(request(&api, &t, quality), 0.0, false);
    let info = wait_for(&mut rx, 60, |ev| matches!(ev, Event::Info { .. })).await;
    let Event::Info { info, .. } = info else { unreachable!() };
    assert_eq!(info.codec.as_deref(), Some(expected_codec), "{title}: {info:?}");
    wait_for(&mut rx, 30, |ev| matches!(ev, Event::Started { .. })).await;
    let (_, p0) = e.clock().unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (tok, p1) = e.clock().unwrap();
    assert_eq!(tok, t.id);
    assert!(p1 - p0 > 1.2 && p1 - p0 < 1.8, "{title}: de {p0} a {p1}");
    e.stop();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_flac_original() {
    plays_and_advances("Primera nieve", "original", "flac").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_mp3_original() {
    plays_and_advances("Bajamar", "original", "mp3").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_m4a_aac_original() {
    plays_and_advances("Tokyo Drift Line", "original", "aac").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_alac_original() {
    plays_and_advances("Olvidar el mar", "original", "alac").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_wav_original() {
    plays_and_advances("Lo que queda", "original", "pcm_s16le").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_opus_original() {
    plays_and_advances("Pulse", "original", "opus").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn reproduce_fmp4_convertido() {
    plays_and_advances("Primera nieve", "320", "aac").await;
    plays_and_advances("Bajamar", "128", "aac").await;
}

async fn seek_check(title: &str, quality: &str) {
    let api = api().await;
    let t = find(&all_tracks(&api).await, title);
    let (e, mut rx) = engine();
    e.play(request(&api, &t, quality), 0.0, false);
    wait_for(&mut rx, 60, |ev| matches!(ev, Event::Started { .. })).await;
    for target in [25.0, 5.0, 30.0] {
        let t0 = Instant::now();
        e.seek(target);
        tokio::time::sleep(Duration::from_millis(1000)).await;
        let (_, pos) = e.clock().unwrap();
        let elapsed = t0.elapsed().as_secs_f64();
        assert!(pos >= target && pos <= target + elapsed + 0.1, "{title}/{quality}: salto a {target}, posición {pos}");
    }
    e.stop();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn saltos_precisos_en_cada_formato() {
    seek_check("Primera nieve", "original").await;
    seek_check("Rompeolas", "original").await;
    seek_check("Tokyo Drift Line", "original").await;
    seek_check("Primera nieve", "320").await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn empieza_en_una_posicion_guardada_y_en_pausa() {
    let api = api().await;
    let t = find(&all_tracks(&api).await, "Primera nieve");
    let (e, mut rx) = engine();
    e.play(request(&api, &t, "original"), 20.0, true);
    wait_for(&mut rx, 30, |ev| matches!(ev, Event::Info { .. })).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(e.clock().unwrap().1, 20.0, "en pausa el reloj no avanza");
    e.set_paused(false);
    tokio::time::sleep(Duration::from_millis(800)).await;
    let p = e.clock().unwrap().1;
    assert!(p > 20.3 && p < 21.0, "posición {p}");
    e.stop();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn encadena_sin_cortes_y_avisa_al_terminar() {
    let api = api().await;
    let tracks = all_tracks(&api).await;
    let (a, b) = (find(&tracks, "Primera nieve"), find(&tracks, "Cristal"));
    let (e, mut rx) = engine();
    // A 4 s del final de una pista de 45 s, con la siguiente preparada.
    e.play(request(&api, &a, "original"), 41.0, false);
    e.preload(Some(request(&api, &b, "original")));
    wait_for(&mut rx, 30, |ev| matches!(ev, Event::Started { token } if *token == a.id)).await;
    let before = Instant::now();
    wait_for(&mut rx, 15, |ev| matches!(ev, Event::Started { token } if *token == b.id)).await;
    let waited = before.elapsed().as_secs_f64();
    assert!(waited > 3.0 && waited < 4.7, "cambió a los {waited} s");
    let (tok, pos) = e.clock().unwrap();
    assert_eq!(tok, b.id);
    assert!(pos < 0.5, "la siguiente empieza desde cero: {pos}");

    // Última de la cola: al acabar llega Ended.
    e.seek(36.0);
    wait_for(&mut rx, 15, |ev| matches!(ev, Event::Ended { token } if *token == b.id)).await;
    e.stop();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn cancion_inexistente_da_error_claro() {
    let api = api().await;
    let (e, mut rx) = engine();
    let t = Track { id: "local:t_00000000000000000000000000000000".into(), ..Default::default() };
    e.play(request(&api, &t, "original"), 0.0, false);
    let got = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(Event::Error { error, .. }) = rx.recv().await {
                return error;
            }
        }
    })
    .await
    .expect("error");
    assert_eq!(got, LoadError::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn token_revocado_da_unauthorized() {
    let origin = std::env::var("DUOMUSIC_TEST_SERVER").unwrap();
    let good = api().await;
    let t = find(&all_tracks(&good).await, "Primera nieve");
    let bad = Api::new(&origin, "token-invalido");
    let (e, mut rx) = engine();
    e.play(request(&bad, &t, "original"), 0.0, false);
    let got = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(Event::Error { error, .. }) = rx.recv().await {
                return error;
            }
        }
    })
    .await
    .expect("error");
    assert_eq!(got, LoadError::Unauthorized);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn servidor_inaccesible_reintenta_y_da_error_de_red() {
    let (e, mut rx) = engine();
    // El puerto 9 (discard) está cerrado: conexión rechazada en cada intento.
    let req = TrackRequest { token: "x".into(), url: "http://127.0.0.1:9/a".into(), fallback_url: None, auth: "Bearer x".into(), local: None };
    e.play(req, 0.0, false);
    let t0 = Instant::now();
    let got = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            if let Some(Event::Error { error, .. }) = rx.recv().await {
                return error;
            }
        }
    })
    .await
    .expect("error");
    assert_eq!(got, LoadError::Network);
    assert!(t0.elapsed() > Duration::from_secs(5), "debe reintentar antes de rendirse");
}

/// HTTPS con los clientes reales: el resto de pruebas usa HTTP local.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn tls_funciona_en_ambos_clientes() {
    let err = api::discover("https://example.com").await.expect_err("no es un servidor DuoMusic");
    assert!(err.status.is_some(), "TLS debe completarse y dar un estado HTTP: {err:?}");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let opened = tokio::task::spawn_blocking(move || {
        duomusic_desktop::audio::source::HttpSource::open("https://example.com/", "Bearer prueba", &cancel).map(|_| ())
    })
    .await
    .unwrap();
    assert_ne!(opened.err(), Some(LoadError::Network), "el cliente de audio debe completar TLS");
}

/// `wss://` con el cliente real: `example.com` no es un WebSocket, así que debe completar
/// TLS y responder con un error HTTP, no con un fallo de TLS.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn tls_funciona_en_el_websocket() {
    use tokio_tungstenite::tungstenite::Error;
    let got = tokio_tungstenite::connect_async("wss://example.com/").await;
    assert!(matches!(got, Err(Error::Http(_))), "{:?}", got.map(|_| ()));
}
