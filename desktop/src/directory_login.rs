//! State machine for the sign-in card. Dropping or changing an approval
//! invalidates every pending response from the previous attempt.
use crate::app::{App, Message};
use crate::directory::{self, Account, Approval, Failure, Server};
use crate::model::{AuthReply, Discovery};
use crate::store;
use iced::Task;

#[derive(Default)]
pub struct Picker {
    pub online: bool,
    pub issuer: String,
    pub approval: Option<Approval>,
    pub servers: Option<Vec<Server>>,
    pub account: Option<Account>,
    pub busy: bool,
    pub error: Option<String>,
    attempt: u64,
}

#[derive(Clone, Debug)]
pub enum Action {
    Mode(bool),
    Issuer(String),
    Start,
    Started(u64, Result<Approval, Failure>),
    OpenBrowser,
    Cancel,
    Poll(u64, Result<Option<Account>, Failure>),
    Refresh,
    Listed(u64, Result<Vec<Server>, Failure>),
    Select(usize),
    Enter(u64, Box<Result<(String, AuthReply, Discovery), Failure>>),
    Forget,
    SignedOut(u64),
}

impl Picker {
    pub fn from_settings(settings: &store::Settings) -> Self {
        let issuer = settings.directory_origin.clone().unwrap_or_default();
        let account = if issuer.is_empty() {
            None
        } else {
            store::load_account(&issuer)
        };
        let online = (account.is_some() && settings.user.is_none()) || settings.online;
        Self {
            // A suggested origin in the account form. No session or network
            // request is created until the user asks for an approval code.
            issuer: if issuer.is_empty() { "https://api.duomusic.net".into() } else { issuer },
            account,
            online,
            ..Self::default()
        }
    }

    pub(crate) fn reset(&mut self) {
        self.attempt += 1;
        self.busy = false;
        self.error = None;
        self.approval = None;
        self.servers = None;
    }

    fn poll(&self) -> Task<Message> {
        let Some(code) = self.approval.clone() else {
            return Task::none();
        };
        let issuer = self.issuer.clone();
        let attempt = self.attempt;
        Task::perform(async move { code.poll(&issuer).await }, move |reply| {
            Message::Directory(Action::Poll(attempt, reply))
        })
    }

