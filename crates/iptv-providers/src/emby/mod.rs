//! Emby API requests and catalog mapping. Network I/O belongs to the caller.

mod catalog;
mod playback;

pub use catalog::{Item, ItemPage, Library, UserData, parse_item, parse_page};
pub use playback::{
    CheckIn, DeviceProfile, Playback, PlaybackEvent, StreamPreference, TICKS_PER_MS,
};

use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::model::EmbyAuth;
use crate::{HttpRequest, HttpResponse, Method, ProviderError, Secret};

const TOKEN_HEADER: &str = "X-Emby-Token";

/// Whether the prepared playback stream belongs to an authenticated Emby source.
pub fn is_authenticated_stream(source: &iptv_core::playback::PlaySource) -> bool {
    source.header(TOKEN_HEADER).is_some()
}

/// A validated Emby API endpoint, including a reverse proxy prefix if supplied.
#[derive(Clone, Debug)]
pub struct Client {
    base: Url,
    authorization: String,
    device_id: String,
}

impl Client {
    /// Bare LAN addresses use Emby's default HTTP port. Full URLs are used as entered.
    pub fn new(address: &str, device_id: &str) -> Result<Self, ProviderError> {
        let invalid = || ProviderError::InvalidConfig("invalid Emby server address".into());
        let address = address.trim();
        let explicit = address.contains("://");
        let mut base = if explicit {
            Url::parse(address)
        } else {
            Url::parse(&format!("http://{address}"))
        }
        .map_err(|_| invalid())?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(invalid());
        }
        // Url normalizes an explicit :80 away. Preserve it for a bare address.
        let authority = address.split('/').next().unwrap_or_default();
        let has_port = authority
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()));
        if !explicit && !has_port {
            base.set_port(Some(8096)).map_err(|()| invalid())?;
        }
        let path = base.path().trim_end_matches('/');
        let path = if path.ends_with("/emby") {
            format!("{path}/")
        } else {
            format!("{path}/emby/")
        };
        base.set_path(&path);
        if !device_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        {
            return Err(ProviderError::InvalidConfig(
                "invalid Emby device identity".into(),
            ));
        }
        let authorization = format!(
            "Emby Client=\"Patina IPTV\", Device=\"Patina IPTV\", DeviceId=\"{device_id}\", Version=\"{}\"",
            env!("CARGO_PKG_VERSION")
        );
        Ok(Self {
            base,
            authorization,
            device_id: device_id.to_owned(),
        })
    }

    /// Canonical API base to persist after a successful sign-in.
    pub fn base_url(&self) -> &str {
        self.base.as_str()
    }

    fn endpoint(&self, segments: &[&str], query: &[(&str, &str)]) -> Url {
        let mut url = self.base.clone();
        if let Ok(mut path) = url.path_segments_mut() {
            path.pop_if_empty().extend(segments.iter().copied());
        }
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        url
    }

    fn request(&self, url: Url, token: Option<&Secret>) -> HttpRequest {
        let mut request = HttpRequest::get(url.as_str())
            .with_header("X-Emby-Authorization", &self.authorization)
            // Some Emby servers send raw deflate instead of zlib-wrapped HTTP deflate.
            .with_header("Accept-Encoding", "gzip");
        request.same_origin_only = true;
        if let Some(token) = token {
            request = request.with_header(TOKEN_HEADER, token.expose());
        }
        request
    }

    fn post(&self, url: Url, token: Option<&Secret>, body: Value) -> HttpRequest {
        let mut request = self
            .request(url, token)
            .with_header("Content-Type", "application/json");
        request.method = Method::Post;
        request.body = Some(body.to_string().into_bytes());
        request
    }

    /// Authenticate a local or Emby Connect account on this server.
    pub fn sign_in(&self, username: &Secret, password: &Secret) -> HttpRequest {
        self.post(
            self.endpoint(&["Users", "AuthenticateByName"], &[]),
            None,
            json!({"Username": username.expose(), "Pw": password.expose()}),
        )
    }

    /// Read the authenticated account IDs and token without retaining the password.
    pub fn session(response: &HttpResponse) -> Result<EmbyAuth, ProviderError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct User {
            id: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Authentication {
            user: User,
            server_id: String,
            access_token: String,
        }
        let auth: Authentication = decode(response)?;
        if auth.user.id.is_empty() || auth.server_id.is_empty() || auth.access_token.is_empty() {
            return Err(invalid_response());
        }
        Ok(EmbyAuth::Session {
            user_id: auth.user.id,
            server_id: auth.server_id,
            token: Secret::new(auth.access_token),
        })
    }

    /// Fetch the name advertised by the server.
    pub fn server_info(&self, token: &Secret) -> HttpRequest {
        self.request(
            self.endpoint(&["System", "Info", "Public"], &[]),
            Some(token),
        )
    }

    /// The advertised name if the server includes one.
    pub fn server_name(response: &HttpResponse) -> Result<Option<String>, ProviderError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "PascalCase")]
        struct Info {
            server_name: Option<String>,
        }
        Ok(decode::<Info>(response)?
            .server_name
            .filter(|name| !name.trim().is_empty()))
    }
}

fn invalid_response() -> ProviderError {
    ProviderError::InvalidBody("invalid Emby response".into())
}

fn decode<T: serde::de::DeserializeOwned>(response: &HttpResponse) -> Result<T, ProviderError> {
    if !response.is_success() {
        return Err(ProviderError::HttpStatus(response.status));
    }
    serde_json::from_str(&response.text()).map_err(|_| invalid_response())
}
