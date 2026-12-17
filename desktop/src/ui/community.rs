use super::theme::{self, BOLD, Pal, SEMIBOLD};
use crate::app::{
    App, Message,
    community::{Action, Page},
};
use iced::widget::{Column, Row, button, column, container, row, space, text, text_input};
use iced::{Alignment, Element, Length};
use serde_json::{Value, json};

fn string<'a>(item: &'a Value, k: &str) -> &'a str {
    item[k].as_str().unwrap_or_default()
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map(Vec::as_slice).unwrap_or_default()
}
fn control<'a>(
    app: &App,
    title: impl Into<String>,
    action: Action,
    primary: bool,
) -> Element<'a, Message> {
    let p = app.pal;
    let base = button(text(title.into()).size(13).font(SEMIBOLD))
        .padding([9, 14])
        .on_press_maybe((!app.community.busy).then_some(Message::Community(action)));
    if primary {
        base.style(theme::primary(p)).into()
    } else {
        base.style(theme::secondary(p)).into()
    }
}
fn card<'a>(
    p: Pal,
    title: &'a str,
    subtitle: impl Into<String>,
    controls: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut col = column![
        text(title).size(17).font(SEMIBOLD).color(p.text),
        text(subtitle.into()).size(14).color(p.muted)
    ]
    .spacing(6);
    if !controls.is_empty() {
        col = col.push(Row::with_children(controls).spacing(8).wrap())
    }
    container(col)
        .padding(16)
        .style(theme::rounded_bordered(p.surface, p.line, 14.))
        .width(Length::Fill)
        .into()
}
fn lists<'a>(app: &App, items: &'a [Value]) -> Element<'a, Message> {
    let p = app.pal;
    let mut col = Column::new().spacing(10);
    for v in items {
        let id = string(v, "id");
        col = col.push(card(
            p,
            string(v, "title"),
            format!(
                "@{} · {} canciones",
                string(&v["author"], "username"),
                v["count"]
            ),
            vec![control(
                app,
                "Abrir playlist",
                Action::Open(Page::Detail(id.to_owned())),
                false,
            )],
        ));
    }
    col.into()
}
pub fn view(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let s = &app.community;
    if !app.has_community() {
        return text("La comunidad requiere una cuenta general de DuoMusic.")
            .color(p.muted)
            .into();
    }
    let h = &s.home;
    let active = h["profile"].is_object();
    let mut tabs = Row::new().spacing(8);
    for (name, page) in [
        ("Playlists", Page::Lists),
        ("Artistas", Page::Artists),
        ("Amigos", Page::People),
        ("Muro", Page::Feed),
        ("Avisos", Page::Inbox),
    ] {
        let selected = s.page == page;
        tabs = tabs.push(
            button(text(name).font(SEMIBOLD).size(14))
                .on_press(Message::Community(Action::Open(page)))
                .padding([9, 14])
                .style(theme::chip(p, selected)),
        );
    }
    let mut body = column![
        row![
            text("Comunidad").color(p.text).font(BOLD).size(32),
            space().width(Length::Fill),
            control(app, "Actualizar", Action::Refresh, false)
        ]
        .align_y(Alignment::Center),
        tabs.wrap()
    ]
    .spacing(17);
    if !active && !h.is_null() && h["suspended"] != true {
        body = body.push(card(
            p,
            "Tu perfil privado",
            "El nombre inicial será tu usuario. Puedes editarlo y decidir qué compartir en la web.",
            vec![control(
                app,
                "Crear perfil privado",
                Action::Write(
                    "profile",
                    json!({"name":string(h,"username").chars().take(54).collect::<String>(),
            "visibility":"private","preferences":{}}),
                ),
                true,
            )],
        ));
    }
    if matches!(s.page, Page::Lists | Page::Artists | Page::People) {
        body = body.push(
            row![
                text_input("Buscar en comunidad", &s.search)
                    .on_input(|v| Message::Community(Action::Edit(v)))
                    .on_submit(Message::Community(Action::Search))
                    .size(15)
                    .padding(11)
                    .style(theme::input(p)),
                control(app, "Buscar", Action::Search, true)
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        );
    }
    if let Some(error) = &s.error {
        body = body.push(text(error).color(p.accent).size(14))
    }
    if s.busy {
        return body.push(text("Cargando…").color(p.muted)).into();
    }
    let data = &s.data;
    let items = list(data, "items");
    match &s.page {
        Page::Lists => {
            if active {
                let mut actions = vec![];
                if !app.library.favorites.is_empty() {
                    actions.push(control(
                        app,
                        "Favoritos",
                        Action::Open(Page::Publish("liked".into(), "Mis favoritas".into())),
                        false,
                    ));
                }
                for v in &app.library.playlists {
                    actions.push(control(
                        app,
                        &v.name,
                        Action::Open(Page::Publish(v.id.clone(), v.name.clone())),
                        false,
                    ))
                }
                if !actions.is_empty() {
                    body = body.push(card(
                        p,
                        "Compartir una copia",
                        "Elige una playlist de tu biblioteca.",
                        actions,
                    ));
                }
            }
            body = body.push(lists(app, items))
        }
        Page::People => {
            for person in list(h, "requests") {
                let id = string(person, "id");
                body = body.push(card(
                    p,
                    string(person, "name"),
                    "Solicitud de amistad",
                    vec![
                        control(
                            app,
                            "Aceptar",
                            Action::Write("relationship", json!({"action":"accept","target":id})),
                            true,
                        ),
                        control(
                            app,
                            "Rechazar",
                            Action::Write("relationship", json!({"action":"reject","target":id})),
                            false,
                        ),
                    ],
                ))
            }
            for person in items {
                let id = string(person, "id");
                let linked = |key| list(h, key).iter().any(|r| r["id"] == id);
                let mut actions = vec![control(
                    app,
                    "Ver perfil",
                    Action::Open(Page::Profile(id.into())),
                    false,
                )];
                if active && person["visibility"] != "private" {
                    let follow = linked("following");
                    actions.push(control(
                        app,
                        if follow { "Dejar de seguir" } else { "Seguir" },
                        Action::Write(
                            "relationship",
                            json!({"action":if follow{"unfollow"}else{"follow"},"target":id}),
                        ),
                        !follow,
                    ))
                }
                if linked("friends") && app.queue.current().is_some() {
                    actions.push(control(
                        app,
                        "Enviar canción actual",
                        Action::Send(id.into()),
                        false,
                    ))
                } else if active
                    && person["requests"] == true
                    && !linked("requests")
                    && !linked("friends")
                {
                    let pending = linked("outgoing");
                    actions.push(control(
                        app,
                        if pending {
                            "Cancelar solicitud"
                        } else {
                            "Añadir amigo"
                        },
                        Action::Write(
                            "relationship",
                            json!({"action":if pending{"cancel"}else{"request"},"target":id}),
                        ),
                        false,
                    ))
                }
                body = body.push(card(
                    p,
                    string(person, "name"),
                    format!("@{}", string(person, "username")),
                    actions,
                ))
            }
        }
        Page::Artists => {
            if active
                && !s.term.is_empty()
                && !items
                    .iter()
                    .any(|v| string(v, "name").to_lowercase() == s.term.to_lowercase())
            {
                body = body.push(control(
                    app,
                    format!("Crear ficha pública y seguir a {}", s.term),
                    Action::Write("artists", json!({"action":"follow","name":s.term})),
                    true,
                ))
            }
            for artist in items {
                let id = string(artist, "id");
                let following = artist["following"] == true;
                let alerts = artist["alerts"] == true;
                let mut actions = vec![];
                if active {
                    actions.push(control(
                        app,
                        if following {
                            "Dejar de seguir"
                        } else {
                            "Seguir en DuoMusic"
                        },
                        Action::Write(
                            "artists",
                            json!({"action":if following{"unfollow"}else{"follow"},"id":id}),
                        ),
                        !following,
                    ));
                    if following {
                        actions.push(control(
                            app,
                            if alerts {
                                "Silenciar avisos"
                            } else {
                                "Recibir avisos"
                            },
                            Action::Write(
                                "artists",
                                json!({"action":"alerts","id":id,"enabled":!alerts}),
                            ),
                            false,
                        ));
                    }
                }
                body = body.push(card(
                    p,
                    string(artist, "name"),
                    format!(
                        "{}{} seguidores · {}",
                        if artist["verified"] == true {
                            "Verificado · "
                        } else {
                            ""
                        },
                        artist["followers"],
                        string(artist, "bio")
                    ),
                    actions,
                ));
                for news in list(artist, "news").iter().take(3) {
                    body = body.push(
                        text(format!(
                            "{} · {}",
                            if news["kind"] == "concert" {
                                "Concierto"
                            } else {
                                "Lanzamiento"
                            },
                            string(news, "title")
                        ))
                        .color(p.muted)
                        .size(14),
                    )
                }
            }
        }

        Page::Feed => {
            for item in items {
                let b = &item["body"];
                let label = if b["song"].is_object() {
                    format!(
                        "{} · {}",
                        string(&b["song"], "title"),
                        string(&b["song"], "artist")
                    )
                } else {
                    string(b, "title").to_string()
                };
                body = body.push(card(
                    p,
                    string(&item["person"], "name"),
                    format!("{label}\n{}", string(b, "message")),
                    vec![control(
                        app,
                        "Me gusta",
                        Action::Write(
                            "posts",
                            json!({"action":"react","id":item["id"],"reaction":"heart"}),
                        ),
                        false,
                    )],
                ));
            }
        }
        Page::Inbox => {
            if let Some(first) = items.first()
                && items.iter().any(|v| v["seen"] == false)
            {
                body = body.push(control(
                    app,
                    "Marcar como leídos",
                    Action::Write("notices", json!({"through":first["id"]})),
                    false,
                ));
            }
            for n in items {
                let title = match string(n, "kind") {
                    "release" => "Novedad de artista",
                    "playlist" => "Playlist actualizada",
                    "review" => "Revisión de DuoMusic",
                    "request" => "Solicitud de amistad",
                    "friend" => "Nueva amistad",
                    "party" => "Escucha programada",
                    "jam" => "Invitación a Jam",
                    "song" => "Canción recibida",
                    "follow" => "Nuevo seguidor",
                    _ => "Actividad de comunidad",
                };
                body = body.push(card(
                    p,
                    title,
                    format!(
                        "{}{}",
                        if n["kind"] == "review" {
                            "DuoMusic"
                        } else {
                            string(&n["person"], "name")
                        },
                        if n["seen"] == false {
                            " · Sin leer"
                        } else {
                            ""
                        }
                    ),
                    vec![],
                ));
            }
        }
        Page::Profile(_) => {
            if !data.is_null() {
                body = body.push(card(
                    p,
                    string(&data["profile"], "name"),
                    if data["visible"] == true {
                        string(&data["profile"], "bio")
                    } else {
                        "Perfil privado"
                    },
                    vec![control(
                        app,
                        "Volver a amigos",
                        Action::Open(Page::People),
                        false,
                    )],
                ));
                body = body.push(lists(app, list(data, "lists")));
                for a in list(data, "artists") {
                    body = body.push(text(string(a, "name")).color(p.text).size(16))
                }
            }
        }
        Page::Publish(_, title) => {
            body=body.push(card(p,title,"Se copiarán las fichas de hasta 1000 canciones. Cada oyente usa sus fuentes. La copia pública será visible para cualquier cuenta de DuoMusic.",vec![
                control(app,"Crear copia privada",Action::Publish(false),true),
                control(app,"Publicar en la comunidad",Action::Publish(true),false),
                control(app,"Cancelar",Action::Open(Page::Lists),false)
            ]));
        }
        Page::Detail(id) => {
            if !data.is_null() {
                let tracks = list(data, "tracks");
                let mut actions = vec![
                    control(app, "Buscar en este servidor", Action::Resolve(false), true),
                    control(
                        app,
                        "Buscar también en complementos",
                        Action::Resolve(true),
                        false,
                    ),
                ];
                if active && data["mine"] != true && data["visibility"] != "link" {
                    let saved = data["saved"] == true;
                    actions.push(control(
                        app,
                        if saved {
                            "Quitar de guardadas"
                        } else {
                            "Guardar playlist"
                        },
                        Action::Write(
                            "playlists",
                            json!({"id":id,"action":"save","enabled":!saved}),
                        ),
                        false,
                    ));
                }
                body = body.push(card(
                    p,
                    string(data, "title"),
                    format!(
                        "@{} · {} canciones\n{}",
                        string(&data["author"], "username"),
                        tracks.len(),
                        string(data, "description")
                    ),
                    actions,
                ));
                if !s.ready.is_empty() {
                    body = body.push(control(
                        app,
                        format!("Reproducir {} de {}", s.ready.len(), tracks.len()),
                        Action::Play(0),
                        true,
                    ));
                    for (i, song) in s.ready.iter().enumerate() {
                        body = body.push(control(
                            app,
                            format!("{}   {} · {}", i + 1, song.title, song.artist_line()),
                            Action::Play(i),
                            false,
                        ));
                    }
                } else {
                    for t in tracks {
                        body = body.push(
                            text(format!("{} · {}", string(t, "title"), string(t, "artist")))
                                .color(p.text)
                                .size(15),
                        )
                    }
                }
            }
        }
    }
    if matches!(
        s.page,
        Page::Lists | Page::Artists | Page::People | Page::Feed | Page::Inbox
    ) && items.is_empty()
        && s.error.is_none()
    {
        body = body.push(
            text("Aún no hay elementos en esta sección.")
                .color(p.muted)
                .size(14),
        );
    }
    body.width(Length::Fill).into()
}
