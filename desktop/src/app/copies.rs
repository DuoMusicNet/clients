//! Explicit, profile-bound offline playlist subscriptions.
//! Removing a song from a playlist never deletes a user's own downloads.
use super::{App, Message, PageData, Route, Task, Track, store};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct SavedList {
    pub title: String,
    pub ids: Vec<String>,
}
#[derive(Debug, Clone)]
pub enum Action {
    Toggle(String),
    Play(String),
    Refresh,
    Loaded {
        generation: u64,
        revision: u64,
        manual: bool,
        rows: Vec<(String, String, Vec<Track>)>,
    },
}
impl App {
    fn pin_list(
        &mut self,
        key: String,
        title: String,
        tracks: Vec<Track>,
        manual: bool,
    ) -> Vec<Track> {
        let mut added = Vec::new();
        let mut ids = Vec::new();
        let before: HashSet<_> = self
            .offline_index
            .lists
            .get(&key)
            .map(|l| l.ids.iter().map(String::as_str).collect())
            .unwrap_or_default();
        for t in tracks {
            if !self.sources.downloadable(&t.id) {
                continue;
            }
            ids.push(t.id.clone());
            if (manual || !before.contains(t.id.as_str()))
                && self.offline_index.get(&t.id).is_none()
            {
                added.push(t)
            }
        }
        self.offline_index
            .lists
            .insert(key, SavedList { title, ids });
        added
    }
    pub(super) fn refresh_copies(&mut self, manual: bool) -> Task<Message> {
        if self.offline.is_some()
            || !self.can_download
            || self.offline_index.lists.is_empty()
            || self.sources.items.is_empty()
        {
            return Task::none();
        }
        let Some(api) = self.api() else {
            return Task::none();
        };
        self.list_revision = self.list_revision.wrapping_add(1);
        let revision = self.list_revision;
        let generation = self.generation;
        let ids = self.offline_index.lists.keys().cloned().collect::<Vec<_>>();
        let liked = self.library.favorites.clone();
        Task::perform(
            async move {
                let mut rows = Vec::new();
                for id in ids {
                    if id == "liked" {
                        let favorites = if manual {
                            match api.library(None).await {
                                Ok(Some(doc)) => doc.favorites,
                                _ => continue,
                            }
                        } else {
                            liked.clone()
                        };
                        rows.push((
                            id,
                            "Canciones que te gustan".to_string(),
                            favorites.into_iter().map(|s| s.track).collect(),
                        ));
                    } else if let Ok(reply) = api.user_playlist(&id).await {
                        let p = reply.playlist;
                        if p.id == id {
                            rows.push((id, p.name, p.tracks.into_iter().map(|s| s.track).collect()))
                        }
                    }
                }
                rows
            },
            move |rows| {
                Message::Copies(Action::Loaded {
                    generation,
                    revision,
                    manual,
                    rows,
                })
            },
        )
    }
    pub(super) fn copy_action(&mut self, action: Action) -> Task<Message> {
        if self.session.is_none() || !self.can_download {
            return Task::none();
        }
        match action {
            Action::Refresh => self.refresh_copies(true),
            Action::Toggle(key) => {
                self.list_revision = self.list_revision.wrapping_add(1);
                if self.offline_index.lists.remove(&key).is_some() {
                    store::save_offline(&self.settings.profile_key, &self.offline_index);
                    return self.toast("Se ha detenido la sincronización. Conservas las descargas.");
                }
                let title = if key == "liked" && self.route == Route::Favorites {
                    "Canciones que te gustan".to_string()
                } else if matches!(&self.route, Route::UserPlaylist(id) if *id==key)
                    && let Some(PageData::UserPlaylist(list, _)) = self.pages.get(&self.route)
                {
                    list.name.clone()
                } else {
                    return Task::none();
                };
                let tracks = self.page_tracks();
                let more = self.pin_list(key, title, tracks, true);
                store::save_offline(&self.settings.profile_key, &self.offline_index);
                if more.is_empty() {
                    self.toast("Playlist sincronizada.")
                } else {
                    self.enqueue_downloads(more)
                }
            }
            Action::Play(key) => {
                let Some(group) = self.offline_index.lists.get(&key) else {
                    return Task::none();
                };
                let tracks = group
                    .ids
                    .iter()
                    .filter_map(|id| self.offline_index.get(id).map(|row| row.track.clone()))
                    .collect();
                self.set_queue_and_play(tracks, 0)
            }
            Action::Loaded {
                generation,
                revision,
                manual,
                rows,
            } => {
                if generation != self.generation || revision != self.list_revision {
                    return Task::none();
                }
                let mut more = Vec::new();
                let missing = rows.len() < self.offline_index.lists.len();
                for (id, title, tracks) in rows {
                    if self.offline_index.lists.contains_key(&id) {
                        more.extend(self.pin_list(id, title, tracks, manual))
                    }
                }
                store::save_offline(&self.settings.profile_key, &self.offline_index);
                if !more.is_empty() {
                    self.enqueue_downloads(more)
                } else if manual && missing {
                    self.toast("Algunas listas no respondieron. Conservas la última copia.")
                } else if manual {
                    self.toast("Playlists al día.")
                } else {
                    Task::none()
                }
            }
        }
    }
}
