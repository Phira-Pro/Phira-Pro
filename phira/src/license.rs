mod device;
mod screen;

pub(crate) use screen::{management_label, request_management, Gate, Screen};

use crate::client::{self, Client, ErrorCode, SessionExpired};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::{DateTime, Utc};
use reqwest::{Client as HttpClient, Response, StatusCode};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{fs, io::Write, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::Mutex;

const TEST_CA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/license-test-ca.pem"));
const SERVER: &str = match option_env!("PHIRA_PRO_LICENSE_URL") {
    Some(url) => url,
    None => prpr::config::PRO_API_URL,
};
const PRODUCTION_KEY: &str = include_str!("license/production-key.txt");

fn signing_key() -> &'static str {
    option_env!("PHIRA_PRO_LICENSE_PUBLIC_KEY").unwrap_or(PRODUCTION_KEY).trim()
}

fn is_official_server() -> bool {
    client::api_url().trim_end_matches('/') == client::DEFAULT_API_URL
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Status,
    Redeem,
    Bind,
    Unbind,
    Pair,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Redeem => "redeem",
            Self::Bind => "bind",
            Self::Unbind => "unbind",
            Self::Pair => "pair",
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    player: i32,
    account: String,
    device: String,
    devices: Vec<BoundDevice>,
    credential: Option<String>,
    pair_code: Option<String>,
}

impl Status {
    fn authorized(&self) -> bool {
        self.account == "active" && self.device == "bound"
    }
}

