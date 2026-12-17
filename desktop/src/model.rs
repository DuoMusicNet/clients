//! Modelos del contrato HTTP v1. Todos los ids son cadenas opacas `origen:id`
//! y las respuestas pueden añadir campos nuevos, así que aquí todo es tolerante.

use serde::{Deserialize, Deserializer, Serialize};

/// Acepta número o cadena numérica; cualquier otra cosa se trata como ausente.
fn lenient_i64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(match v {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ArtistRef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub isrc: Option<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub recording_id: Option<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub artist_mbid: Option<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub release_id: Option<String>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")]
    pub explicit: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default)]
    pub title: String,
    /// Segundos. Ausente o 0 significa «desconocida».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artists: Option<Vec<ArtistRef>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover_url_hi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "lenient_i64")]
    pub track: Option<i64>,
}

impl Track {
    pub fn duration_secs(&self) -> f64 {
        self.duration.filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0)
    }

    pub fn artist_line(&self) -> String {
        if let Some(a) = self.artist.as_deref().filter(|a| !a.is_empty()) {
            return a.to_string();
        }
        self.artists
            .as_ref()
            .map(|v| v.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "))
            .unwrap_or_default()
    }

    pub fn artist_target(&self) -> Option<String> {
        self.artist_id
            .clone()
            .or_else(|| self.artists.as_ref()?.iter().find_map(|a| a.id.clone()))
            .filter(|id| !id.is_empty())
    }

    /// Lista deduplicada de artistas con id (para abrir selector en colaboraciones).
    pub fn artist_choices(&self) -> Vec<ArtistRef> {
        let mut out: Vec<ArtistRef> = Vec::new();
        if let Some(list) = &self.artists {
            for a in list {
                let name = a.name.trim();
                if name.is_empty() {
                    continue;
                }
                let dup = out.iter().any(|x| {
                    (x.id.is_some() && x.id == a.id) || x.name.eq_ignore_ascii_case(name)
                });
                if !dup {
                    out.push(ArtistRef { id: a.id.clone().filter(|s| !s.is_empty()), name: name.to_string() });
                }
            }
        }
        if out.is_empty() {
            let line = self.artist_line();
            if !line.is_empty() {
                out.push(ArtistRef { id: self.artist_id.clone().filter(|s| !s.is_empty()), name: line });
            }
        }
        out
    }

    pub fn cover(&self) -> Option<&str> {
        self.cover_url.as_deref().filter(|u| !u.is_empty())
    }

    pub fn cover_big(&self) -> Option<&str> {
        self.cover_url_hi.as_deref().filter(|u| !u.is_empty()).or_else(|| self.cover())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SavedTrack {
    pub track: Track,
    #[serde(default)]
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub year: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Artist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub banner_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Playlist {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub next_status: Option<String>,
    #[serde(default)]
    pub next_error: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub batch: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    #[serde(default)]
    pub artist: Artist,
    #[serde(default)]
    pub albums: Vec<Album>,
    #[serde(default)]
    pub singles: Vec<Album>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub playlists_status: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPlaylistsReply {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub retry_after: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct EditorialPage {
    pub shelves: Vec<Shelf>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddTracksReply {
    #[serde(default)]
    pub rev: Option<i64>,
    #[serde(default)]
    pub added: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    #[serde(default)]
    pub running: Option<bool>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

// ---- Personalización con IA, historial en servidor, radios, DJ Lua, Spotify y vinculación TV

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderInfo {
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub user_daily_limit: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonalizationStatus {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub retention_days: Option<u32>,
    #[serde(default)]
    pub provider: AiProviderInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListenEvent {
    pub event_id: String,
    pub device_id: String,
    pub track: Track,
    pub started_at: i64,
    pub listened_ms: u64,
    pub source: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyRecommendations {
    #[serde(default)]
    pub day: Option<String>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub history_ready: bool,
    #[serde(default)]
    pub qualified_listens: u32,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub provider: AiProviderInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCollection {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub track_count: usize,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub batch: i32,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub next_status: Option<String>,
    #[serde(default)]
    pub next_error: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub request: Option<String>,
}

impl AiCollection {
    pub fn to_playlist(&self) -> Playlist {
        Playlist {
            id: self.id.clone(),
            title: self.title.clone(),
            track_count: Some(self.tracks.len().max(self.track_count) as i64),
            cover_url: self.cover_url.clone().filter(|u| !u.is_empty()),
            tracks: self.tracks.clone(),
            kind: Some(self.kind.clone()),
            status: Some(self.status.clone()),
            next_status: self.next_status.clone(),
            next_error: self.next_error.clone(),
            message: self.message.clone(),
            batch: Some(self.batch as i64),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyImportJob {
    pub id: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub processed: usize,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub source_track_count: Option<usize>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub track_count: Option<usize>,
    #[serde(default)]
    pub unavailable_track_count: Option<usize>,
    #[serde(default)]
    pub duplicate_track_count: Option<usize>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInspectReply {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub expires_at: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SearchResults {
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub albums: Vec<Album>,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
}

/// Lista paginada del catálogo: `{items,total,limit,offset}`.
#[derive(Debug, Clone, Deserialize)]
pub struct Paged<T> {
    #[serde(default = "Vec::new")]
    pub items: Vec<T>,
    #[serde(default)]
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawShelf {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub items: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawFeatured {
    #[serde(default)]
    pub albums: Option<RawShelf>,
    #[serde(default)]
    pub artists: Option<RawShelf>,
    #[serde(default)]
    pub playlists: Option<RawShelf>,
    #[serde(default)]
    pub pools: Option<RawShelf>,
    #[serde(default)]
    pub discovery: Option<RawShelf>,
    #[serde(default)]
    pub followed: Option<RawShelf>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawShelves {
    #[serde(default)]
    pub shelves: Vec<RawShelf>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Elemento visitable de una estantería.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Album(Album),
    Artist(Artist),
    Playlist(Playlist),
}

impl Item {
    pub fn id(&self) -> &str {
        match self {
            Item::Album(a) => &a.id,
            Item::Artist(a) => &a.id,
            Item::Playlist(p) => &p.id,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shelf {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Copy)]
pub enum ShelfKind {
    Albums,
    Artists,
    Playlists,
    /// `followed` puede traer artistas o novedades (álbumes) según el servidor.
    Mixed,
}

impl Shelf {
    pub fn parse(raw: RawShelf, kind: ShelfKind, fallback: &str) -> Shelf {
        let items = raw.items.into_iter().filter_map(|v| parse_item(v, kind)).collect();
        Shelf {
            title: raw.title.filter(|t| !t.is_empty()).unwrap_or_else(|| fallback.to_string()),
            items,
        }
    }
}

fn parse_item(v: serde_json::Value, kind: ShelfKind) -> Option<Item> {
    match kind {
        ShelfKind::Albums => serde_json::from_value(v).ok().map(Item::Album),
        ShelfKind::Artists => serde_json::from_value(v).ok().map(Item::Artist),
        ShelfKind::Playlists => serde_json::from_value(v).ok().map(Item::Playlist),
        ShelfKind::Mixed => {
            if v.get("name").is_some() {
                serde_json::from_value(v).ok().map(Item::Artist)
            } else {
                serde_json::from_value(v).ok().map(Item::Album)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRow {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UserPlaylist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tracks: Vec<SavedTrack>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UserPlaylistReply {
    #[serde(default)]
    pub rev: i64,
    pub playlist: UserPlaylist,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FollowedArtist {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedPlaylist {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub track_count: Option<i64>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub available: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedAlbum {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub year: Option<i64>,
    #[serde(default, deserialize_with = "lenient_i64")]
    pub track_count: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    #[serde(default)]
    pub rev: i64,
    #[serde(default)]
    pub favorites: Vec<SavedTrack>,
    #[serde(default)]
    pub playlists: Vec<PlaylistRow>,
    #[serde(default)]
    pub following: Vec<FollowedArtist>,
    #[serde(default)]
    pub saved_playlists: Vec<SavedPlaylist>,
    #[serde(default)]
    pub saved_albums: Vec<SavedAlbum>,
    #[serde(default)]
    pub catalog_rev: Option<String>,
}

impl Library {
    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorites.iter().any(|s| s.track.id == id)
    }
    pub fn is_following(&self, id: &str) -> bool {
        self.following.iter().any(|a| a.id == id)
    }
    pub fn album_saved(&self, id: &str) -> bool {
        self.saved_albums.iter().any(|a| a.id == id)
    }
    pub fn playlist_saved(&self, id: &str) -> bool {
        self.saved_playlists.iter().any(|p| p.id == id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct User {
    pub id: String,
    pub username: String,
    #[serde(default)]
    pub role: String,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    #[serde(default)]
    pub queue_scope: Option<String>,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub token: Option<String>,
}

impl std::fmt::Debug for SessionInfo {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("SessionInfo").field("method", &self.method).field("expires_at", &self.expires_at).finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    #[serde(rename="cleanOnly",default,skip_serializing_if="Option::is_none")]
    pub clean_only: Option<bool>,
    pub connect: Option<bool>,
    pub transcode: Option<bool>,
    pub download: Option<bool>,
    pub sources: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthReply {
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub access: Access,
    pub user: User,
    pub session: SessionInfo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    #[serde(default)]
    pub server_side_audio: bool,
    #[serde(default)]
    pub playback_resume: bool,
    #[serde(default)]
    pub relayed: bool,
    #[serde(default)]
    pub live_sources: bool,
    #[serde(default)]
    pub downloads: bool,
    #[serde(default)]
    pub prefer_direct: bool,
    #[serde(default)]
    pub private_artwork: bool,
    pub history: Option<bool>,
    pub personalization: Option<bool>,
    pub pairing: Option<bool>,
    pub spotify_imports: Option<bool>,
    /// El servidor sirve una biblioteca de archivos propia.
    #[serde(default)]
    pub local_files: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    #[serde(default)]
    pub server_id: String,
    pub accounts: Option<LinkedDirectory>,
    pub server_name: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub api_version: Option<i64>,
    #[serde(default)]
    pub capabilities: Capabilities,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LinkedDirectory {
    pub origin: String,
    pub linked: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    pub available: bool,
    pub capabilities: Option<SourceCapabilities>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SourceCapabilities {
    pub download: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceList {
    pub revision: Option<String>,
    pub default_source: Option<String>,
    pub items: std::collections::BTreeMap<String, Source>,
}
impl SourceList {
    /// Old native servers only offered their local files. HTTP modules must
    /// explicitly opt in for each new export, even in a mixed playlist.
    pub fn downloadable(&self, id: &str) -> bool {
        let Some((source, _)) = id.split_once(':') else { return false };
        match self.items.get(source) {
            Some(item) => item.available &&
                item.capabilities.as_ref().and_then(|c| c.download).unwrap_or(source == "local"),
            None => self.items.is_empty() && source == "local",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_descargas_respetan_el_manifiesto_de_cada_fuente() {
        let sources: SourceList = serde_json::from_str(r#"{"items":{
            "local":{"id":"local","name":"Local","available":true},
            "casa":{"id":"casa","name":"Casa","available":true,"capabilities":{"download":true}},
            "radio":{"id":"radio","name":"Radio","available":true,"capabilities":{}},
            "down":{"id":"down","name":"Down","available":false,"capabilities":{"download":true}}
        }}"#).unwrap();
        assert!(sources.downloadable("local:track") && sources.downloadable("casa:track"));
        for id in ["radio:track", "down:track", "removed:track", "bad"] {
            assert!(!sources.downloadable(id));
        }
    }

    #[test]
    fn track_tolera_ausencias_y_campos_nuevos() {
        let t: Track = serde_json::from_str(
            r#"{"id":"local:t_1","title":"A","desconocido":{"x":1},"track":"3"}"#,
        )
        .unwrap();
        assert_eq!(t.duration_secs(), 0.0);
        assert_eq!(t.track, Some(3));
        assert_eq!(t.artist_line(), "");
    }

    #[test]
    fn artista_sale_de_artists_si_falta_artist() {
        let t: Track = serde_json::from_str(
            r#"{"id":"x:1","title":"A","artists":[{"id":"x:r1","name":"Uno"},{"name":"Dos"}]}"#,
        )
        .unwrap();
        assert_eq!(t.artist_line(), "Uno, Dos");
        assert_eq!(t.artist_target().as_deref(), Some("x:r1"));
    }

    #[test]
    fn snapshot_no_serializa_ausentes() {
        let t = Track { id: "x:1".into(), title: "A".into(), ..Default::default() };
        assert_eq!(serde_json::to_string(&t).unwrap(), r#"{"id":"x:1","title":"A"}"#);
    }

    #[test]
    fn estanteria_mixta_distingue_artista_y_album() {
        let raw = RawShelf {
            title: None,
            items: vec![
                serde_json::json!({"id":"x:r","name":"Artista"}),
                serde_json::json!({"id":"x:a","title":"Álbum"}),
            ],
        };
        let s = Shelf::parse(raw, ShelfKind::Mixed, "Seguidos");
        assert_eq!(s.title, "Seguidos");
        assert!(matches!(s.items[0], Item::Artist(_)));
        assert!(matches!(s.items[1], Item::Album(_)));
    }

    #[test]
    fn biblioteca_vacia_con_opcionales_ausentes() {
        let l: Library = serde_json::from_str(r#"{"rev":4,"favorites":[],"playlists":[]}"#).unwrap();
        assert_eq!(l.rev, 4);
        assert!(l.saved_albums.is_empty());
    }

    #[test]
    fn coleccion_ia_y_spotify_import_se_decodifican() {
        let col: AiCollection = serde_json::from_str(
            r#"{"id":"ai:abc","kind":"dj","title":"Lua","tracks":[{"id":"amazon:B1","title":"Uno","duration":180}],"trackCount":1,"batch":0,"status":"ready","nextStatus":"queued","message":"Preparada"}"#,
        )
        .unwrap();
        assert_eq!(col.id, "ai:abc");
        assert_eq!(col.next_status.as_deref(), Some("queued"));
        let pl = col.to_playlist();
        assert_eq!(pl.tracks.len(), 1);
        assert_eq!(pl.kind.as_deref(), Some("dj"));

        let job: SpotifyImportJob = serde_json::from_str(
            r#"{"id":"u1","status":"ready","processed":2,"name":"Mi lista","tracks":[{"id":"amazon:B1","title":"Uno"}],"unavailableTrackCount":1}"#,
        )
        .unwrap();
        assert_eq!(job.tracks.len(), 1);
        assert_eq!(job.unavailable_track_count, Some(1));
    }
}
