//! Cola de reproducción: lógica pura, sin audio ni interfaz.
//!
//! `items` es siempre el orden **efectivo**, también con aleatorio, y puede
//! contener duplicados: por eso la canción actual es una posición y nunca una
//! búsqueda por id.

use crate::model::Track;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn cycle(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Queue {
    pub items: Vec<Track>,
    /// Orden sin barajar, para poder desactivar el aleatorio.
    original: Vec<Track>,
    pub index: Option<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
}

impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.index.and_then(|i| self.items.get(i))
    }

    /// Sustituye la cola y empieza en `start`. Con aleatorio, la elegida va primero.
    pub fn set(&mut self, tracks: Vec<Track>, start: usize) {
        let start = start.min(tracks.len().saturating_sub(1));
        self.original = tracks.clone();
        self.items = tracks;
        self.index = if self.items.is_empty() { None } else { Some(start) };
        if self.shuffle && !self.items.is_empty() {
            let chosen = self.items.remove(start);
            self.items.shuffle(&mut rand::rng());
            self.items.insert(0, chosen);
            self.index = Some(0);
        }
    }

    /// Canción que sonará al terminar la actual de forma natural.
    pub fn peek_auto_next(&self) -> Option<usize> {
        let i = self.index?;
        match self.repeat {
            Repeat::One => Some(i),
            _ => self.peek_next(),
        }
    }

    /// Siguiente al pulsar «siguiente»: aquí repetir-una no fija la canción.
    pub fn peek_next(&self) -> Option<usize> {
        let i = self.index?;
        if i + 1 < self.items.len() {
            Some(i + 1)
        } else if self.repeat == Repeat::All && !self.items.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    pub fn peek_previous(&self) -> Option<usize> {
        let i = self.index?;
        if i > 0 {
            Some(i - 1)
        } else if self.repeat == Repeat::All && !self.items.is_empty() {
            Some(self.items.len() - 1)
        } else {
            None
        }
    }

    pub fn jump(&mut self, i: usize) -> Option<&Track> {
        if i < self.items.len() {
            self.index = Some(i);
        }
        self.current()
    }

    pub fn play_next(&mut self, track: Track) {
        let at = self.index.map_or(self.items.len(), |i| i + 1);
        self.items.insert(at, track.clone());
        self.original.insert(at.min(self.original.len()), track);
        if self.index.is_none() {
            self.index = Some(0);
        }
    }

    pub fn append(&mut self, tracks: Vec<Track>) {
        self.original.extend(tracks.iter().cloned());
        self.items.extend(tracks);
        if self.index.is_none() && !self.items.is_empty() {
            self.index = Some(0);
        }
    }

    /// Quita una posición. Devuelve `true` si era la canción actual.
    pub fn remove(&mut self, i: usize) -> bool {
        if i >= self.items.len() {
            return false;
        }
        let removed = self.items.remove(i);
        if let Some(p) = self.original.iter().position(|t| t.id == removed.id) {
            self.original.remove(p);
        }
        match self.index {
            Some(c) if c == i => {
                if self.items.is_empty() {
                    self.index = None;
                } else if c >= self.items.len() {
                    self.index = Some(self.items.len() - 1);
                }
                true
            }
            Some(c) if c > i => {
                self.index = Some(c - 1);
                false
            }
            _ => false,
        }
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return;
        }
        let t = self.items.remove(from);
        self.items.insert(to, t);
        if let Some(c) = self.index {
            self.index = Some(if c == from {
                to
            } else if from < c && to >= c {
                c - 1
            } else if from > c && to <= c {
                c + 1
            } else {
                c
            });
        }
    }

    /// Vacía lo pendiente; conserva la actual y lo ya escuchado.
    pub fn clear_upcoming(&mut self) {
        match self.index {
            Some(i) => {
                let upcoming: Vec<Track> = self.items.drain(i + 1..).collect();
                for t in upcoming {
                    if let Some(p) = self.original.iter().rposition(|o| o.id == t.id) {
                        self.original.remove(p);
                    }
                }
            }
            None => {
                self.items.clear();
                self.original.clear();
            }
        }
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        let current = self.current().cloned();
        if self.shuffle {
            let Some(i) = self.index else {
                self.items.shuffle(&mut rand::rng());
                return;
            };
            self.items[i + 1..].shuffle(&mut rand::rng());
        } else {
            self.items = self.original.clone();
            // Con duplicados vale la primera aparición: lo que importa es no cortar el audio.
            self.index = current.and_then(|c| self.items.iter().position(|t| t.id == c.id));
        }
    }
}

