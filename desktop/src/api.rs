//! Cliente del contrato HTTP v1. El Bearer solo viaja a rutas del servidor
//! configurado, las redirecciones están desactivadas y las portadas se piden con
//! un cliente aparte, sin credenciales.

use crate::audio::source::AudioHeaders;
use crate::model::*;
use reqwest::{Method, StatusCode, redirect};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: Option<u16>,
    pub code: String,
    pub message: String,
}

impl ApiError {
    fn network(e: impl std::fmt::Display) -> Self {
        ApiError { status: None, code: "NETWORK".into(), message: e.to_string() }
    }
    /// Fallo del disco del equipo, no del servidor.
    pub fn local(e: impl std::fmt::Display) -> Self {
        ApiError { status: Some(0), code: "LOCAL".into(), message: e.to_string() }
    }
    /// Solo un 401 invalida la sesión; red, 429 y 5xx la conservan.
    pub fn is_unauthorized(&self) -> bool {
        self.status == Some(401)
    }
    pub fn is_not_found(&self) -> bool {
        self.status == Some(404)
    }
    pub fn user_message(&self) -> String {
        match self.status {
            None => "No se puede conectar con el servidor".into(),
            Some(401) if self.code == "INVALID_CREDENTIALS" => "Usuario o contraseña incorrectos".into(),
            Some(403) if self.code == "INVALID_PASSWORD" => "La contraseña actual no es correcta".into(),
            Some(401) => "La sesión ha caducado".into(),
            Some(404) if self.code == "PAIRING_NOT_FOUND" => "El código de vinculación no existe o ha caducado".into(),
            Some(409) if self.code == "PERSONALIZATION_DISABLED" => "Activa la personalización en Ajustes para usar esta función".into(),
            Some(409) if self.code == "INSUFFICIENT_HISTORY" => "Escucha al menos 3 canciones para preparar tus listas «Para ti»".into(),
            Some(409) if self.code == "ACCOUNT_CHANGED" => "La cuenta activa ha cambiado; vuelve a intentarlo".into(),
            Some(410) => "Este servidor requiere otra versión del cliente".into(),
            Some(413) => "Has alcanzado el límite de elementos permitidos".into(),
            Some(429) if self.code == "DJ_RATE_LIMIT" => "Has alcanzado el límite diario de DJ Lua".into(),
            Some(429) if self.code == "SPOTIFY_IMPORT_BUSY" => "Ya hay una importación de Spotify en curso".into(),
            Some(429) => "Demasiados intentos; prueba de nuevo en un momento".into(),
            Some(503) if self.code == "AI_NOT_CONFIGURED" => "La IA no está disponible en este servidor".into(),
            Some(s) if s >= 500 => "El servidor no está disponible ahora mismo".into(),
            _ if !self.message.is_empty() => self.message.clone(),
            Some(s) => format!("Error {s}"),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Default, Clone, Debug)]
pub struct DownloadProgress {
    received: Arc<std::sync::atomic::AtomicU64>,
    expected: Arc<std::sync::atomic::AtomicU64>,
}

impl DownloadProgress {
    pub fn bytes(&self) -> (u64, u64) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.received.load(Relaxed), self.expected.load(Relaxed))
    }
}

const CONTINUATION_SIZE: usize = 20;

/// Codifica un id completo como un único segmento de ruta (`local:t_1` → `local%3At_1`).
pub fn segment(id: &str) -> String {
    let mut out = String::with_capacity(id.len() + 8);
    for b in id.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Normaliza lo que escribe el usuario a un origen sin barra final ni `/api/v1`.
/// Sin esquema se asume HTTPS. Devuelve el origen o un mensaje de error.
pub fn normalize_origin(input: &str) -> Result<String, String> {
    let raw = input.trim();
    if raw.trim_end_matches('/').is_empty() {
        return Err("Escribe la dirección del servidor".into());
    }
    let with_scheme =
        if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    let parsed = url::Url::parse(&with_scheme).map_err(|_| "La dirección no es válida".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("La dirección debe empezar por http:// o https://".into());
    }
    let host = parsed.host_str().ok_or("La dirección no es válida")?;
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("La dirección no puede incluir credenciales".into());
    }
    let path = parsed.path().trim_end_matches('/');
    if !path.is_empty() && path != "/api/v1" {
        return Err("Indica solo el servidor, sin ruta".into());
    }
    let host = if host.contains(':') && !host.starts_with('[') { format!("[{host}]") } else { host.to_string() };
    Ok(match parsed.port() {
        Some(p) => format!("{}://{}:{}", parsed.scheme(), host, p),
        None => format!("{}://{}", parsed.scheme(), host),
    })
}

/// Cliente para usar antes de tener sesión.
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("DuoMusicDesktop/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .redirect(redirect::Policy::none())
        .build()
        .expect("cliente HTTP")
}

