//! Parser de letras TTML. Admite tiempos por línea y por palabra/sílaba, coros (`x-bg`),
//! secciones (`songPart`), voces/duetos (`ttm:agent`), créditos/compositores y letras sin tiempos.

use roxmltree::{Document, Node};
use std::collections::HashMap;

const NS_TTM: &str = "http://www.w3.org/ns/ttml#metadata";
const NS_XML: &str = "http://www.w3.org/XML/1998/namespace";
const NS_INTERNAL: [&str; 2] =
    ["https://music.lizarraga.group/lyric-ttml-internal", "http://music.apple.com/lyric-ttml-internal"];

#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
    pub text: String,
    pub begin: f64,
    pub end: f64,
    /// `false` para espacios y puntuación fuera de los spans con tiempo.
    pub timed: bool,
    pub background: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub begin: f64,
    pub end: f64,
    pub text: String,
    /// Vacío si la línea solo tiene tiempo de línea.
    pub fragments: Vec<Fragment>,
    /// Identificador de voz (`ttm:agent`) para duetos.
    pub agent: Option<String>,
    /// Nombre de sección (`songPart`: Verse, Chorus…) si pertenece a una.
    pub section: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub name: String,
    pub begin: f64,
    pub end: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Contributor {
    pub role: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lyrics {
    pub synced: bool,
    pub lines: Vec<Line>,
    pub sections: Vec<Section>,
    pub agents: HashMap<String, String>,
    pub contributors: Vec<Contributor>,
    /// Fuente informada por el servidor (p. ej. `Apple Music`, `Amazon Music`).
    pub source: Option<String>,
}

impl Lyrics {
    /// Línea activa principal: la última que ya ha empezado.
    pub fn active_line(&self, t: f64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        let i = self.lines.partition_point(|l| l.begin <= t);
        if i == 0 { None } else { Some(i - 1) }
    }

    /// Todas las líneas que se están cantando simultáneamente en `t` (soporta duetos solapados).
    pub fn active_lines(&self, t: f64) -> Vec<usize> {
        if !self.synced {
            return Vec::new();
        }
        let mut sung: Vec<usize> = self
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| t >= l.begin && l.end > l.begin && t <= l.end)
            .map(|(i, _)| i)
            .collect();
        if sung.is_empty()
            && let Some(a) = self.active_line(t)
        {
            sung.push(a);
        }
        sung
    }

    pub fn agent_name(&self, id: &str) -> Option<&str> {
        self.agents.get(id).map(String::as_str)
    }
}

/// «...», «…» o «♪»: Amazon marca así las pausas instrumentales.
pub fn is_pause_text(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.chars().all(|c| matches!(c, '.' | '…' | '♪' | '♫' | ' '))
}

/// «Me siento bichota (¡Ah!)» → `("Me siento bichota", Some("¡Ah!"))`.
/// Una línea entera entre paréntesis devuelve `("", Some(coro))`.
pub fn split_backing(s: &str) -> (&str, Option<&str>) {
    let t = s.trim();
    if !t.ends_with(')') {
        return (t, None);
    }
    let Some(open) = t.rfind('(') else {
        return (t, None);
    };
    let inner = &t[open + 1..t.len() - 1];
    if inner.contains('(') || inner.trim().is_empty() {
        return (t, None);
    }
    let main = t[..open].trim();
    (main, Some(inner.trim()))
}

/// Relleno de un fragmento: 0 antes de empezar, 1 al acabar.
pub fn progress(begin: f64, end: f64, t: f64) -> f32 {
    if end <= begin {
        return if t >= begin { 1.0 } else { 0.0 };
    }
    (((t - begin) / (end - begin)).clamp(0.0, 1.0)) as f32
}

/// `15.000`, `3:30.000`, `1:02:03.5`, `12.5s`, `250ms` → segundos.
pub fn parse_time(v: &str) -> Option<f64> {
    let s = v.trim();
    if s.is_empty() {
        return None;
    }
    if s.contains(':') {
        let mut acc = 0.0;
        for part in s.split(':') {
            acc = acc * 60.0 + part.parse::<f64>().ok()?;
        }
        return acc.is_finite().then_some(acc);
    }
    let (num, mult) = if let Some(n) = s.strip_suffix("ms") {
        (n, 0.001)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix('m') {
        (n, 60.0)
    } else if let Some(n) = s.strip_suffix('h') {
        (n, 3600.0)
    } else {
        (s, 1.0)
    };
    let value = num.parse::<f64>().ok()? * mult;
    value.is_finite().then_some(value)
}

fn attr_time(node: Node, name: &str) -> Option<f64> {
    node.attribute(name).and_then(parse_time)
}

fn internal_attr<'a>(node: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    NS_INTERNAL.iter().find_map(|ns| node.attribute((*ns, name)))
}

