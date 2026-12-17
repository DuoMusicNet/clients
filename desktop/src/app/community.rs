//! Native account views. The directory receives only deliberately published
//! references. Playback is always resolved by the active node session.
use super::{App, Message, Route};
use crate::{
    api::Api,
    directory::Account,
    model::{Access, Track},
};
use iced::Task;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum Page {
    #[default]
    Lists,
    People,
    Artists,
    Feed,
    Inbox,
    Profile(String),
    Detail(String),
    Publish(String, String),
}

#[derive(Default)]
pub struct State {
    pub page: Page,
    pub search: String,
    pub term: String,
    pub home: Value,
    pub data: Value,
    pub ready: Vec<Track>,
    pub busy: bool,
    pub error: Option<String>,
    pub serial: u64,
}

impl State {
    pub fn reset(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Default::default()
        };
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Open(Page),
    Refresh,
    Edit(String),
    Search,
    Write(&'static str, Value),
    Resolve(bool),
    Play(usize),
    Publish(bool),
    Send(String),
    Finished(u64, u64, Arc<Result<Outcome, String>>),
}

#[derive(Debug, Clone)]
pub enum Outcome {
    Read(Value, Value),
    Resolved(Vec<Track>),
    Changed(Option<Page>),
}

fn visible(data: &Value, key: &str) -> Vec<Value> {
    data[key].as_array().cloned().unwrap_or_default()
}
async fn load(account: Account, page: Page, term: String) -> Result<Outcome, String> {
    let home = account
        .community("home", None, None)
        .await
        .map_err(|e| e.message())?;
    let (path, param) = match &page {
        Page::Lists => ("playlists", Some(("q", term.as_str()))),
        Page::People => ("people", Some(("q", term.as_str()))),
        Page::Artists => ("artists", Some(("q", term.as_str()))),
        Page::Feed if home["profile"].is_object() => ("feed", None),
        Page::Inbox => ("notices", None),
        Page::Profile(key) => ("profile", Some(("id", key.as_str()))),
        Page::Detail(key) => ("playlists", Some(("id", key.as_str()))),
        _ => return Ok(Outcome::Read(home, Value::Null)),
    };
    let mut data = account
        .community(path, param, None)
        .await
        .map_err(|e| e.message())?;
    if term.is_empty() && matches!(page, Page::Lists | Page::People | Page::Artists) {
        let mut rows = match page {
            Page::Lists => visible(&home, "lists"),
            Page::Artists => visible(&home, "artists"),
            _ => [visible(&home, "friends"), visible(&home, "following")].concat(),
        };
        rows.extend(visible(&data, "items"));
        let mut seen = HashSet::new();
        rows.retain(|v| {
            v["id"]
                .as_str()
                .is_some_and(|id| seen.insert(id.to_owned()))
        });
        data["items"] = Value::Array(rows);
    }
    Ok(Outcome::Read(home, data))
}

fn reference(track: &Track) -> Value {
    json!({"artist":track.artist_line(),"title":track.title,"duration":track.duration_secs(),
        "album":track.album.as_deref().unwrap_or_default(),"explicit":track.explicit,
        "isrc":track.isrc,"recordingId":track.recording_id,"artistMbid":track.artist_mbid,"releaseId":track.release_id})
}
fn restrict(raw: &Value) -> Value {
    let mut out = json!({});
    for k in [
        "title",
        "artist",
        "duration",
        "album",
        "explicit",
        "isrc",
        "recordingId",
        "releaseId",
        "artistMbid",
        "genre",
        "year",
        "edition",
    ] {
        if raw[k].is_boolean() || raw[k].is_number() || raw[k].is_string() {
            out[k] = raw[k].clone();
        }
    }
    out
}
fn checked(row: &Value, access: &Access) -> Option<Track> {
    if !matches!(row["state"].as_str(), Some("exact" | "likely")) {
        return None;
    }
    let best = row["choices"].as_array()?.first()?;
    if best["score"].as_u64()? < 90 {
        return None;
    }
    let mut track: Track = serde_json::from_value(best["track"].clone()).ok()?;
    let (source, key) = track.id.split_once(':')?;
    if source.is_empty()
        || source.len() > 32
        || key.is_empty()
        || key.len() > 120
        || !source
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        || !key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        || access
            .sources
            .as_ref()
            .is_some_and(|s| !s.iter().any(|id| id == source))
        || access.clean_only == Some(true) && track.explicit
    {
        return None;
    }
    for alternate in row["choices"]
        .as_array()?
        .iter()
        .skip(1)
        .filter(|v| v["score"] == best["score"])
    {
        for k in ["isrc", "recordingId"] {
            let (a, b) = (&best["track"][k], &alternate["track"][k]);
            if a.is_string() && b.is_string() && a != b {
                return None;
            }
        }
    }
    track.cover_url_hi = None;
    Some(track)
}
async fn resolve(
    api: Api,
    access: Access,
    items: Vec<Value>,
    modules: bool,
) -> Result<Outcome, String> {
    if items.is_empty() || items.len() > 1000 {
        return Err("La playlist está vacía o es demasiado larga.".into());
    }
    let mut ready = Vec::new();
    for batch in items.chunks(if modules { 16 } else { 80 }) {
        let refs = batch.iter().map(restrict).collect::<Vec<_>>();
        let response = api.match_community(&refs, modules).await.map_err(
            |_| "No se pudo buscar en este servidor. Comprueba si hay una actualización.",
        )?;
        let rows = response["matches"]
            .as_array()
            .filter(|v| v.len() == batch.len())
            .ok_or("Respuesta incompleta del servidor.")?;
        for (i, row) in rows.iter().enumerate() {
            if row["index"] != i {
                return Err("El servidor alteró el orden de las canciones.".into());
            }
            if let Some(t) = checked(row, &access) {
                ready.push(t);
            }
        }
    }
    if ready.is_empty() {
        return Err("No se encontraron coincidencias seguras. Prueba con los complementos o revisa las ediciones en la web.".into());
    }
    Ok(Outcome::Resolved(ready))
}

impl App {
    pub fn has_community(&self) -> bool {
        self.settings.online
            && self.session.is_some()
            && self
                .directory
                .account
                .as_ref()
                .is_some_and(|a| Some(&a.issuer) == self.settings.directory_origin.as_ref())
    }
    pub(super) fn update_community(&mut self, action: Action) -> Task<Message> {
        if self.route != Route::Community || !self.has_community() {
            self.community.reset();
            return Task::none();
        }
        let (Some(account), Some(api)) = (self.directory.account.clone(), self.api()) else {
            return Task::none();
        };
        let generation = self.generation;
        let s = &mut self.community;
        if let Action::Finished(g, t, ref result) = action {
            if generation != g || t != s.serial {
                return Task::none();
            }
            s.busy = false;
            match result.as_ref() {
                Ok(Outcome::Read(home, data)) => {
                    if s.data["revision"] != data["revision"] || s.data["id"] != data["id"] {
                        s.ready.clear();
                    }
                    s.home = home.clone();
                    s.data = data.clone();
                }
                Ok(Outcome::Resolved(items)) => s.ready = items.clone(),
                Ok(Outcome::Changed(next)) => {
                    if let Some(page) = next {
                        return self.update_community(Action::Open(page.clone()));
                    }
                    return self.update_community(Action::Refresh);
                }
                Err(message) => {
                    if let Page::Detail(_) | Page::Profile(_) = s.page {
                        s.data = Value::Null;
                        s.ready.clear();
                    }
                    s.error = Some(message.clone())
                }
            }
            return Task::none();
        }
        if let Action::Edit(text) = action {
            s.search = text.chars().take(64).collect();
            return Task::none();
        }
        if let Action::Play(index) = action {
            if s.busy || index >= s.ready.len() {
                return Task::none();
            }
            return self.set_queue_and_play(self.community.ready.clone(), index);
        }
        if s.busy && !matches!(action, Action::Open(_) | Action::Refresh) {
            return Task::none();
        }
        if let Action::Open(page) = &action {
            s.search.clear();
            s.term.clear();
            s.data = Value::Null;
            s.ready.clear();
            s.page = page.clone();
        }
        if matches!(action, Action::Search) {
            s.term = s.search.trim().to_owned();
            s.data = Value::Null;
        }
        s.busy = true;
        s.error = None;
        s.serial = s.serial.wrapping_add(1);
        let serial = s.serial;
        let page = s.page.clone();
        let term = s.term.clone();
        let access = self.settings.access.clone();
        let refs = if matches!(action, Action::Resolve(_)) {
            visible(&s.data, "tracks")
        } else {
            vec![]
        };
        let now = self.queue.current().cloned();
        let favorites = if matches!(page,Page::Publish(ref id,_) if id=="liked") {
            self.library
                .favorites
                .iter()
                .map(|f| reference(&f.track))
                .collect::<Vec<_>>()
        } else {
            vec![]
        };
        Task::perform(
            async move {
                let (path, body, next) = match action {
                    Action::Open(_) | Action::Refresh | Action::Search => {
                        return load(account, page, term).await;
                    }
                    Action::Resolve(modules) => return resolve(api, access, refs, modules).await,
                    Action::Write(resource, body) => (resource, body, None),
                    Action::Send(target) => {
                        let song = now
                            .as_ref()
                            .map(reference)
                            .ok_or("Elige una canción para compartir.")?;
                        (
                            "posts",
                            json!({"action":"song","song":song,"target":target}),
                            Some(Page::Feed),
                        )
                    }
                    Action::Publish(public) => {
                        let Page::Publish(key, title) = page else {
                            return Err("Elige una playlist personal.".into());
                        };
                        let tracks = if key == "liked" {
                            favorites
                        } else {
                            api.user_playlist(&key)
                                .await
                                .map_err(|_| "No se pudo leer la playlist.")?
                                .playlist
                                .tracks
                                .iter()
                                .map(|f| reference(&f.track))
                                .collect()
                        };
                        if tracks.is_empty() || tracks.len() > 1000 {
                            return Err("Elige entre 1 y 1000 canciones.".into());
                        }
                        (
                            "playlists",
                            json!({"action":"create","title":title.chars().take(85).collect::<String>(),"tracks":tracks,
                            "visibility":if public{"public"}else{"private"}}),
                            Some(Page::Lists),
                        )
                    }
                    _ => return Err("Acción desconocida.".into()),
                };
                account
                    .community(path, None, Some(body))
                    .await
                    .map_err(|err| err.message())?;
                Ok(Outcome::Changed(next))
            },
            move |response| {
                Message::Community(Action::Finished(generation, serial, Arc::new(response)))
            },
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restricts_metadata_and_requires_a_reliable_match() {
        let src = Track {
            id: "private:one".into(),
            title: "Bruma".into(),
            cover_url: Some("https://private.test".into()),
            ..Default::default()
        };
        assert!(!reference(&src).to_string().contains("private"));
        assert!(
            !restrict(&json!({"id":"private","title":"Noche","provider":"private"}))
                .to_string()
                .contains("private")
        );
        let row = json!({"state":"exact","choices":[{"track":src,"score":100}]});
        assert!(checked(&row, &Access::default()).is_some());
        assert!(
            checked(
                &row,
                &Access {
                    sources: Some(vec!["other".into()]),
                    ..Default::default()
                }
            )
            .is_none()
        );
        let mut uncertain = row.clone();
        uncertain["state"] = json!("review");
        assert!(checked(&uncertain, &Access::default()).is_none());
    }
}
