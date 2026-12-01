//! Snov.io API client for Laravel for Rust: domain search, email finder and verifier,
//! prospects, lists, technology checker and drip campaigns.
//!
//! Every call carries an OAuth client-credentials bearer token, minted once and cached until
//! shortly before it expires.

use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::client::{self, PendingRequest};
use serde_json::{Map, Value, json};

/// Package config, read from `SNOV_*` env vars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnovConfig {
    /// `SNOV_CLIENT_ID`.
    pub client_id: Option<String>,
    /// `SNOV_CLIENT_SECRET`.
    pub client_secret: Option<String>,
    /// `SNOV_BASE_URL`, default `https://api.snov.io/v1`.
    pub base_url: String,
}

impl Default for SnovConfig {
    fn default() -> Self {
        Self {
            client_id: None,
            client_secret: None,
            base_url: "https://api.snov.io/v1".into(),
        }
    }
}

/// A failed call: missing config, a non-2xx answer, or a transport failure.
#[derive(Debug)]
pub enum SnovError {
    Config(&'static str),
    Api { status: u16, message: String },
    Http(client::Error),
}

impl fmt::Display for SnovError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(message) => f.write_str(message),
            Self::Api { status, message } => write!(f, "Snov.io API error ({status}): {message}"),
            Self::Http(error) => write!(f, "Snov.io request failed: {error}"),
        }
    }
}

impl std::error::Error for SnovError {}

pub type Result<T> = std::result::Result<T, SnovError>;

/// Thin client for the Snov.io REST API.
#[derive(Debug, Default)]
pub struct Snov {
    config: SnovConfig,
    // ponytail: per-process token cache; move to laravel cache if processes must share it.
    token: Mutex<Option<(String, Instant)>>,
}

impl Snov {
    #[must_use]
    pub fn new(config: SnovConfig) -> Self {
        Self {
            config,
            token: Mutex::default(),
        }
    }

    fn base_url(&self) -> &str {
        self.config.base_url.trim_end_matches('/')
    }

    /// The OAuth access token, minted once and cached.
    ///
    /// # Errors
    ///
    /// When the credentials are missing or rejected.
    ///
    /// # Panics
    ///
    /// When the token lock is poisoned.
    pub async fn access_token(&self) -> Result<String> {
        if let Some((token, expires)) = self.token.lock().expect("token lock").clone()
            && Instant::now() < expires
        {
            return Ok(token);
        }
        let (Some(id), Some(secret)) = (
            self.config.client_id.as_deref().filter(|s| !s.is_empty()),
            self.config
                .client_secret
                .as_deref()
                .filter(|s| !s.is_empty()),
        ) else {
            return Err(SnovError::Config(
                "snov client_id and client_secret are not configured.",
            ));
        };
        let request = PendingRequest::new()
            .accept_json()
            .post(format!("{}/oauth/access_token", self.base_url()))
            .json(json!({ "grant_type": "client_credentials", "client_id": id, "client_secret": secret }));
        let data = send(request).await?;
        let token = data["access_token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .ok_or_else(|| SnovError::Api {
                status: 200,
                message: error_message(&data, "Snov.io returned no access token."),
            })?
            .to_owned();
        let lifetime = data["expires_in"]
            .as_u64()
            .or_else(|| data["expires_in"].as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(3600);
        let ttl = Duration::from_secs(lifetime.saturating_sub(60).max(60));
        *self.token.lock().expect("token lock") = Some((token.clone(), Instant::now() + ttl));
        Ok(token)
    }

    async fn http(&self) -> Result<PendingRequest> {
        Ok(PendingRequest::new()
            .base_url(self.base_url())
            .token(self.access_token().await?)
            .accept_json())
    }

    /// # Errors
    ///
    /// See [`SnovError`].
    pub async fn get(&self, uri: &str, query: Value) -> Result<Value> {
        let request = self.http().await?.get(uri);
        send(match query {
            Value::Object(map) if !map.is_empty() => request.query(map),
            _ => request,
        })
        .await
    }

    /// # Errors
    ///
    /// See [`SnovError`].
    pub async fn post(&self, uri: &str, body: Value) -> Result<Value> {
        send(self.http().await?.post(uri).json(body)).await
    }

    #[must_use]
    pub fn domains(&self) -> Domains<'_> {
        Domains(self)
    }

    #[must_use]
    pub fn emails(&self) -> Emails<'_> {
        Emails(self)
    }

    #[must_use]
    pub fn prospects(&self) -> Prospects<'_> {
        Prospects(self)
    }

    #[must_use]
    pub fn lists(&self) -> Lists<'_> {
        Lists(self)
    }

    #[must_use]
    pub fn technology(&self) -> Technology<'_> {
        Technology(self)
    }

    #[must_use]
    pub fn campaigns(&self) -> Campaigns<'_> {
        Campaigns(self)
    }
}