async fn decode_error(resp: reqwest::Response) -> ApiError {
    let status = resp.status().as_u16();
    let body: serde_json::Value = resp.json().await.unwrap_or_default();
    ApiError {
        status: Some(status),
        code: body.get("error").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
        message: body.get("message").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
    }
}

pub async fn discover(origin: &str) -> ApiResult<Discovery> {
    let resp = http_client().get(format!("{origin}/api/v1")).send().await.map_err(ApiError::network)?;
    if !resp.status().is_success() {
        return Err(decode_error(resp).await);
    }
    resp.json().await.map_err(ApiError::network)
}

pub async fn login(origin: &str, username: &str, password: &str) -> ApiResult<AuthReply> {
    #[derive(Serialize)]
    struct Body<'a> {
        username: &'a str,
        password: &'a str,
        transport: &'a str,
    }
    let resp = http_client()
        .post(format!("{origin}/api/v1/auth/login"))
        .json(&Body { username, password, transport: "bearer" })
        .send()
        .await
        .map_err(ApiError::network)?;
    if !resp.status().is_success() {
        return Err(decode_error(resp).await);
    }
    resp.json().await.map_err(ApiError::network)
}

#[derive(Clone)]
pub struct Api {
    pub origin: Arc<str>,
    token: Arc<str>,
    pub source: String,
    pub transcode: bool,
    pub standalone: bool,
    http: reqwest::Client,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Api({})", self.origin)
    }
}

impl Api {
    pub fn new(origin: &str, token: &str) -> Self {
        Api { origin: origin.into(), token: token.into(), http: http_client(), source: String::new(), transcode: true, standalone: false }
    }

    pub fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    fn url(&self, path: &str) -> String {
        let mut url = format!("{}/api/v1{}", self.origin, path);
        let collection = path.split('?').next().unwrap_or(path);
        if !self.source.is_empty() && matches!(collection,
            "/catalog/featured" | "/catalog/daily" | "/catalog/discovery" | "/catalog/search" |
            "/catalog/albums" | "/catalog/artists" | "/catalog/tracks" | "/catalog/playlists")
        {
            url.push(if path.contains('?') { '&' } else { '?' });
            url.push_str("source=");
            url.push_str(&segment(&self.source));
        }
        url
    }

