//! Cuenta general opcional. El directorio solo entrega autorizaciones efímeras
//! para el servidor elegido. Su credencial nunca se entrega al reproductor.
use crate::api;
use crate::model::{AuthReply, Discovery};
use reqwest::RequestBuilder;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);
impl fmt::Debug for Secret {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("<credencial>")
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub user_code: String,
    device_code: Secret,
    pub expires_at: i64,
    pub interval: u64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub server_id: String,
    pub origin: String,
    pub name: String,
    pub online: bool,
    #[serde(default)]
    pub relayed: bool,
    #[serde(default)]
    pub relay_required: bool,
    #[serde(default)]
    pub direct_origin: Option<String>,
    #[serde(default)]
    pub lan_origin: Option<String>,
}

impl Server {
    fn lan(&self) -> Option<String> {
        let local = self.lan_origin.as_deref()?;
        let wan = self.direct_origin.as_deref()?;
        let origin = url::Url::parse(local).ok()?;
        let primary = url::Url::parse(wan).ok()?;
        let (prefix, suffix) = origin.host_str()?.split_once('.')?;
        let label = prefix.strip_prefix("lan-")?;
        let (site, _) = suffix.split_once('.')?;
        if origin.scheme() != "https"
            || primary.scheme() != "https"
            || origin.port() != primary.port()
            || primary.host_str()?.split_once('.')?.1 != suffix
            || origin.origin().ascii_serialization() != local
            || primary.origin().ascii_serialization() != wan
            || label.len() != 16
            || site.len() != 32
            || !label
                .bytes()
                .chain(site.bytes())
                .all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some(local.to_owned())
    }
    pub fn choices(self) -> Vec<Self> {
        if self.relay_required {
            return vec![self];
        }
        let mut choices = vec![];
        if let Some(local) = self.lan() {
            choices.push(Self {
                origin: local.clone(),
                direct_origin: Some(local),
                relayed: false,
                ..self.clone()
            });
        }
        choices.push(self.clone());
        if self.relayed && self.direct_origin.is_some() {
            choices.push(Self {
                direct_origin: None,
                lan_origin: None,
                ..self
            });
        }
        choices
    }
    pub fn route_label(&self) -> String {
        if self.relay_required {
            return "Pasarela desconectada".to_owned();
        }
        if self.lan_origin.as_ref() == Some(&self.origin)
            && self.direct_origin.as_ref() == Some(&self.origin)
        {
            return "Usar red local segura".to_owned();
        }
        if self.direct_origin.is_some() {
            return "HTTPS directo".to_owned();
        }
        if self.relayed {
            return "Usar pasarela de DuoMusic".to_owned();
        }
        format!(
            "{} · {}",
            self.origin,
            if self.online {
                "En línea"
            } else {
                "Sin señal reciente"
            }
        )
    }
}

#[derive(Clone, Debug)]
pub struct Account {
    pub issuer: String,
    pub token: Secret,
}

#[derive(Clone, Debug)]
pub enum Failure {
    Expired,
    Other(String),
}

impl Failure {
    pub fn message(&self) -> String {
        match self {
            Self::Expired => "La autorización caducó. Vuelve a conectar tu cuenta.".to_owned(),
            Self::Other(v) => v.clone(),
        }
    }
    fn network(_: reqwest::Error) -> Self {
        Self::Other("No se pudo contactar con el servicio. Comprueba tu conexión.".to_owned())
    }
    fn invalid() -> Self {
        Self::Other("Respuesta de servidor no compatible.".to_owned())
    }
    fn mismatch() -> Self {
        Self::Other("La identidad o dirección del servidor ha cambiado.".to_owned())
    }
}

type Result<T> = std::result::Result<T, Failure>;

/// El HTTP en bucle local permite ejecutar la instalación de desarrollo.
pub fn secure_origin(raw: &str) -> std::result::Result<String, String> {
    let origin = api::normalize_origin(raw)?;
    let url = url::Url::parse(&origin).map_err(|_| "Dirección inválida")?;
    if url.scheme() == "https"
        || matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
    {
        Ok(origin)
    } else {
        Err("El servicio de cuentas requiere HTTPS.".to_owned())
    }
}