    /// The URL contains the short code shown to the user, never device_code.
    fn open(&self) -> Result<(), String> {
        let origin = directory::secure_origin(&self.issuer)?;
        let url = match self.approval.as_ref() {
            Some(code) => format!("{origin}/#device={}", code.user_code),
            None => format!("{origin}/"),
        };
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("/usr/bin/open");
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut c = std::process::Command::new("rundll32.exe");
            c.arg("url.dll,FileProtocolHandler");
            c
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        let mut child = command.arg(url).spawn().map_err(|_| {
            "Abre el servicio de cuentas en tu navegador y escribe el código.".to_string()
        })?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

impl App {
    /// Reaching the destination and exchanging the single-use grant must both
    /// succeed before the current playback, queue and session can be released.
    fn change_server(&mut self, action: Action) -> Task<Message> {
        use Action::*;
        let picker = &mut self.directory;
        let attempt = picker.attempt;
        let Some(account) = picker.account.clone() else {
            return Task::none();
        };
        if !self.settings.online {
            return Task::none();
        }
        match action {
            Refresh if !picker.busy => {
                picker.error = None;
                picker.busy = true;
                return Task::perform(async move { account.servers().await }, move |r| {
                    Message::Directory(Listed(attempt, r))
                });
            }
            Listed(id, result) if id == attempt => {
                picker.busy = false;
                match result {
                    Ok(mut items) => {
                        items.retain(|server| server.server_id != self.settings.server_id
                            || server.direct_origin.is_some() || self.settings.origin.as_ref() != Some(&server.origin));
                        picker.servers = Some(items.into_iter().flat_map(Server::choices).collect());
                    }
                    Err(e) => picker.error = Some(e.message()),
                }
            }
            Select(index) if !picker.busy => {
                let Some(server) = picker
                    .servers
                    .as_ref()
                    .and_then(|list| list.get(index))
                    .cloned()
                else {
                    return Task::none();
                };
                picker.busy = true;
                picker.error = None;
                return Task::perform(async move { account.open(&server).await }, move |r| {
                    Message::Directory(Enter(attempt, Box::new(r)))
                });
            }
            Enter(id, result) if id == attempt => {
                picker.busy = false;
                match *result {
                    Ok((origin, reply, info))
                        if reply.session.token.as_ref().is_some_and(|t| !t.is_empty())
                            && !reply.user.id.is_empty() =>
                    {
                        return self.replace_server((origin, reply, info));
                    }
                    Err(e) => picker.error = Some(e.message()),
                    _ => picker.error = Some("El servidor no ha entregado la sesión.".into()),
                }
            }
            OpenBrowser => picker.error = picker.open().err(),
            _ => {}
        }
        Task::none()
    }

    pub(crate) fn update_directory(&mut self, action: Action) -> Task<Message> {
        if self.session.is_some() {
            return self.change_server(action);
        }
        let Some(form) = &mut self.login else {
            return Task::none();
        };
        let picker = &mut self.directory;
        let current = picker.attempt;
        use Action::*;
        match action {
            Mode(online) if !form.busy => {
                form.error = None;
                form.password.clear();
                picker.attempt += 1;
                picker.online = online;
                picker.approval = None;
                if online && picker.account.is_some() {
                    return self.update_directory(Refresh);
                }
            }
            Issuer(value)
                if !form.busy && picker.account.is_none() && picker.approval.is_none() =>
            {
                picker.issuer = value;
                form.error = None;
            }
            Start if !form.busy && picker.account.is_none() && picker.approval.is_none() => {
                let issuer = match directory::secure_origin(&picker.issuer) {
                    Ok(v) => v,
                    Err(message) => {
                        form.error = Some(message);
                        return Task::none();
                    }
                };
                picker.issuer = issuer.clone();
                picker.attempt += 1;
                let id = picker.attempt;
                form.error = None;
                form.busy = true;
                return Task::perform(async move { directory::start(&issuer).await }, move |r| {
                    Message::Directory(Started(id, r))
                });
            }
            Started(id, Ok(code)) if id == current => {
                form.busy = false;
                picker.approval = Some(code);
                return picker.poll();
            }
            OpenBrowser => {
                form.error = picker.open().err();
            }
            Cancel if picker.approval.is_some() => {
                picker.attempt += 1;
                picker.approval = None;
                form.error = None;
            }
            Poll(id, Ok(None)) if id == current => return picker.poll(),
            Poll(id, Ok(Some(account))) if id == current => {
                if !store::save_account(&account) {
                    form.notice =
                        Some("La cuenta general se conservará hasta cerrar la aplicación.".into());
                }
                self.settings.directory_origin = Some(account.issuer.clone());
                store::save_settings(&self.settings);
                picker.account = Some(account);
                picker.approval = None;
                return self.update_directory(Refresh);
            }
            Refresh if !form.busy => {
                let Some(account) = picker.account.clone() else {
                    return Task::none();
                };
                form.error = None;
                form.busy = true;
                return Task::perform(async move { account.servers().await }, move |r| {
                    Message::Directory(Listed(current, r))
                });
            }
            Listed(id, Ok(servers)) if id == current => {
                picker.servers = Some(servers.into_iter().flat_map(Server::choices).collect());
                form.busy = false;
            }
            Select(index) if !form.busy => {
                let Some(account) = picker.account.clone() else {
                    return Task::none();
                };
                let Some(server) = picker
                    .servers
                    .as_ref()
                    .and_then(|list| list.get(index))
                    .cloned()
                else {
                    return Task::none();
                };
                form.error = None;
                form.busy = true;
                return Task::perform(async move { account.open(&server).await }, move |r| {
                    Message::Directory(Enter(current, Box::new(r)))
                });
            }
            Enter(id, result) if id == current => match *result {
                Ok(v) => return self.finish_login(Ok(v)),
                Err(error) => return self.update_directory(Listed(current, Err(error))),
            },
            Started(id, Err(error)) | Poll(id, Err(error)) | Listed(id, Err(error))
                if id == current =>
            {
                if matches!(error, Failure::Expired) && picker.account.is_some() {
                    store::forget_account(&picker.issuer);
                    picker.account = None;
                    picker.servers = None;
                }
                form.busy = false;
                form.error = Some(error.message());
                picker.approval = None;
            }
            Forget if !form.busy => {
                let Some(account) = picker.account.take() else {
                    return Task::none();
                };
                form.busy = true;
                picker.servers = None;
                self.settings.directory_origin = None;
                self.settings.online = false;
                store::save_settings(&self.settings);
                store::forget_account(&account.issuer);
                return Task::perform(async move { account.logout().await }, move |_| {
                    Message::Directory(SignedOut(current))
                });
            }
            SignedOut(id) if id == current => {
                picker.attempt += 1;
                form.error = None;
                form.busy = false;
            }
            _ => {}
        }
        Task::none()
    }
}