#[derive(Deserialize)]
struct BoundDevice {
    label: String,
    fingerprint: String,
    current: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedAuthorization {
    server: String,
    credential: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Claims {
    version: u8,
    player: i32,
    device_public_key: String,
    device_id: uuid::Uuid,
}

impl CachedAuthorization {
    fn path() -> Result<PathBuf> {
        Ok(PathBuf::from(crate::dir::root()?).join("pro-authorization.json"))
    }

    fn read() -> Option<Self> {
        let data = fs::read(Self::path().ok()?).ok()?;
        serde_json::from_slice(&data).ok()
    }

    fn verified(&self, player: i32, device: &device::Device) -> Result<()> {
        if self.server != SERVER {
            bail!("This authorization belongs to another server");
        }
        let (claims, signature) = self.credential.split_once('.').context("Invalid signed authorization")?;
        let claims = URL_SAFE_NO_PAD.decode(claims)?;
        let signature = URL_SAFE_NO_PAD.decode(signature)?;
        let public_key = URL_SAFE_NO_PAD.decode(signing_key())?;
        UnparsedPublicKey::new(&ED25519, public_key).verify(&claims, &signature)
            .map_err(|_| anyhow::anyhow!("Invalid device authorization signature"))?;
        let claims: Claims = serde_json::from_slice(&claims)?;
        if claims.version != 1 || claims.player != player || claims.device_public_key != device.public_key() || claims.device_id.is_nil() {
            bail!("This authorization belongs to another account or device");
        }
        Ok(())
    }

    fn save(&self) -> Result<()> {
        let path = Self::path()?;
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().context("Authorization directory unavailable")?)?;
        serde_json::to_writer(&mut temp, self)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    fn clear() -> Result<()> {
        match fs::remove_file(Self::path()?) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    token: String,
    expires_at: DateTime<Utc>,
}

#[derive(Debug)]
enum Failure {
    Unavailable,
    LoginExpired,
    Code(String),
    Local(anyhow::Error),
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        if error.downcast_ref::<SessionExpired>().is_some()
            || error.downcast_ref::<ErrorCode>().is_some_and(|code| *code == ErrorCode::UNAUTHENTICATED || *code == ErrorCode::EXPIRED)
        {
            Self::LoginExpired
        } else if error.downcast_ref::<reqwest::Error>().is_some_and(|error| error.is_timeout() || error.is_connect() || error.is_request()) {
            Self::Unavailable
        } else {
            Self::Local(error)
        }
    }
}

struct Api {
    http: HttpClient,
    device: Arc<device::Device>,
    token: Mutex<Option<(i32, Token)>>,
}

impl Api {
    fn new(device: Arc<device::Device>) -> Result<Self> {
        let mut builder = HttpClient::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(7));
        if !TEST_CA.is_empty() {
            builder = builder.no_proxy().tls_certs_only([reqwest::Certificate::from_pem(TEST_CA)?]);
        }
        Ok(Self { http: builder.build()?, device, token: Mutex::new(None) })
    }

    fn new_session(&self) -> Self {
        Self { http: self.http.clone(), device: Arc::clone(&self.device), token: Mutex::new(None) }
    }

    async fn access(&self, player: i32) -> Result<String, Failure> {
        let mut saved = self.token.lock().await;
        if let Some((account, token)) = saved.as_ref() {
            if *account == player && token.expires_at > Utc::now() + chrono::TimeDelta::seconds(30) {
                return Ok(token.token.clone());
            }
        }
        if !is_official_server() {
            return Err(Failure::Code("official_account_required".into()));
        }
        let token = match self.exchange().await {
            Err(Failure::LoginExpired) => {
                tokio::time::timeout(Duration::from_secs(8), Client::refresh_tokens(false))
                    .await.map_err(|_| Failure::Unavailable)?
                    .map_err(Failure::from)?;
                self.exchange().await?
            }
            result => result?,
        };
        let value = token.token.clone();
        *saved = Some((player, token));
        Ok(value)
    }

    async fn exchange(&self) -> Result<Token, Failure> {
        let official = client::CLIENT_TOKEN.load_full().as_ref().clone().ok_or(Failure::LoginExpired)?;
        response(self.http.post(format!("{SERVER}/api/v1/auth/session")).bearer_auth(official)).await
    }

    async fn request(&self, player: i32, action: Action, code: Option<String>) -> Result<Outcome, Failure> {
        let token = self.access(player).await?;
        let result = self.perform(&token, player, action, code.clone()).await;
        if matches!(&result, Err(Failure::Code(code)) if code == "invalid_token") {
            *self.token.lock().await = None;
            let token = self.access(player).await?;
            return self.perform(&token, player, action, code).await;
        }
        result
    }

    async fn perform(&self, token: &str, player: i32, action: Action, code: Option<String>) -> Result<Outcome, Failure> {
        #[derive(Deserialize)]
        struct Challenge { nonce: String }
        let url = format!("{SERVER}/api/v1/license");
        let mut data = serde_json::to_value(&self.device.registration).map_err(anyhow::Error::from)?;
        data["action"] = json!(action.name());
        let challenge: Challenge = response(
            self.http.post(format!("{url}/challenge")).bearer_auth(token).json(&data)
        ).await?;
        let status: Status = response(self.http.post(format!("{url}/{}", action.name())).bearer_auth(token).json(&json!({
            "signature": self.device.sign(&challenge.nonce),
            "nonce": challenge.nonce,
            "code": code,
        }))).await?;
        if status.player != player {
            return Err(Failure::LoginExpired);
        }
        let authorization = if status.authorized() {
            let authorization = CachedAuthorization {
                server: SERVER.to_owned(),
                credential: status.credential.clone().context("Missing signed authorization")?,
            };
            authorization.verified(player, &self.device)?;
            Some(authorization)
        } else {
            None
        };
        Ok(Outcome { status, authorization })
    }
}

struct Outcome {
    status: Status,
    authorization: Option<CachedAuthorization>,
}

async fn response<T: serde::de::DeserializeOwned>(request: reqwest::RequestBuilder) -> Result<T, Failure> {
    let response: Response = request.send().await.map_err(|_| Failure::Unavailable)?;
    if response.status() == StatusCode::SERVICE_UNAVAILABLE || response.status().is_server_error() {
        return Err(Failure::Unavailable);
    }
    if !response.status().is_success() {
        #[derive(Deserialize)]
        struct Error { error: String }
        let error = response.json::<Error>().await.map_or_else(|_| "unexpected_response".to_owned(), |body| body.error);
        return Err(if error == "invalid_official_session" { Failure::LoginExpired } else { Failure::Code(error) });
    }
    response.json().await.map_err(|error| Failure::Local(error.into()))
}
