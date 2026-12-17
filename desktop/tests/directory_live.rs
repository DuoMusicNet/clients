//! Run via DoubleMusic/scripts/test-duomusic.py. No desktop keychain or real credentials.
use duomusic_desktop::{api, directory, store};
use serde_json::json;

#[tokio::test]
#[ignore]
async fn una_cuenta_dos_servidores_y_un_solo_codigo_de_dispositivo() {
    let origin = std::env::var("DUOMUSIC_TEST_ACCOUNTS").unwrap();
    assert!(origin.starts_with("http://127.0.0.1:"));
    let client = api::http_client();
    let approval = directory::start(&origin).await.unwrap();
    let reply = client
        .post(format!("{origin}/v1/auth/login"))
        .json(&json!({
            "username": "tester",
            "password": std::env::var("DUOMUSIC_TEST_ACCOUNTS_PASS").unwrap(),
            "transport": "cookie"
        }))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let cookie = reply.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    client
        .post(format!("{origin}/v1/devices/approve"))
        .header("Cookie", cookie)
        .json(&json!({"userCode":approval.user_code, "platform":"desktop"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    let account = approval.poll(&origin).await.unwrap().unwrap();
    let summary=account.community("home",None,None).await.unwrap();
    assert!(summary["profile"].is_null());
    account.community("profile",None,Some(json!({"name":"Prueba de escritorio","visibility":"private","preferences":{}}))).await.unwrap();
    let servers = account.servers().await.unwrap();
    assert_eq!(servers.len(), 2);
    let prefer = std::env::var("DUOMUSIC_TEST_PREFER_DIRECT").as_deref() == Ok("1");
    let relayed = prefer || std::env::var("DUOMUSIC_TEST_RELAY").as_deref() == Ok("1");
    let mut ids = Vec::new();
    for server in &servers {
        assert_eq!(server.relayed, relayed);
        let (url, auth, info) = account.open(server).await.unwrap();
        assert_eq!(info.capabilities.relayed, relayed && !prefer);
        if prefer {
            assert_eq!(server.direct_origin.as_deref(), Some(url.as_str()));
            let mut forced = server.clone();
            forced.direct_origin = None;
            let (gateway, remote, details) = account.open(&forced).await.unwrap();
            assert!(details.capabilities.relayed);
            assert_ne!(gateway, url);
            assert_eq!(remote.session.queue_scope, auth.session.queue_scope);
            assert!(auth.session.queue_scope.is_some());
            api::Api::new(&gateway, remote.session.token.as_ref().unwrap())
                .logout()
                .await
                .unwrap();
        } else {
            assert_eq!(server.origin, url);
        }
        assert!(info.capabilities.server_side_audio);
        assert_eq!(auth.session.method, "online");
        let api = api::Api::new(&url, auth.session.token.as_ref().unwrap());
        assert_ne!(api.token(), account.token.0);
        assert_eq!(api.me().await.unwrap().server_id, server.server_id);
        assert!(api.sources().await.unwrap().items.contains_key("local"));
        if info.capabilities.playback_resume {
            let resume = api.resume_playback().await.unwrap();
            assert_eq!(resume.playback_mode, "single");
            assert!(resume.snapshot.is_none());
        }
        if std::env::var("DUOMUSIC_TEST_MEASURE").as_deref() == Ok("1") && server.name == "casa" {
            first_audio(&api, info.capabilities.relayed).await;
        }
        let track = api
            .tracks(0)
            .await
            .unwrap()
            .items
            .into_iter()
            .next()
            .unwrap();
        let metadata=json!({"title":track.title,"artist":track.artist,"duration":track.duration,"album":track.album});
        let made=account.community("playlists",None,Some(json!({"action":"create","title":"Lista privada","visibility":"private",
            "tracks":[metadata.clone(),metadata.clone()]}))).await.unwrap();
        let list=account.community("playlists",Some(("id",made["id"].as_str().unwrap())),None).await.unwrap();
        let visible=list["tracks"].as_array().unwrap();
        assert_eq!(visible.len(),2);
        assert!(visible.iter().all(|v|v.get("id").is_none()&&v.get("streamUrl").is_none()));
        let resolved=api.match_community(visible,false).await.unwrap();
        assert_eq!(resolved["matches"][0]["choices"][0]["track"]["id"],track.id);
        assert_eq!(resolved["matches"][1]["choices"][0]["track"]["id"],track.id);
        let reply = client
            .get(api.audio_url(&track.id, "original", false))
            .header("Authorization", api.bearer())
            .header("Range", "bytes=0-63")
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), 206);
        let etag = reply.headers()["etag"].to_str().unwrap().to_string();
        let prefix = reply.bytes().await.unwrap();
        assert_eq!(prefix.len(), 64);
        assert!(info.capabilities.downloads);
        let data = std::path::PathBuf::from(std::env::var("DUOMUSIC_DATA_DIR").unwrap());
        assert!(data.starts_with(std::env::temp_dir()));
        std::fs::create_dir_all(&data).unwrap();
        let partial = data.join("partial-audio.part");
        std::fs::write(&partial, &prefix).unwrap();
        std::fs::write(partial.with_extension("validator"), &etag).unwrap();
        let download_url = format!("{}&download=1", api.audio_url(&track.id, "original", false));
        let progress = api::DownloadProgress::default();
        api.download(&download_url, &partial, &progress)
            .await
            .unwrap();
        let direct = client
            .get(download_url)
            .header("Authorization", api.bearer())
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        assert_eq!(std::fs::read(&partial).unwrap(), direct.as_ref());
        assert_eq!(progress.bytes(), (direct.len() as u64, direct.len() as u64));
        let owner = format!("test-{}", server.server_id);
        let copy = store::download_track(
            api.clone(),
            owner.clone(),
            track.clone(),
            "original".into(),
            api::DownloadProgress::default(),
        )
        .await
        .unwrap();
        let mut offline = store::OfflineIndex::default();
        offline.upsert(copy.clone());
        store::save_offline(&owner, &offline);
        assert_eq!(
            store::load_offline(&owner).items[0].size,
            direct.len() as u64
        );
        assert!(store::load_offline("other-user").items.is_empty());
        std::fs::write(store::offline_path(&owner, &copy.file), b"broken").unwrap();
        assert!(store::load_offline(&owner).items.is_empty());
        if info.capabilities.playback_resume {
            let device = "a".repeat(32);
            let output = format!("{url}/api/v1/playback/output");
            let claim = client.post(&output)
                .header("Authorization", api.bearer())
                .json(&json!({"action":"claim","deviceId":device,"trackId":track.id}))
                .send().await.unwrap().error_for_status().unwrap()
                .json::<serde_json::Value>().await.unwrap();
            client.post(&output)
                .header("Authorization", api.bearer())
                .json(&json!({"action":"release","deviceId":device,"trackId":track.id,
                    "turn":claim["turn"],"track":track,"position":0.25}))
                .send().await.unwrap().error_for_status().unwrap();
            let (other_url, other, _) = account.open(server).await.unwrap();
            let second = api::Api::new(&other_url, other.session.token.as_ref().unwrap());
            let saved = second.resume_playback().await.unwrap().snapshot.unwrap();
            assert_eq!(saved.playing, Some(false));
            assert_eq!(saved.queue[saved.index].id, track.id);
            assert_eq!(saved.position, 0.25);
            second.logout().await.unwrap();
        }
        api.logout().await.unwrap();
        assert!(api.me().await.unwrap_err().is_unauthorized());
        ids.push(auth.user.id);
    }
    assert_ne!(ids[0], ids[1]);
    let mut replaced = servers[0].clone();
    replaced.direct_origin = None;
    replaced.origin = servers[1].origin.clone();
    assert!(account.open(&replaced).await.is_err());
    account.logout().await;
    assert!(account.servers().await.is_err());
}

async fn first_audio(api: &api::Api, gateway: bool) {
    use duomusic_desktop::audio::{Engine, Event, TrackRequest};
    use std::time::{Duration, Instant};
    let tracks = api.tracks(0).await.unwrap().items;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let player = Engine::start(tx);
    player.set_volume(0.0);
    for (sample, title) in ["Primera nieve", "Cristal", "Ventana al norte"]
        .iter()
        .enumerate()
    {
        let t = tracks.iter().find(|t| t.title == *title).unwrap();
        for quality in ["original", "remux", "192"] {
            for attempt in 0..2 {
                let tag = format!("{sample}-{quality}-{attempt}");
                let request = TrackRequest {
                    token: tag.clone(),
                    url: if quality == "remux" {
                        api.audio_url(&t.id, "original", false)
                            .replace("format=original", "format=mp4")
                    } else {
                        api.audio_url(&t.id, quality, false)
                    },
                    auth: api.bearer(),
                    fallback_url: None,
                    local: None,
                };
                let started = Instant::now();
                player.play(request, 0., false);
                tokio::time::timeout(Duration::from_secs(30), async {
                    loop {
                        match rx.recv().await.unwrap() {
                            Event::Started { token } if token == tag => break,
                            Event::Error { error, .. } => panic!("Audio startup failed: {error:?}"),
                            _ => {}
                        }
                    }
                })
                .await
                .unwrap();
                let first_ms = started.elapsed().as_micros() as f64 / 1000.;
                let seeking = Instant::now();
                player.seek(13.);
                tokio::time::timeout(Duration::from_secs(10), async {
                    while !player
                        .clock()
                        .is_some_and(|(key, position)| key == tag && position > 13.01)
                    {
                        tokio::time::sleep(Duration::from_millis(3)).await;
                    }
                })
                .await
                .unwrap();
                let seek_ms = seeking.elapsed().as_micros() as f64 / 1000.;
                println!(
                    "DM_AUDIO {}",
                    json!({"gateway":gateway,"sample":sample,"quality":quality,"attempt":attempt,"firstMs":first_ms,"seekMs":seek_ms})
                );
                player.stop();
            }
        }
    }
}