    async fn send(&self, method: Method, path: &str, body: Option<serde_json::Value>) -> ApiResult<reqwest::Response> {
        let mut req = self.http.request(method, self.url(path)).header("Authorization", self.bearer());
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req.send().await.map_err(ApiError::network)?;
        if resp.status().is_success() || resp.status() == StatusCode::NOT_MODIFIED {
            Ok(resp)
        } else {
            Err(decode_error(resp).await)
        }
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> ApiResult<T> {
        self.send(Method::GET, path, None).await?.json().await.map_err(ApiError::network)
    }

    async fn write(&self, method: Method, path: &str, body: Option<serde_json::Value>) -> ApiResult<()> {
        self.send(method, path, body).await.map(|_| ())
    }

    // ---- Sesión

    pub(crate) fn artwork(&self, url: &str) -> reqwest::RequestBuilder {
        let request = self.http.get(url);
        if url.starts_with(&self.url("/catalog/artwork/")) {
            request.bearer_auth(self.token.as_ref())
        } else {
            request
        }
    }

    pub async fn match_community(&self, tracks:&[serde_json::Value],modules:bool)->ApiResult<serde_json::Value>{
        let body=serde_json::json!({"tracks":tracks,"modules":modules});
        self.send(Method::POST,"/catalog/resolve",Some(body)).await?.json().await.map_err(ApiError::network)
    }

    pub async fn sources(&self) -> ApiResult<SourceList> {
        self.get("/sources").await
    }

    pub async fn resume_playback(&self) -> ApiResult<crate::connect::ResumeReply> {
        let mut reply: crate::connect::ResumeReply = self.get("/playback/resume").await?;
        if let Some(snapshot) = &mut reply.snapshot {
            for track in &mut snapshot.queue {
                track.cover_url = track.cover_url.as_deref()
                    .filter(|url| url.starts_with("/api/v1/catalog/artwork/"))
                    .map(|path| format!("{}{path}", self.origin));
            }
        }
        Ok(reply)
    }

    pub async fn me(&self) -> ApiResult<AuthReply> {
        self.get("/auth/me").await
    }

    pub async fn logout(&self) -> ApiResult<()> {
        self.write(Method::POST, "/auth/logout", None).await
    }

    /// Revoca todas las sesiones de la cuenta, incluida esta.
    pub async fn change_password(&self, current: &str, new: &str) -> ApiResult<()> {
        let body = serde_json::json!({ "currentPassword": current, "newPassword": new });
        self.write(Method::PUT, "/auth/password", Some(body)).await
    }

    // ---- Catálogo

    pub async fn home(&self) -> ApiResult<Vec<Shelf>> {
        let featured: RawFeatured = self.get("/catalog/featured").await?;
        let mut shelves = Vec::new();
        let mut push = |raw: Option<RawShelf>, kind, fallback: &str| {
            if let Some(raw) = raw {
                shelves.push(Shelf::parse(raw, kind, fallback));
            }
        };
        push(featured.followed, ShelfKind::Mixed, "De tus artistas");
        push(featured.albums, ShelfKind::Albums, "Álbumes");
        push(featured.artists, ShelfKind::Artists, "Artistas");
        push(featured.pools, ShelfKind::Playlists, "Listas");
        push(featured.discovery, ShelfKind::Playlists, "Descubrimiento");
        push(featured.playlists, ShelfKind::Playlists, "Playlists");

        // Diario y descubrimiento son opcionales: su fallo no debe vaciar el inicio.
        let (daily, discovery) = tokio::join!(
            self.get::<RawShelves>("/catalog/daily"),
            self.get::<RawShelves>("/catalog/discovery")
        );
        for raw in daily.into_iter().chain(discovery).flat_map(|s| s.shelves) {
            shelves.push(Shelf::parse(raw, ShelfKind::Playlists, "Listas"));
        }
        Ok(dedupe_shelves(shelves))
    }

    pub async fn daily(&self) -> ApiResult<EditorialPage> {
        let raw: RawShelves = self.get("/catalog/daily").await?;
        let shelves = dedupe_shelves(
            raw.shelves.into_iter().map(|s| Shelf::parse(s, ShelfKind::Playlists, "Listas del día")).collect(),
        );
        Ok(EditorialPage { shelves, note: raw.note })
    }

    pub async fn discovery(&self) -> ApiResult<EditorialPage> {
        let raw: RawShelves = self.get("/catalog/discovery").await?;
        let shelves = dedupe_shelves(
            raw.shelves.into_iter().map(|s| Shelf::parse(s, ShelfKind::Playlists, "Descubrimiento")).collect(),
        );
        Ok(EditorialPage { shelves, note: raw.note })
    }

    pub async fn search(&self, q: &str) -> ApiResult<SearchResults> {
        let q: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
        self.get(&format!("/catalog/search?q={q}")).await
    }

    pub async fn album(&self, id: &str) -> ApiResult<Album> {
        self.get(&format!("/catalog/albums/{}", segment(id))).await
    }

    pub async fn artist(&self, id: &str) -> ApiResult<ArtistPage> {
        self.get(&format!("/catalog/artists/{}", segment(id))).await
    }

    pub async fn playlist(&self, id: &str) -> ApiResult<Playlist> {
        self.playlist_with_title(id, None).await
    }

    pub async fn playlist_with_title(&self, id: &str, title: Option<&str>) -> ApiResult<Playlist> {
        let mut path = format!("/catalog/playlists/{}", segment(id));
        if let Some(t) = title.filter(|s| !s.is_empty()) {
            let q: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
            path.push_str(&format!("?title={q}"));
        }
        self.get(&path).await
    }

    pub async fn artist_playlists(&self, id: &str) -> ApiResult<ArtistPlaylistsReply> {
        self.get(&format!("/catalog/artists/{}/playlists", segment(id))).await
    }

    pub async fn albums(&self, offset: u64) -> ApiResult<Paged<Album>> {
        match self.get(&format!("/catalog/albums?limit=120&offset={offset}")).await {
            Ok(p) => Ok(p),
            // En servidores DuoMusic Core sin índice propio, /catalog/albums devuelve 404:
            // se muestran los álbumes destacados como hace la web.
            Err(e) if e.is_not_found() && offset == 0 => {
                let f: RawFeatured = self.get("/catalog/featured").await?;
                let items = f
                    .albums
                    .map(|s| Shelf::parse(s, ShelfKind::Albums, "Álbumes").items)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|i| match i {
                        Item::Album(a) => Some(a),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let total = items.len() as u64;
                Ok(Paged { items, total: Some(total) })
            }
            Err(e) => Err(e),
        }
    }

    pub async fn artists(&self, offset: u64) -> ApiResult<Paged<Artist>> {
        match self.get(&format!("/catalog/artists?limit=120&offset={offset}")).await {
            Ok(p) => Ok(p),
            Err(e) if e.is_not_found() && offset == 0 => {
                let f: RawFeatured = self.get("/catalog/featured").await?;
                let items = f
                    .artists
                    .map(|s| Shelf::parse(s, ShelfKind::Artists, "Artistas").items)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|i| match i {
                        Item::Artist(a) => Some(a),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                let total = items.len() as u64;
                Ok(Paged { items, total: Some(total) })
            }
            Err(e) => Err(e),
        }
    }

    pub async fn tracks(&self, offset: u64) -> ApiResult<Paged<Track>> {
        self.get(&format!("/catalog/tracks?limit=120&offset={offset}")).await
    }

    pub async fn artist_tracks(&self, id: &str) -> ApiResult<Vec<Track>> {
        #[derive(serde::Deserialize)]
        struct Reply {
            #[serde(default)]
            items: Vec<Track>,
            #[serde(default)]
            tracks: Vec<Track>,
        }
        let r: Reply = self.get(&format!("/catalog/artists/{}/tracks?limit=200", segment(id))).await?;
        Ok(if r.items.is_empty() { r.tracks } else { r.items })
    }

    /// Canciones para seguir sonando al acabar la cola:
    /// 1) Intenta `POST /api/v1/catalog/autoplay` (DuoMusic Core, igual que la web).
    /// 2) Si el servidor responde 404 (DoubleMusic local), combina el mismo artista y la biblioteca.
    pub async fn continuation(&self, seeds: Vec<Track>, exclude: Vec<String>) -> ApiResult<Vec<Track>> {
        #[derive(serde::Deserialize)]
        struct AutoplayReply {
            #[serde(default)]
            tracks: Vec<Track>,
        }
        let seed_payload: Vec<serde_json::Value> = seeds
            .iter()
            .take(5)
            .map(|t| serde_json::json!({ "id": t.id, "title": t.title, "artist": t.artist_line() }))
            .collect();
        let excl_payload: Vec<&str> = exclude.iter().rev().take(500).map(String::as_str).collect();
        let body = serde_json::json!({ "seeds": seed_payload, "exclude": excl_payload });
        match self.send(Method::POST, "/catalog/autoplay", Some(body)).await {
            Ok(resp) => {
                let r: AutoplayReply = resp.json().await.map_err(ApiError::network)?;
                return Ok(r.tracks);
            }
            Err(e) if e.is_not_found() || e.status == Some(405) || e.status == Some(501) => {}
            Err(e) if e.is_unauthorized() => return Err(e),
            Err(_) => {}
        }

        let Some(seed) = seeds.last() else { return Ok(Vec::new()) };
        let same_artist = match seed.artist_target() {
            Some(id) => self.artist_tracks(&id).await.unwrap_or_default(),
            None => Vec::new(),
        };
        let first = self.tracks(0).await?;
        let mut library = first.items;
        if let Some(total) = first.total.filter(|t| *t > 500) {
            use rand::Rng;
            let offset = rand::rng().random_range(500..total);
            if let Ok(more) = self.tracks(offset).await {
                library.extend(more.items);
            }
        }
        Ok(crate::queue::pick_continuation(same_artist, library, &exclude, CONTINUATION_SIZE))
    }

    /// Resuelve un nombre de artista (incluso compuesto: «A & B», «A feat. B») usando búsqueda.
    pub async fn resolve_artists(&self, name: &str) -> ApiResult<Vec<ArtistRef>> {
        let parts = split_artist_names(name);
        let first = self.search(name).await?;
        let exact: Vec<ArtistRef> = first
            .artists
            .iter()
            .filter(|a| a.name.eq_ignore_ascii_case(name.trim()))
            .map(|a| ArtistRef { id: Some(a.id.clone()), name: a.name.clone() })
            .collect();
        if !exact.is_empty() {
            return Ok(exact);
        }
        if parts.len() > 1 {
            let mut out: Vec<ArtistRef> = Vec::new();
            for part in parts {
                if let Ok(res) = self.search(&part).await {
                    if let Some(hit) = res
                        .artists
                        .iter()
                        .find(|a| a.name.eq_ignore_ascii_case(&part))
                        .or_else(|| res.artists.first())
                    {
                        if !out.iter().any(|x| x.id.as_deref() == Some(hit.id.as_str())) {
                            out.push(ArtistRef { id: Some(hit.id.clone()), name: hit.name.clone() });
                        }
                    }
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
        Ok(first
            .artists
            .into_iter()
            .take(6)
            .map(|a| ArtistRef { id: Some(a.id), name: a.name })
            .collect())
    }

    pub async fn lyrics(&self, track: &Track) -> ApiResult<Option<(String, Option<String>)>> {
        let mut path = format!("/lyrics/{}", segment(&track.id));
        let mut sep = '?';
        if track.duration_secs() > 0.0 {
            path.push_str(&format!("?duration={}", track.duration_secs()));
            sep = '&';
        }
        if let Some(album) = track.album_id.as_deref().filter(|a| !a.is_empty()) {
            let a: String = url::form_urlencoded::byte_serialize(album.as_bytes()).collect();
            path.push_str(&format!("{sep}albumId={a}"));
        }
        match self.send(Method::GET, &path, None).await {
            Ok(r) if r.status() == StatusCode::NO_CONTENT => Ok(None),
            Ok(r) => {
                let source = r
                    .headers()
                    .get("x-lyrics-source")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| match s.trim().to_ascii_lowercase().as_str() {
                        "apple" => "Apple Music".to_string(),
                        "amazon" => "Amazon Music".to_string(),
                        other if !other.is_empty() => other.to_string(),
                        _ => String::new(),
                    })
                    .filter(|s| !s.is_empty());
                let body = r.text().await.map_err(ApiError::network)?;
                Ok(Some((body, source)))
            }
            Err(e) if e.is_not_found() => Ok(None),
            Err(e) => Err(e),
        }
    }

    // ---- Administración (DoubleMusic)

    pub async fn admin_scan_status(&self) -> ApiResult<ScanStatus> {
        self.get("/admin/scan").await
    }

    pub async fn admin_start_scan(&self) -> ApiResult<ScanStatus> {
        self.send(Method::POST, "/admin/scan", None).await?.json().await.map_err(ApiError::network)
    }

    // ---- Personalización con IA, historial en servidor, radios, DJ Lua, Spotify y vinculación TV

    pub async fn personalization(&self) -> ApiResult<PersonalizationStatus> {
        self.get("/personalization").await
    }

    pub async fn set_personalization(&self, account_id: &str, enabled: bool) -> ApiResult<PersonalizationStatus> {
        let body = serde_json::json!({ "accountId": account_id, "enabled": enabled });
        self.send(Method::PUT, "/personalization", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn upload_listens(&self, account_id: &str, events: &[ListenEvent]) -> ApiResult<()> {
        if events.is_empty() {
            return Ok(());
        }
        let body = serde_json::json!({ "accountId": account_id, "events": events });
        self.write(Method::POST, "/history/listens", Some(body)).await
    }

    pub async fn clear_listens(&self) -> ApiResult<()> {
        self.write(Method::DELETE, "/history/listens", None).await
    }

    pub async fn personal_daily(&self) -> ApiResult<DailyRecommendations> {
        self.get("/recommendations/daily").await
    }

    pub async fn refresh_personal_daily(&self, account_id: &str) -> ApiResult<()> {
        let body = serde_json::json!({ "accountId": account_id });
        self.write(Method::POST, "/recommendations/daily/refresh", Some(body)).await
    }

    pub async fn start_radio(&self, account_id: &str, request_id: &str, seed: &Track) -> ApiResult<AiCollection> {
        let body = serde_json::json!({
            "accountId": account_id,
            "requestId": request_id,
            "seed": seed,
        });
        self.send(Method::POST, "/radios", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn get_radio(&self, id: &str) -> ApiResult<AiCollection> {
        self.get(&format!("/radios/{}", segment(id))).await
    }

    pub async fn next_radio(&self, id: &str, account_id: &str, batch: i32, exclude: &[String]) -> ApiResult<()> {
        let body = serde_json::json!({
            "accountId": account_id,
            "batch": batch,
            "exclude": exclude,
        });
        self.write(Method::POST, &format!("/radios/{}/next", segment(id)), Some(body)).await
    }

    pub async fn start_dj(
        &self,
        account_id: &str,
        request_id: &str,
        message: &str,
        seed: Option<&Track>,
        exclude: &[String],
    ) -> ApiResult<AiCollection> {
        let cleaned: String = message.replace(['\r', '\n'], " ").trim().chars().take(500).collect();
        let mut body = serde_json::json!({
            "accountId": account_id,
            "requestId": request_id,
            "message": cleaned,
        });
        if let Some(s) = seed {
            body["seed"] = serde_json::to_value(s).unwrap_or_default();
        }
        if !exclude.is_empty() {
            let cut: Vec<&String> = exclude.iter().take(200).collect();
            body["exclude"] = serde_json::to_value(cut).unwrap_or_default();
        }
        self.send(Method::POST, "/dj", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn get_dj(&self, id: &str) -> ApiResult<AiCollection> {
        self.get(&format!("/dj/{}", segment(id))).await
    }

    pub async fn next_dj(&self, id: &str, account_id: &str, batch: i32, exclude: &[String]) -> ApiResult<()> {
        let cut: Vec<&String> = exclude.iter().take(500).collect();
        let body = serde_json::json!({
            "accountId": account_id,
            "batch": batch,
            "exclude": cut,
        });
        self.write(Method::POST, &format!("/dj/{}/next", segment(id)), Some(body)).await
    }

    pub async fn edit_dj(
        &self,
        account_id: &str,
        request_id: &str,
        prompt: &str,
        tracks: &[Track],
    ) -> ApiResult<AiCollection> {
        let cleaned: String = prompt.replace(['\r', '\n'], " ").trim().chars().take(300).collect();
        let slice: &[Track] = &tracks[..tracks.len().min(150)];
        let body = serde_json::json!({
            "accountId": account_id,
            "requestId": request_id,
            "prompt": cleaned,
            "tracks": slice,
        });
        self.send(Method::POST, "/dj/edit", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn start_spotify_import(&self, url: &str, account_id: &str) -> ApiResult<SpotifyImportJob> {
        let body = serde_json::json!({ "url": url.trim(), "accountId": account_id });
        self.send(Method::POST, "/catalog/spotify-imports", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn get_spotify_import(&self, id: &str) -> ApiResult<SpotifyImportJob> {
        self.get(&format!("/catalog/spotify-imports/{}", segment(id))).await
    }

    pub async fn create_playlist_from_import(
        &self,
        name: &str,
        tracks: &[Track],
        account_id: &str,
        request_id: &str,
    ) -> ApiResult<UserPlaylistReply> {
        let body = serde_json::json!({
            "name": name,
            "tracks": tracks,
            "accountId": account_id,
            "requestId": request_id,
        });
        self.send(Method::POST, "/library/playlists", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn pairing_inspect(&self, code: &str) -> ApiResult<PairingInspectReply> {
        let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let body = serde_json::json!({ "code": clean });
        self.send(Method::POST, "/auth/pairing/inspect", Some(body))
            .await?
            .json()
            .await
            .map_err(ApiError::network)
    }

    pub async fn pairing_approve(&self, code: &str) -> ApiResult<()> {
        let clean: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let body = serde_json::json!({ "code": clean });
        self.write(Method::POST, "/auth/pairing/approve", Some(body)).await
    }

    // ---- Biblioteca

    /// `None` significa 304: conservar el espejo actual.
    pub async fn library(&self, known: Option<(i64, Option<String>)>) -> ApiResult<Option<Library>> {
        let mut path = "/library".to_string();
        if let Some((rev, catalog)) = known {
            path.push_str(&format!("?rev={rev}"));
            if let Some(c) = catalog {
                let c: String = url::form_urlencoded::byte_serialize(c.as_bytes()).collect();
                path.push_str(&format!("&catalogRev={c}"));
            }
        }
        let resp = self.send(Method::GET, &path, None).await?;
        if resp.status() == StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        resp.json().await.map(Some).map_err(ApiError::network)
    }

    pub async fn set_favorite(&self, track: &Track, on: bool) -> ApiResult<()> {
        let path = format!("/library/favorites/{}", segment(&track.id));
        if on {
            self.write(Method::PUT, &path, Some(serde_json::json!({ "track": track }))).await
        } else {
            self.write(Method::DELETE, &path, None).await
        }
    }

    pub async fn set_following(&self, artist: &Artist, on: bool) -> ApiResult<()> {
        let path = format!("/following/{}", segment(&artist.id));
        if on {
            let mut body = serde_json::json!({ "name": artist.name });
            if let Some(img) = artist.image_url.as_deref().filter(|u| u.starts_with("https://")) {
                body["imageUrl"] = img.into();
            }
            self.write(Method::PUT, &path, Some(body)).await
        } else {
            self.write(Method::DELETE, &path, None).await
        }
    }

    pub async fn set_album_saved(&self, id: &str, on: bool) -> ApiResult<()> {
        let path = format!("/library/saved-albums/{}", segment(id));
        let (m, b) = if on { (Method::PUT, Some(serde_json::json!({}))) } else { (Method::DELETE, None) };
        self.write(m, &path, b).await
    }

    pub async fn set_playlist_saved(&self, id: &str, on: bool) -> ApiResult<()> {
        let path = format!("/library/saved-playlists/{}", segment(id));
        let (m, b) = if on { (Method::PUT, Some(serde_json::json!({}))) } else { (Method::DELETE, None) };
        self.write(m, &path, b).await
    }

    pub async fn user_playlist(&self, id: &str) -> ApiResult<UserPlaylistReply> {
        self.get(&format!("/library/playlists/{}", segment(id))).await
    }

    pub async fn create_playlist(&self, name: &str, tracks: &[Track]) -> ApiResult<UserPlaylistReply> {
        self.send(
            Method::POST,
            "/library/playlists",
            Some(serde_json::json!({ "name": name, "tracks": tracks })),
        )
        .await?
        .json()
        .await
        .map_err(ApiError::network)
    }

    pub async fn rename_playlist(&self, id: &str, name: &str) -> ApiResult<()> {
        let path = format!("/library/playlists/{}", segment(id));
        self.write(Method::PATCH, &path, Some(serde_json::json!({ "name": name }))).await
    }

    pub async fn delete_playlist(&self, id: &str) -> ApiResult<()> {
        self.write(Method::DELETE, &format!("/library/playlists/{}", segment(id)), None).await
    }

    pub async fn add_to_playlist(&self, id: &str, tracks: &[Track]) -> ApiResult<AddTracksReply> {
        let path = format!("/library/playlists/{}/tracks", segment(id));
        let resp = self.send(Method::POST, &path, Some(serde_json::json!({ "tracks": tracks }))).await?;
        if resp.status() == StatusCode::NO_CONTENT {
            return Ok(AddTracksReply { rev: None, added: Some(tracks.len() as u64) });
        }
        Ok(resp.json().await.unwrap_or(AddTracksReply { rev: None, added: Some(tracks.len() as u64) }))
    }

    pub async fn remove_from_playlist(&self, id: &str, track: &str) -> ApiResult<()> {
        let path = format!("/library/playlists/{}/tracks/{}", segment(id), segment(track));
        self.write(Method::DELETE, &path, None).await
    }

    pub async fn reorder_playlist(&self, id: &str, track_ids: &[String], expected_rev: i64) -> ApiResult<()> {
        let path = format!("/library/playlists/{}/order", segment(id));
        let body = serde_json::json!({ "trackIds": track_ids, "expectedRev": expected_rev });
        self.write(Method::PUT, &path, Some(body)).await
    }

    /// Descarga a `dest` sin límite total de tiempo: la conversión del servidor puede tardar.
    /// El Bearer solo va a la URL indicada, que siempre sale de `audio_url`.
    pub async fn download(&self, url: &str, dest: &std::path::Path, progress: &DownloadProgress) -> ApiResult<AudioHeaders> {
        use tokio::io::AsyncWriteExt;
        use std::sync::atomic::Ordering::Relaxed;
        if !url.starts_with(&self.url("/audio/")) {
            return Err(ApiError::local("Origen de descarga no permitido."));
        }
        let client = reqwest::Client::builder()
            .user_agent(concat!("DuoMusicDesktop/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(315))
            .redirect(redirect::Policy::none())
            .build()
            .map_err(ApiError::network)?;
        let validator = dest.with_extension("validator");
        let offset = tokio::fs::metadata(dest).await.map(|s| s.len()).unwrap_or_default();
        let etag = tokio::fs::read_to_string(&validator).await.unwrap_or_default();
        let resume = offset > 0 && etag.starts_with('"') && etag.ends_with('"') && etag.len() <= 256;
        let mut req = client.get(url).header("Authorization", self.bearer());
        if resume {
            req = req.header("Range", format!("bytes={offset}-")).header("If-Range", &etag);
        }
        let mut resp = req.send().await.map_err(ApiError::network)?;
        if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE && resume {
            let _ = tokio::fs::remove_file(&validator).await;
            resp = client.get(url).header("Authorization", self.bearer()).send().await.map_err(ApiError::network)?;
        }
        if !resp.status().is_success() {
            return Err(decode_error(resp).await);
        }
        let h = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::trim).map(String::from);
        let spatial = h("x-amazon-spatial")
            .or_else(|| h("x-audio-spatial"))
            .is_some_and(|v| !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false"));
        let headers = AudioHeaders {
            codec: h("x-audio-codec").or_else(|| h("x-amazon-codec")),
            bitrate: h("x-audio-bitrate").or_else(|| h("x-amazon-bitrate")).and_then(|v| v.parse().ok()),
            sample_rate: h("x-audio-sample-rate").and_then(|v| v.parse().ok()),
            duration: h("x-audio-duration").and_then(|v| v.parse().ok()),
            content_type: h("content-type"),
            spatial,
        };
        let mime = headers.content_type.as_deref().unwrap_or("").split(';').next().unwrap_or("").trim();
        if !mime.starts_with("audio/") && !matches!(mime, "application/ogg" | "video/mp4") {
            return Err(ApiError::local("No se recibió un archivo de audio."));
        }
        let append = resp.status() == StatusCode::PARTIAL_CONTENT;
        let tag = h("etag");
        let expected = if append {
            let range = h("content-range").unwrap_or_default();
            let len = range.split_once('/').and_then(|(_, n)| n.parse::<u64>().ok()).unwrap_or_default();
            if !resume || len <= offset || range != format!("bytes {offset}-{}/{len}", len-1) || tag.as_ref() != Some(&etag) {
                let _ = tokio::fs::remove_file(&validator).await;
                return Err(ApiError::network("El servidor cambió la versión del archivo."));
            }
            Some(len)
        } else if resp.status() == StatusCode::OK {
            resp.content_length()
        } else {
            return Err(ApiError::network("Respuesta de descarga no válida."));
        };
        let mut file = tokio::fs::OpenOptions::new().create(true).write(true)
            .append(append).truncate(!append).open(dest).await.map_err(ApiError::local)?;
        if !append {
            tokio::fs::write(&validator,tag.as_deref().unwrap_or("")).await.map_err(ApiError::local)?;
        }
        let mut written = if append { offset } else { 0 };
        progress.expected.store(expected.unwrap_or_default(), Relaxed);
        progress.received.store(written, Relaxed);
        while let Some(chunk) = resp.chunk().await.map_err(ApiError::network)? {
            file.write_all(&chunk).await.map_err(ApiError::local)?;
            written += chunk.len() as u64;
            progress.received.store(written, Relaxed);
        }
        file.flush().await.map_err(ApiError::local)?;
        if written == 0 || expected.is_some_and(|e| e != written) {
            return Err(ApiError::network("descarga incompleta"));
        }
        file.sync_data().await.map_err(ApiError::local)?;
        let _ = tokio::fs::remove_file(&validator).await;
        Ok(headers)
    }

    /// URL de audio. `original` pide el archivo tal cual (y `layout=2` para fMP4 indexado
    /// en servidores DuoMusic Core); las calidades numéricas piden fMP4 convertido con índice.
    /// Si `spatial` está activo, añade `spatial=1` (Dolby Atmos cuando el servidor lo ofrece).
    pub fn audio_url(&self, track_id: &str, quality: &str, spatial: bool) -> String {
        let base = self.url(&format!("/audio/{}", segment(track_id)));
        let mut url = if quality == "original" || !self.transcode {
            format!("{base}?quality=original&format=original&layout=2")
        } else {
            format!("{base}?quality={quality}&layout=2")
        };
        if spatial && !self.standalone {
            url.push_str("&spatial=1");
        }
        url
    }
}

/// Divide nombres compuestos de artista («A, B», «A & B», «A feat. B»…).
pub fn split_artist_names(raw: &str) -> Vec<String> {
    let cleaned = raw.replace(['(', ')', '[', ']'], " ");
    let mut parts = vec![cleaned];
    for sep in [",", "&", "+", " feat. ", " feat ", " ft. ", " ft ", " featuring ", " x ", " y ", " con ", " with "] {
        let mut next = Vec::new();
        for p in parts {
            let lower = p.to_ascii_lowercase();
            let mut start = 0;
            while let Some(pos) = lower[start..].find(sep) {
                let idx = start + pos;
                let piece = p[start..idx].trim();
                if !piece.is_empty() {
                    next.push(piece.to_string());
                }
                start = idx + sep.len();
            }
            let tail = p[start..].trim();
            if !tail.is_empty() {
                next.push(tail.to_string());
            }
        }
        parts = next;
    }
    parts
}

/// Oculta estanterías vacías o con exactamente los mismos elementos que una anterior.
fn dedupe_shelves(shelves: Vec<Shelf>) -> Vec<Shelf> {
    let mut seen: Vec<Vec<String>> = Vec::new();
    let mut out = Vec::new();
    for s in shelves {
        if s.items.is_empty() {
            continue;
        }
        let mut key: Vec<String> = s.items.iter().map(|i| i.id().to_string()).collect();
        key.sort();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(s);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_completo_en_un_segmento() {
        assert_eq!(segment("local:t_ab-1.c"), "local%3At_ab-1.c");
        assert_eq!(segment("a/b c"), "a%2Fb%20c");
        assert_eq!(segment("ñ"), "%C3%B1");
    }

    #[test]
    fn limita_modulo_a_colecciones_y_respeta_audio_original() {
        let mut api = Api::new("https://a.test", "t");
        api.source = "vinilos".into();
        api.transcode = false;
        api.standalone = true;
        assert!(api.url("/catalog/search?q=abc").ends_with("?q=abc&source=vinilos"));
        assert!(api.url("/catalog/daily").ends_with("?source=vinilos"));
        assert!(api.url("/catalog/albums/local%3Aa").ends_with("albums/local%3Aa"));
        assert!(api.url("/library").ends_with("/library"));
        let audio=api.audio_url("local:a","192",true);
        assert!(audio.contains("format=original") && !audio.contains("spatial"));
    }

    #[test]
    fn normaliza_origenes() {
        let ok = |i: &str| normalize_origin(i).unwrap();
        assert_eq!(ok("musica.example.org"), "https://musica.example.org");
        assert_eq!(ok(" https://musica.example.org/ "), "https://musica.example.org");
        assert_eq!(ok("https://musica.example.org/api/v1"), "https://musica.example.org");
        assert_eq!(ok("http://192.168.1.4:3000"), "http://192.168.1.4:3000");
        assert_eq!(ok("HTTPS://Musica.Example.org:8443"), "https://musica.example.org:8443");
        assert_eq!(ok("http://[::1]:3000"), "http://[::1]:3000");
    }

    #[test]
    fn rechaza_origenes_invalidos() {
        for i in ["", "   ", "ftp://x.org", "https://u:p@x.org", "https://x.org/musica", "http://"] {
            assert!(normalize_origin(i).is_err(), "{i}");
        }
    }

    #[test]
    fn quita_estanterias_vacias_y_repetidas() {
        let item = |id: &str| Item::Playlist(Playlist { id: id.into(), ..Default::default() });
        let s = |t: &str, ids: &[&str]| Shelf { title: t.into(), items: ids.iter().map(|i| item(i)).collect() };
        let out = dedupe_shelves(vec![s("A", &["1", "2"]), s("B", &["2", "1"]), s("C", &[]), s("D", &["3"])]);
        assert_eq!(out.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["A", "D"]);
    }

    #[test]
    fn solo_401_invalida_la_sesion() {
        let e = |status| ApiError { status, code: String::new(), message: String::new() };
        assert!(e(Some(401)).is_unauthorized());
        for s in [None, Some(429), Some(500), Some(502), Some(503)] {
            assert!(!e(s).is_unauthorized());
        }
    }

    #[test]
    fn el_debug_no_filtra_el_token() {
        assert!(!format!("{:?}", Api::new("https://x.org", "secreto")).contains("secreto"));
    }
}
