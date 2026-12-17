use super::*;
use crate::app::jam::Action;
use iced::widget::column;
use serde_json::json;

fn action<'a>(p: Pal, label: &'static str, cmd: Action, primary: bool) -> Element<'a, Message> {
    let b = button(
        text(label)
            .size(13)
            .font(SEMIBOLD)
            .width(Length::Fill)
            .center(),
    )
    .width(Length::Fill)
    .padding(10)
    .on_press(Message::Jam(cmd));
    if primary {
        b.style(theme::primary(p)).into()
    } else {
        b.style(theme::secondary(p)).into()
    }
}

pub(super) fn card(app: &App) -> Element<'_, Message> {
    let p = app.pal;
    let message = |cmd| Action::Send(cmd, json!({}));
    let title = if app.jam.room.is_some() {
        "Jam"
    } else {
        "Escuchar con amigos"
    };
    let mut col = column![
        row![
            text(title)
                .size(20)
                .font(BOLD)
                .color(p.text)
                .width(Length::Fill),
            button(text("Cerrar").size(12))
                .on_press(Message::ToggleDevices)
                .style(theme::secondary(p))
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(10);
    if let Some(r) = &app.jam.room {
        let elsewhere = format!(
            "Suena en {}",
            r.members
                .iter()
                .find(|m| m.id == r.speaker)
                .map(|m| m.device.as_str())
                .unwrap_or("otro equipo")
        );
        let status = if r.reconnecting {
            "Esperando al anfitrión…"
        } else if r.mode == "together" {
            "Todos a la vez"
        } else if r.audible() {
            "Suena en este equipo"
        } else {
            &elsewhere
        };
        col = col.push(
            text(status.to_string())
                .font(SEMIBOLD)
                .size(14)
                .color(p.accent),
        );
        if r.mode == "together" {
            let ms = app.settings.jam_latency_ms.clamp(-500, 500);
            col = col
                .push(
                    text(format!("Sincronía de este equipo · {ms:+} ms"))
                        .size(13)
                        .font(SEMIBOLD)
                        .color(p.text),
                )
                .push(
                    text("Si el altavoz Bluetooth suena tarde, adelanta el audio.")
                        .size(12)
                        .color(p.muted),
                )
                .push(
                    row![
                        action(p, "−20 ms", Action::Latency(ms - 20), false),
                        action(p, "Restablecer", Action::Latency(0), false),
                        action(p, "+20 ms", Action::Latency(ms + 20), false)
                    ]
                    .spacing(6),
                );
            if let Some(rtt) = app.jam.rtt {
                col = col.push(
                    text(format!("Ida y vuelta al servidor · {rtt} ms"))
                        .size(12)
                        .color(p.muted),
                );
            }
        }
        if let Some(code) = &r.code {
            col = col.push(
                container(
                    column![
                        text("Código para tus amigos").size(12).color(p.muted),
                        text(code.clone()).size(20).color(p.text).font(BOLD),
                        row![
                            action(p, "Copiar", Action::Copy, false),
                            action(p, "Renovar", message("rotate"), false)
                        ]
                        .spacing(6)
                    ]
                    .spacing(7),
                )
                .padding(12)
                .width(Length::Fill)
                .style(theme::rounded(p.fill, theme::R_MD)),
            );
        }
        if r.owner() {
            let options = |both: bool, target: &str, open: bool| {
                Action::Send(
                    "options",
                    json!({
                "target":target,"mode":if both{"together"}else{"speaker"},"openControls":open}),
                )
            };
            col = col
                .push(
                    row![
                        action(
                            p,
                            "Solo un equipo",
                            options(false, &r.speaker, r.open_controls),
                            r.mode == "speaker"
                        ),
                        action(
                            p,
                            "Todos a la vez",
                            options(true, &r.speaker, r.open_controls),
                            r.mode == "together"
                        )
                    ]
                    .spacing(6),
                )
                .push(action(
                    p,
                    if r.open_controls {
                        "Dejar el control solo al anfitrión"
                    } else {
                        "Dar el control a todos"
                    },
                    options(r.mode == "together", &r.speaker, !r.open_controls),
                    false,
                ));
        } else if !r.controls() {
            col=col.push(text("Elige canciones en la biblioteca para añadirlas a la cola. El anfitrión controla la reproducción.").size(13).color(p.muted));
        }
        col = col.push(
            text(format!("Participantes · {}", r.members.len()))
                .size(14)
                .font(SEMIBOLD)
                .color(p.text),
        );
        for member in &r.members {
            let speaker = r.mode == "together" || r.speaker == member.id;
            let name = format!(
                "{}{}",
                member.username,
                if member.id == r.me {
                    " (tú)"
                } else if member.id == r.host {
                    " · Anfitrión"
                } else {
                    ""
                }
            );
            let mut item = column![
                row![
                    icon(Icon::Devices, 16., if speaker { p.accent } else { p.muted }),
                    column![
                        text(name).size(13).font(SEMIBOLD).color(p.text),
                        text(member.device.clone()).size(12).color(p.muted)
                    ]
                    .width(Length::Fill),
                    text(if speaker { "Con sonido" } else { "" })
                        .size(11)
                        .color(p.accent)
                ]
                .spacing(10)
                .align_y(Alignment::Center)
            ]
            .spacing(7);
            if r.owner() && !speaker {
                item = item.push(action(
                    p,
                    "Reproducir aquí",
                    Action::Send(
                        "options",
                        json!({
                    "mode":"speaker","target":member.id,"openControls":r.open_controls}),
                    ),
                    false,
                ));
            }
            if r.owner() && r.me != member.id {
                item = item.push(
                    row![
                        action(
                            p,
                            "Hacer anfitrión",
                            Action::Send("host", json!({"target":member.id})),
                            false
                        ),
                        action(
                            p,
                            "Retirar",
                            Action::Send("kick", json!({"target":member.id})),
                            false
                        )
                    ]
                    .spacing(6),
                );
            }
            col = col.push(
                container(item)
                    .width(Length::Fill)
                    .padding(9)
                    .style(theme::rounded(p.fill, theme::R_MD)),
            );
        }
        if r.owner() && app.jam.ending {
            col = col
                .push(
                    text("La reproducción se detendrá para todos.")
                        .size(12)
                        .color(p.muted),
                )
                .push(action(p, "Terminar para todos", message("end"), true))
                .push(action(p, "Cancelar", message("confirm"), false));
        } else {
            col = col.push(action(
                p,
                if r.owner() {
                    "Terminar Jam"
                } else {
                    "Salir de la Jam"
                },
                message(if r.owner() { "confirm" } else { "leave" }),
                false,
            ));
        }
    } else {
        col = col.push(
            text("Solo pueden entrar personas de este servidor con permiso de Connect.")
                .color(p.muted)
                .size(13),
        );
        if app.jam.pending {
            col = col.push(text("Conectando…").size(14).color(p.accent));
        } else {
            col=col.push(text_input("Código de 12 caracteres",&app.jam.code)
                .on_input(|s|Message::Jam(Action::Input(s))).on_submit(Message::Jam(Action::Join))
                .padding(12).size(14).style(theme::input(p)))
                .push(action(p,"Unirme a la Jam",Action::Join,true))
                .push(text("Nueva Jam").font(BOLD).size(16).color(p.text))
                .push(text("Tus amigos podrán añadir canciones. Tú decides quién controla la reproducción.").size(13).color(p.muted))
                .push(action(p,if app.jam.empty{"Cola vacía · Usar mi cola"}else{"Mi cola · Empezar sin canciones"},message("empty"),false))
                .push(action(p,"Crear · Solo un equipo",Action::Create(false),false))
                .push(action(p,"Crear · Todos a la vez",Action::Create(true),false))
                .push(action(p,"Volver a dispositivos",Action::Open,false));
        }
    }
    let desired = app.jam.room.as_ref().map_or(507., |r| {
        if r.owner() {
            640.
        } else {
            222. + r.members.len() as f32 * 67.
        }
    });
    let size = (app.window_size.height - player::BAR_H - 40.).clamp(120., desired);
    let card = container(scrollable(col.padding(4)))
        .width(360)
        .max_height(size)
        .padding(14)
        .style(theme::card(p));
    let pos = Point::new(
        (app.window_size.width - 380.).max(8.),
        (app.window_size.height - player::BAR_H - size - 16.).max(8.),
    );
    stack![
        mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(Message::ToggleDevices),
        pin(opaque(card))
            .position(pos)
            .width(Length::Fill)
            .height(Length::Fill)
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}