fn is_background(node: Node) -> bool {
    node.attribute((NS_TTM, "role")) == Some("x-bg")
}

fn read_node(node: Node, background: bool, offset: f64, out: &mut Vec<Fragment>) {
    if node.is_text() {
        if let Some(t) = node.text().filter(|t| !t.is_empty()) {
            out.push(Fragment { text: t.to_string(), begin: 0.0, end: 0.0, timed: false, background });
        }
        return;
    }
    if !node.is_element() {
        return;
    }
    let background = background || is_background(node);
    let name = node.tag_name().name();
    if name == "br" {
        out.push(Fragment { text: "\n".into(), begin: 0.0, end: 0.0, timed: false, background });
        return;
    }
    let times = attr_time(node, "begin").zip(attr_time(node, "end")).filter(|(b, e)| e >= b);
    let has_timed_child = node
        .descendants()
        .skip(1)
        .any(|d| d.is_element() && d.tag_name().name() == "span" && attr_time(d, "begin").is_some());
    if let (true, Some((b, e)), false) = (name == "span", times, has_timed_child) {
        let text: String = node.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
        out.push(Fragment { text, begin: b + offset, end: e + offset, timed: true, background });
    } else {
        for child in node.children() {
            read_node(child, background, offset, out);
        }
    }
}

fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn read_line(
    p: Node,
    offset: f64,
    section: Option<&str>,
    parent_agent: Option<&str>,
    timed: &mut Vec<Line>,
    untimed: &mut Vec<Line>,
) {
    let mut pieces = Vec::new();
    for child in p.children() {
        read_node(child, false, offset, &mut pieces);
    }
    let timed_pieces: Vec<&Fragment> = pieces.iter().filter(|f| f.timed).collect();
    let begin = attr_time(p, "begin").map(|b| b + offset).or_else(|| timed_pieces.first().map(|f| f.begin));
    let end = attr_time(p, "end").map(|e| e + offset).or_else(|| {
        timed_pieces.iter().map(|f| f.end).reduce(f64::max)
    });
    let text = normalize(&pieces.iter().map(|f| f.text.as_str()).collect::<String>());
    if text.is_empty() {
        return;
    }
    let fragments = if timed_pieces.is_empty() { Vec::new() } else { pieces };
    let agent = p.attribute((NS_TTM, "agent")).or(parent_agent).map(str::to_string);
    let section = section.map(str::to_string);
    match begin.zip(end) {
        Some((begin, end)) => timed.push(Line { begin, end, text, fragments, agent, section }),
        None => untimed.push(Line { begin: 0.0, end: 0.0, text, fragments, agent, section }),
    }
}

fn read_container(
    el: Node,
    offset: f64,
    section: Option<&str>,
    agent: Option<&str>,
    timed: &mut Vec<Line>,
    untimed: &mut Vec<Line>,
    sections: &mut Vec<Section>,
) {
    let own_part = internal_attr(el, "songPart").filter(|s| !s.trim().is_empty());
    let cur_section = own_part.or(section);
    let cur_agent = el.attribute((NS_TTM, "agent")).or(agent);
    let before = timed.len();
    for child in el.children().filter(|c| c.is_element()) {
        match child.tag_name().name() {
            "p" => read_line(child, offset, cur_section, cur_agent, timed, untimed),
            "div" => read_container(child, offset, cur_section, cur_agent, timed, untimed, sections),
            _ => {}
        }
    }
    if let Some(name) = own_part {
        let begin = attr_time(el, "begin")
            .map(|b| b + offset)
            .or_else(|| timed.get(before).map(|l| l.begin))
            .unwrap_or(0.0);
        let end = attr_time(el, "end")
            .map(|e| e + offset)
            .or_else(|| timed.last().map(|l| l.end))
            .unwrap_or(begin);
        sections.push(Section { name: name.trim().to_string(), begin, end });
    }
}