/// Elige canciones para continuar: intercala las del mismo artista con el resto, sin
/// repetir nada de lo excluido. Si no hay nada nuevo, devuelve una lista vacía.
pub fn pick_continuation(
    mut same_artist: Vec<Track>,
    mut library: Vec<Track>,
    exclude: &[String],
    max: usize,
) -> Vec<Track> {
    let mut seen: HashSet<String> = exclude.iter().cloned().collect();
    let mut rng = rand::rng();
    same_artist.shuffle(&mut rng);
    library.shuffle(&mut rng);
    let mut a = same_artist.into_iter();
    let mut b = library.into_iter();
    let mut out = Vec::with_capacity(max);
    loop {
        let mut progressed = false;
        for source in [&mut a, &mut b] {
            if out.len() >= max {
                return out;
            }
            if let Some(t) = source.find(|t| !seen.contains(&t.id)) {
                seen.insert(t.id.clone());
                out.push(t);
                progressed = true;
            }
        }
        if !progressed {
            return out;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(v: &[Track]) -> Vec<String> {
        let mut x: Vec<String> = v.iter().map(|t| t.id.clone()).collect();
        x.sort();
        x
    }

    #[test]
    fn continuacion_sin_repetidos_ni_excluidos() {
        let same = vec![t("a"), t("b"), t("x")];
        let lib = vec![t("a"), t("c"), t("d"), t("x")];
        let out = pick_continuation(same, lib, &["x".to_string()], 20);
        assert_eq!(titles(&out), ["a", "b", "c", "d"]);
    }

    #[test]
    fn continuacion_alterna_y_respeta_el_maximo() {
        let same: Vec<Track> = (0..10).map(|i| t(&format!("s{i}"))).collect();
        let lib: Vec<Track> = (0..10).map(|i| t(&format!("l{i}"))).collect();
        let out = pick_continuation(same, lib, &[], 6);
        assert_eq!(out.len(), 6);
        for (i, track) in out.iter().enumerate() {
            assert_eq!(track.id.starts_with('s'), i % 2 == 0, "{i}: {}", track.id);
        }
    }

    #[test]
    fn continuacion_sin_material_nuevo_queda_vacia() {
        assert!(pick_continuation(vec![t("a")], vec![t("a")], &["a".to_string()], 20).is_empty());
        assert!(pick_continuation(vec![], vec![], &[], 20).is_empty());
    }

    fn t(id: &str) -> Track {
        Track { id: id.into(), title: id.into(), ..Default::default() }
    }
    fn q(ids: &[&str]) -> Queue {
        let mut q = Queue::default();
        q.set(ids.iter().map(|i| t(i)).collect(), 0);
        q
    }
    fn ids(q: &Queue) -> Vec<&str> {
        q.items.iter().map(|t| t.id.as_str()).collect()
    }

    #[test]
    fn avance_y_fin_sin_repetir() {
        let mut c = q(&["a", "b"]);
        assert_eq!(c.peek_next(), Some(1));
        c.jump(1);
        assert_eq!(c.peek_next(), None);
        assert_eq!(c.peek_auto_next(), None);
    }

    #[test]
    fn repetir_todo_da_la_vuelta_en_ambos_sentidos() {
        let mut c = q(&["a", "b"]);
        c.repeat = Repeat::All;
        assert_eq!(c.peek_previous(), Some(1));
        c.jump(1);
        assert_eq!(c.peek_next(), Some(0));
    }

    #[test]
    fn repetir_una_solo_afecta_al_fin_natural() {
        let mut c = q(&["a", "b"]);
        c.repeat = Repeat::One;
        assert_eq!(c.peek_auto_next(), Some(0));
        assert_eq!(c.peek_next(), Some(1));
    }

    #[test]
    fn duplicados_se_siguen_por_posicion() {
        let mut c = q(&["a", "b", "a"]);
        c.jump(2);
        assert_eq!(c.index, Some(2));
        assert_eq!(c.current().unwrap().id, "a");
        assert_eq!(c.peek_next(), None);
    }

    #[test]
    fn poner_despues_y_al_final() {
        let mut c = q(&["a", "b"]);
        c.play_next(t("x"));
        c.append(vec![t("z")]);
        assert_eq!(ids(&c), ["a", "x", "b", "z"]);
    }

    #[test]
    fn quitar_ajusta_la_actual() {
        let mut c = q(&["a", "b", "c"]);
        c.jump(2);
        assert!(!c.remove(0));
        assert_eq!(c.index, Some(1));
        assert_eq!(c.current().unwrap().id, "c");
        assert!(c.remove(1));
        assert_eq!(c.index, Some(0));
        assert!(c.remove(0));
        assert_eq!(c.index, None);
    }

    #[test]
    fn mover_conserva_la_actual() {
        let mut c = q(&["a", "b", "c", "d"]);
        c.jump(1); // b
        c.move_item(0, 3);
        assert_eq!(ids(&c), ["b", "c", "d", "a"]);
        assert_eq!(c.current().unwrap().id, "b");
        c.move_item(3, 0);
        assert_eq!(c.current().unwrap().id, "b");
        c.move_item(1, 3);
        assert_eq!(c.current().unwrap().id, "b");
        let i = c.index.unwrap();
        c.move_item(i, 0);
        assert_eq!(c.index, Some(0));
    }

    #[test]
    fn vaciar_pendiente_conserva_actual_e_historial() {
        let mut c = q(&["a", "b", "c", "d"]);
        c.jump(1);
        c.clear_upcoming();
        assert_eq!(ids(&c), ["a", "b"]);
        assert_eq!(c.index, Some(1));
    }

    #[test]
    fn aleatorio_empieza_por_la_elegida_y_contiene_todo() {
        let mut c = Queue { shuffle: true, ..Default::default() };
        let all: Vec<Track> = (0..50).map(|i| t(&format!("t{i}"))).collect();
        c.set(all, 17);
        assert_eq!(c.index, Some(0));
        assert_eq!(c.current().unwrap().id, "t17");
        let mut v: Vec<_> = ids(&c).into_iter().map(String::from).collect();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), 50);
    }

    #[test]
    fn activar_y_desactivar_aleatorio_no_cambia_la_actual() {
        let mut c = q(&["a", "b", "c", "d", "e"]);
        c.jump(2);
        c.toggle_shuffle();
        assert_eq!(c.current().unwrap().id, "c");
        assert_eq!(&ids(&c)[..3], ["a", "b", "c"]);
        c.toggle_shuffle();
        assert_eq!(ids(&c), ["a", "b", "c", "d", "e"]);
        assert_eq!(c.current().unwrap().id, "c");
    }

    #[test]
    fn cola_vacia_no_rompe() {
        let mut c = Queue::default();
        c.set(vec![], 3);
        assert_eq!(c.index, None);
        assert_eq!(c.peek_next(), None);
        assert_eq!(c.peek_previous(), None);
        c.toggle_shuffle();
        c.clear_upcoming();
        assert!(!c.remove(0));
    }
}