/// Virtual hosts for the loopback demo. Public gateways always require HTTPS.
fn is_demo_route(origin: &str) -> bool {
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    url.scheme() == "http"
        && url.port().is_some()
        && url
            .host_str()
            .and_then(|host| host.strip_suffix(".localhost"))
            .and_then(|label| label.strip_prefix('m'))
            .is_some_and(|id| id.len() == 24 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

async fn response<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let mut res = request.send().await.map_err(Failure::network)?;
    match res.status().as_u16() {
        200..=299 => (),
        401 | 410 => return Err(Failure::Expired),
        403 => {
            return Err(Failure::Other(
                "No tienes acceso a este servidor.".to_owned(),
            ));
        }
        429 => {
            return Err(Failure::Other(
                "Demasiados intentos. Espera un minuto.".to_owned(),
            ));
        }
        _ => return Err(Failure::invalid()),
    }
    let mut bytes = vec![];
    while let Some(chunk) = res.chunk().await.map_err(Failure::network)? {
        if bytes.len() + chunk.len() > 1_048_576 {
            return Err(Failure::invalid());
        }
        bytes.extend(chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Failure::invalid())
}

pub async fn start(issuer: &str) -> Result<Approval> {
    #[derive(Deserialize)]
    struct Service {
        service: String,
        issuer: String,
    }
    if secure_origin(issuer).as_deref() != Ok(issuer) {
        return Err(Failure::mismatch());
    }
    let client = api::http_client();
    let service: Service = response(client.get(format!("{issuer}/v1"))).await?;
    if service.service != "accounts" || service.issuer != issuer {
        return Err(Failure::mismatch());
    }
    let code: Approval = response(
        client
            .post(format!("{issuer}/v1/devices/start"))
            .json(&json!({"platform":"desktop"})),
    )
    .await?;
    if !(6..=18).contains(&code.user_code.len())
        || !code
            .user_code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(Failure::invalid());
    }
    Ok(code)
}

impl Approval {
    pub async fn poll(&self, issuer: &str) -> Result<Option<Account>> {
        #[derive(Deserialize)]
        struct Answer {
            state: String,
            session: Option<Token>,
        }
        #[derive(Deserialize)]
        struct Token {
            token: Secret,
        }
        tokio::time::sleep(Duration::from_secs(self.interval.clamp(2, 15))).await;
        if SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
            >= self.expires_at
        {
            return Err(Failure::Expired);
        }
        let answer: Answer = response(
            api::http_client()
                .post(format!("{issuer}/v1/devices/token"))
                .json(&json!({"deviceCode":self.device_code.0})),
        )
        .await?;
        match (answer.state.as_str(), answer.session) {
            ("pending", None) => Ok(None),
            ("authorized", Some(s)) if !s.token.0.is_empty() => Ok(Some(Account {
                issuer: issuer.into(),
                token: s.token,
            })),
            _ => Err(Failure::invalid()),
        }
    }
}

impl Account {
    fn request(&self, path: &str, post: bool) -> Result<RequestBuilder> {
        if secure_origin(&self.issuer).as_deref() != Ok(self.issuer.as_str()) {
            return Err(Failure::mismatch());
        }
        let url = format!("{}/v1/{path}", self.issuer);
        let client = api::http_client();
        let builder = if post {
            client.post(url).json(&json!({}))
        } else {
            client.get(url)
        };
        Ok(builder.bearer_auth(&self.token.0))
    }

    pub async fn community(&self, resource:&str, query:Option<(&str,&str)>, body:Option<serde_json::Value>) -> Result<serde_json::Value> {
        if !matches!(resource, "home" | "playlists" | "profile" | "relationship" | "people" | "artists" | "feed" | "notices" | "posts") {
            return Err(Failure::invalid());
        }
        let mut path=format!("community/{resource}");
        if let Some((key,value))=query {
            path.push('?');
            path.push_str(&url::form_urlencoded::Serializer::new(String::new()).append_pair(key,value).finish());
        }
        let mut req=self.request(&path,body.is_some())?;
        if let Some(value)=body { req=req.json(&value); }
        response(req).await
    }

    pub async fn servers(&self) -> Result<Vec<Server>> {
        #[derive(Deserialize)]
        struct List {
            items: Vec<Server>,
        }
        Ok(response::<List>(self.request("me/servers", false)?)
            .await?
            .items)
    }

    pub async fn logout(&self) {
        if let Ok(request) = self.request("auth/logout", true) {
            let _ = request.send().await;
        }
    }

    pub async fn open(&self, server: &Server) -> Result<(String, AuthReply, Discovery)> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Ticket {
            server_id: String,
            origin: String,
            code: Secret,
        }
        if server.relay_required
            || (self.issuer.starts_with("https://") && !server.origin.starts_with("https://"))
        {
            return Err(Failure::Other(
                "La pasarela está desconectada. Actualiza la lista de servidores.".into(),
            ));
        }
        let origin = if server.relayed
            && self.issuer.starts_with("http://")
            && is_demo_route(&server.origin)
        {
            api::normalize_origin(&server.origin).map_err(Failure::Other)?
        } else {
            secure_origin(&server.origin).map_err(Failure::Other)?
        };
        if origin != server.origin
            || server.server_id.is_empty()
            || server.server_id.len() > 80
            || !server
                .server_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(Failure::mismatch());
        }
        let matches = |info: &Discovery, relayed| {
            info.api_version == Some(1)
                && info.server_id == server.server_id
                && info.capabilities.relayed == relayed
                && info
                    .accounts
                    .as_ref()
                    .is_some_and(|a| a.linked && a.origin == self.issuer)
        };
        let mut preferred = None;
        if server.relayed
            && let Some(local) = server.direct_origin.as_deref()
            && secure_origin(local).as_deref() == Ok(local)
            && (local.starts_with("https://") || self.issuer.starts_with("http://"))
            && let Ok(Ok(direct)) =
                tokio::time::timeout(Duration::from_millis(1400), api::discover(local)).await
            && matches(&direct, false)
            && direct.capabilities.prefer_direct
        {
            preferred = Some((local.to_owned(), direct));
        }
        if server.relayed && server.direct_origin.is_some() && preferred.is_none() {
            return Err(Failure::Other(
                "No se pudo conectar directamente. Puedes elegir Usar pasarela de DuoMusic.".into(),
            ));
        }
        let (origin, info) = if let Some(selected) = preferred {
            selected
        } else {
            let info = api::discover(&origin)
                .await
                .map_err(|e| Failure::Other(e.user_message()))?;
            if !matches(&info, server.relayed) {
                return Err(Failure::mismatch());
            }
            (origin, info)
        };
        if origin == self.issuer {
            return Err(Failure::mismatch());
        }
        let ticket: Ticket = response(
            self.request(
                &format!("servers/{}/authorizations", server.server_id),
                true,
            )?
            .json(&json!({"origin":origin})),
        )
        .await?;
        if ticket.origin != origin || ticket.server_id != server.server_id {
            return Err(Failure::mismatch());
        }
        let reply: AuthReply = response(
            api::http_client()
                .post(format!("{origin}/api/v1/auth/exchange"))
                .json(
                    &json!({"code":ticket.code.0,"serverId":server.server_id,"transport":"bearer"}),
                ),
        )
        .await
        .map_err(|e| match e {
            Failure::Expired => Failure::Other("El servidor rechazó el código temporal.".into()),
            e => e,
        })?;
        if reply.server_id != server.server_id || reply.session.method != "online" {
            return Err(Failure::mismatch());
        }
        Ok((origin, reply, info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn private_server_cannot_route_a_public_account_to_client_loopback() {
        let server: Server = serde_json::from_value(json!({
            "serverId":"abc","origin":"http://127.0.0.1:3000","online":false,
            "relayRequired":true,"name":"Casa"
        }))
        .unwrap();
        let account = Account {
            issuer: "https://accounts.example.org".into(),
            token: Secret("test".into()),
        };
        assert!(server.relay_required);
        assert!(
            matches!(account.open(&server).await,Err(Failure::Other(e)) if e.contains("pasarela"))
        );
    }

    #[test]
    fn managed_routes_keep_relay_explicit_and_lan_within_the_same_zone() {
        let zone = format!("{}.play.duomusic.net:32443", "a".repeat(32));
        let local = format!("https://lan-0123456789abcdef.{zone}");
        let mut server:Server=serde_json::from_value(json!({
            "serverId":"abc","origin":"https://gate.test","online":true,"relayed":true,"name":"Casa",
            "directOrigin":format!("https://88-15-5-51.{zone}"),"lanOrigin":local
        })).unwrap();
        let routes = server.clone().choices();
        assert_eq!(routes.len(), 3);
        assert_eq!(routes[0].origin, local);
        assert!(!routes[0].relayed);
        assert_eq!(routes[1].route_label(), "HTTPS directo");
        assert!(routes[2].relayed && routes[2].direct_origin.is_none());
        server.lan_origin = Some("https://127.0.0.1:32443".into());
        assert_eq!(server.choices().len(), 2);
    }
    #[test]
    fn demo_route_is_never_an_issuer() {
        let local = "http://m0123456789abcdef01234567.localhost:18320";
        assert!(is_demo_route(local));
        assert!(secure_origin(local).is_err());
        assert!(!is_demo_route(
            "http://m0123456789abcdef01234567.localhost.other.test:18320"
        ));
        assert!(!is_demo_route("http://host.localhost:1234"));
    }

    #[test]
    fn only_a_secure_issuer_or_localhost() {
        assert_eq!(
            secure_origin("cuentas.example/").unwrap(),
            "https://cuentas.example"
        );
        assert!(secure_origin("http://127.0.0.1:3100").is_ok());
        for v in [
            "http://accounts.test",
            "https://a:b@host.test",
            "https://host.test/path",
            "https://host.test?a=secret",
            "http://127.0.0.1.example.org",
        ] {
            assert!(secure_origin(v).is_err(), "{v}");
        }
        assert!(!format!("{:?}", Secret("prueba".into())).contains("prueba"));
    }
}