async fn send(request: PendingRequest) -> Result<Value> {
    let response = request.send().await.map_err(SnovError::Http)?;
    let body: Value = response.json().unwrap_or(Value::Null);
    if response.failed() {
        let fallback = response.text();
        return Err(SnovError::Api {
            status: response.status().as_u16(),
            message: error_message(&body, &fallback),
        });
    }
    Ok(if body.is_null() { json!({}) } else { body })
}

fn error_message(body: &Value, fallback: &str) -> String {
    ["message", "error_description", "error"]
        .iter()
        .find_map(|key| body[key].as_str())
        .map_or_else(|| fallback.to_owned(), str::to_owned)
}

/// Drop `null` values.
fn compact(value: Value) -> Value {
    let map: Map<String, Value> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Value::Object(map)
}

/// Domain search.
pub struct Domains<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Domains<'_> {
    /// `type`: `all`, `personal` or `generic`. Page with `last_id`.
    pub async fn search(
        &self,
        domain: &str,
        kind: &str,
        limit: u32,
        last_id: u64,
    ) -> Result<Value> {
        self.0
            .post(
                "/get-domain-emails-with-info",
                json!({ "domain": domain, "type": kind, "limit": limit, "lastId": last_id }),
            )
            .await
    }
    pub async fn count(&self, domain: &str) -> Result<Value> {
        self.0
            .post("/get-domain-emails-count", json!({ "domain": domain }))
            .await
    }
}

/// Email finder and verifier.
pub struct Emails<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Emails<'_> {
    pub async fn find(&self, first_name: &str, last_name: &str, domain: &str) -> Result<Value> {
        self.0
            .post(
                "/get-emails-from-names",
                json!({ "firstName": first_name, "lastName": last_name, "domain": domain }),
            )
            .await
    }
    pub async fn verify<S: AsRef<str>>(&self, emails: &[S]) -> Result<Value> {
        let emails: Vec<&str> = emails.iter().map(AsRef::as_ref).collect();
        self.0
            .post(
                "/get-emails-verification-status",
                json!({ "emails": emails }),
            )
            .await
    }
}

/// Prospect profiles.
pub struct Prospects<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Prospects<'_> {
    pub async fn find(&self, email: &str) -> Result<Value> {
        self.0
            .post("/get-prospect-by-email", json!({ "email": email }))
            .await
    }
    pub async fn add_to_list(
        &self,
        email: &str,
        first_name: Option<&str>,
        last_name: Option<&str>,
        list_id: Option<&str>,
    ) -> Result<Value> {
        let body = compact(
            json!({ "email": email, "firstName": first_name, "lastName": last_name, "listId": list_id }),
        );
        self.0.post("/add-prospect-to-list", body).await
    }
}

/// Prospect lists.
pub struct Lists<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Lists<'_> {
    pub async fn all(&self) -> Result<Value> {
        self.0.get("/get-user-lists", Value::Null).await
    }
    pub async fn prospects(&self, list_id: &str, page: u32, per_page: u32) -> Result<Value> {
        self.0
            .post(
                "/prospect-list",
                json!({ "listId": list_id, "page": page, "perPage": per_page }),
            )
            .await
    }
}

/// Technology checker.
pub struct Technology<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Technology<'_> {
    pub async fn check(&self, domain: &str) -> Result<Value> {
        self.0
            .post("/get-technology-checker", json!({ "domain": domain }))
            .await
    }
}

/// Drip campaigns.
pub struct Campaigns<'a>(&'a Snov);

#[allow(clippy::missing_errors_doc)]
impl Campaigns<'_> {
    pub async fn all(&self) -> Result<Value> {
        self.0.get("/get-user-campaigns", Value::Null).await
    }
    pub async fn emails(&self, campaign_id: &str) -> Result<Value> {
        self.0
            .get("/get-emails-from-campaign", json!({ "id": campaign_id }))
            .await
    }
    pub async fn add_prospect(
        &self,
        campaign_id: &str,
        email: &str,
        first_name: Option<&str>,
        last_name: Option<&str>,
    ) -> Result<Value> {
        let body = compact(json!({
            "campaignId": campaign_id, "email": email, "firstName": first_name, "lastName": last_name,
        }));
        self.0.post("/add-prospect-to-email-campaign", body).await
    }
}

/// Reads `SNOV_*` env vars and registers a shared [`Snov`] client.
pub struct SnovServiceProvider;

impl ServiceProvider for SnovServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(SnovConfig {
            client_id: env.get("SNOV_CLIENT_ID"),
            client_secret: env.get("SNOV_CLIENT_SECRET"),
            base_url: env
                .get("SNOV_BASE_URL")
                .unwrap_or_else(|| SnovConfig::default().base_url),
        });
    }

    fn register(&self, app: &mut Registrar) {
        let config = app.config().section::<SnovConfig>().clone();
        app.instance(Snov::new(config));
    }
}