pub fn parse_ttml(xml: &str) -> Result<Lyrics, String> {
    let opts = roxmltree::ParsingOptions { allow_dtd: false, ..Default::default() };
    let doc = Document::parse_with_options(xml, opts).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().name() != "tt" {
        return Err("No es un documento TTML".into());
    }
    let offset = doc
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "audio"
                && n.tag_name().namespace().is_some_and(|ns| NS_INTERNAL.contains(&ns))
        })
        .and_then(|n| n.attribute("lyricOffset"))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(0.0);

    // Agentes (voces en duetos).
    let mut agents = HashMap::new();
    for node in doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "agent" && n.tag_name().namespace() == Some(NS_TTM)) {
        let id = node.attribute((NS_XML, "id")).or_else(|| node.attribute("id"));
        let name = node
            .descendants()
            .find(|c| c.is_element() && c.tag_name().name() == "name" && c.tag_name().namespace() == Some(NS_TTM))
            .and_then(|c| c.text())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(id), Some(name)) = (id, name) {
            agents.insert(id.to_string(), name.to_string());
        }
    }

    // Créditos y compositores.
    let mut contributors = Vec::new();
    for node in doc.descendants().filter(|n| n.is_element()) {
        let ns_ok = node.tag_name().namespace().is_some_and(|ns| NS_INTERNAL.contains(&ns));
        if !ns_ok {
            continue;
        }
        match node.tag_name().name() {
            "contributor" => {
                if let Some(name) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
                    let role = node.attribute("role").unwrap_or("Crédito").trim().to_string();
                    contributors.push(Contributor { role, name: name.to_string() });
                }
            }
            "songwriter" => {
                if let Some(name) = node.text().map(str::trim).filter(|s| !s.is_empty()) {
                    contributors.push(Contributor { role: "Compositor".into(), name: name.to_string() });
                }
            }
            _ => {}
        }
    }

    let (mut timed, mut untimed, mut sections) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(body) = root.children().find(|c| c.is_element() && c.tag_name().name() == "body") {
        read_container(body, offset, None, None, &mut timed, &mut untimed, &mut sections);
    }
    let synced = !timed.is_empty();
    let mut lines = if synced { timed } else { untimed };
    lines.sort_by(|a, b| a.begin.total_cmp(&b.begin));
    Ok(Lyrics { synced, lines, sections, agents, contributors, source: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatos_de_tiempo() {
        for v in ["159.203", "159.203s", "2:39.203", "0:02:39.203"] {
            assert!((parse_time(v).unwrap() - 159.203).abs() < 1e-9, "{v}");
        }
        assert_eq!(parse_time("250ms"), Some(0.25));
        assert_eq!(parse_time("2m"), Some(120.0));
        assert_eq!(parse_time("nope"), None);
        assert_eq!(parse_time(""), None);
    }

    const WORD: &str = r#"<tt xmlns="http://www.w3.org/ns/ttml"
        xmlns:x="http://music.apple.com/lyric-ttml-internal"
        xmlns:meta="http://www.w3.org/ns/ttml#metadata" x:timing="Word">
        <head><metadata>
          <meta:agent xml:id="v1"><meta:name>Voz A</meta:name></meta:agent>
          <x:iTunesMetadata><x:songwriters><x:songwriter>Elena Ruiz</x:songwriter></x:songwriters></x:iTunesMetadata>
        </metadata></head>
        <body><div x:songPart="Verse">
        <p begin="1.000" end="4.000" x:key="L1" meta:agent="v1"><span begin="1.000" end="2.000">Ho</span><span begin="2.000" end="2.500">la</span> <span begin="2.500" end="4.000">mundo</span></p>
        <p begin="5" end="8"><span begin="5" end="6">coro</span><span meta:role="x-bg"><span begin="6" end="8">(eco)</span></span></p>
        </div></body></tt>"#;

    #[test]
    fn silabas_conservan_espacios_y_prefijo_libre() {
        let l = parse_ttml(WORD).unwrap();
        assert!(l.synced);
        assert_eq!(l.lines[0].text, "Hola mundo");
        let joined: String = l.lines[0].fragments.iter().map(|f| f.text.as_str()).collect();
        assert_eq!(joined, "Hola mundo");
        assert_eq!(l.lines[0].fragments[3].begin, 2.5);
    }

    #[test]
    fn secciones_agentes_y_creditos() {
        let l = parse_ttml(WORD).unwrap();
        assert_eq!(l.sections.len(), 1);
        assert_eq!(l.sections[0].name, "Verse");
        assert_eq!(l.lines[0].section.as_deref(), Some("Verse"));
        assert_eq!(l.lines[0].agent.as_deref(), Some("v1"));
        assert_eq!(l.agent_name("v1"), Some("Voz A"));
        assert_eq!(l.contributors.len(), 1);
        assert_eq!(l.contributors[0].name, "Elena Ruiz");
    }

    #[test]
    fn duetos_solapados_activan_varias_lineas() {
        let l = parse_ttml(
            r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div>
            <p begin="1" end="5">Uno</p>
            <p begin="3" end="6">Dos</p>
            </div></body></tt>"#,
        )
        .unwrap();
        assert_eq!(l.active_lines(4.0), vec![0, 1]);
        assert_eq!(l.active_lines(2.0), vec![0]);
    }

    #[test]
    fn coros_se_marcan_por_namespace() {
        let l = parse_ttml(WORD).unwrap();
        let bg: Vec<_> = l.lines[1].fragments.iter().filter(|f| f.background).collect();
        assert_eq!(bg.len(), 1);
        assert_eq!(bg[0].text, "(eco)");
        assert!(!l.lines[1].fragments[0].background);
    }

    #[test]
    fn tiempos_de_linea_sin_fragmentos() {
        let l = parse_ttml(
            r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p begin="2s" end="7s">Una línea</p><p begin="0:07" end="0:12">Otra</p></div></body></tt>"#,
        )
        .unwrap();
        assert!(l.synced);
        assert!(l.lines[0].fragments.is_empty());
        assert_eq!(l.lines[1].begin, 7.0);
    }

    #[test]
    fn sin_tiempos_es_texto_simple() {
        let l = parse_ttml(
            r#"<tt xmlns="http://www.w3.org/ns/ttml"><body><div><p>Uno</p><p>Dos</p></div></body></tt>"#,
        )
        .unwrap();
        assert!(!l.synced);
        assert_eq!(l.lines.len(), 2);
        assert_eq!(l.active_line(10.0), None);
    }

    #[test]
    fn pausa_y_coros_entre_parentesis() {
        assert!(is_pause_text("..."));
        assert!(is_pause_text("  ♪ ♫  "));
        assert!(is_pause_text("…"));
        assert!(!is_pause_text("hola..."));
        assert!(!is_pause_text("   "));

        assert_eq!(split_backing("Me siento bichota (¡Ah!)"), ("Me siento bichota", Some("¡Ah!")));
        assert_eq!(split_backing("(Oh yeah)"), ("", Some("Oh yeah")));
        assert_eq!(split_backing("Sin coro"), ("Sin coro", None));
        assert_eq!(split_backing("Con () vacío"), ("Con () vacío", None));
    }

    #[test]
    fn offset_del_documento_se_suma() {
        let l = parse_ttml(
            r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:lm="https://music.lizarraga.group/lyric-ttml-internal"><head><metadata><lm:audio lyricOffset="1.5"/></metadata></head><body><div><p begin="2" end="3">A</p></div></body></tt>"#,
        )
        .unwrap();
        assert_eq!(l.lines[0].begin, 3.5);
    }

    #[test]
    fn linea_activa_y_progreso() {
        let l = parse_ttml(WORD).unwrap();
        assert_eq!(l.active_line(0.5), None);
        assert_eq!(l.active_line(1.0), Some(0));
        assert_eq!(l.active_line(4.5), Some(0));
        assert_eq!(l.active_line(5.0), Some(1));
        assert_eq!(progress(1.0, 3.0, 2.0), 0.5);
        assert_eq!(progress(2.0, 2.0, 1.9), 0.0);
        assert_eq!(progress(2.0, 2.0, 2.0), 1.0);
    }

    #[test]
    fn xml_invalido_o_ajeno_da_error_sin_panico() {
        assert!(parse_ttml("<tt><p></tt>").is_err());
        assert!(parse_ttml("<html></html>").is_err());
        assert!(parse_ttml(r#"<!DOCTYPE tt [<!ENTITY x "y">]><tt/>"#).is_err());
    }
}
