use std::time::Duration;

use prompthub_core::{
    commands::{
        settings::{settings_get, settings_update},
        sync::{sync_s3_test, sync_webdav_test},
    },
    error::{AppError, ErrorCode},
    models::Settings,
    services::sync::{
        ConnectionFailure, S3Config, WebDavConfig, is_storage_endpoint, same_storage_origin,
    },
    state::AppState,
};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    WebDav,
    S3,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Self::WebDav => "webdav",
            Self::S3 => "s3",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestOutcome {
    Connected,
    Invalid,
    Blocked,
    Denied,
    Redirect,
    Timeout,
    Failed,
}

/// A replacement exists only for this request. Stored secrets never enter a draft.
pub struct Draft {
    pub provider: Provider,
    pub endpoint: String,
    pub username: String,
    pub secret: String,
    pub region: String,
    pub bucket: String,
}

impl Draft {
    pub fn load(provider: Provider, settings: &Settings) -> Self {
        let saved = settings
            .sync
            .as_ref()
            .filter(|sync| sync.provider == provider.key());
        Self {
            provider,
            endpoint: saved
                .and_then(|sync| sync.endpoint.as_deref())
                .filter(|endpoint| is_storage_endpoint(endpoint))
                .unwrap_or_default()
                .to_owned(),
            username: saved
                .and_then(|sync| sync.username.clone())
                .unwrap_or_default(),
            secret: String::new(),
            region: saved
                .and_then(|sync| sync.region.clone())
                .unwrap_or_default(),
            bucket: saved
                .and_then(|sync| sync.bucket.clone())
                .unwrap_or_default(),
        }
    }

    fn valid(&self) -> bool {
        if !is_storage_endpoint(&self.endpoint)
            || self.secret.trim_start().starts_with("ENC::")
            || (!self.secret.is_empty() && self.secret.trim().is_empty())
        {
            return false;
        }
        match self.provider {
            Provider::WebDav => self.secret.is_empty() || !self.username.trim().is_empty(),
            Provider::S3 => {
                !self.region.trim().is_empty()
                    && !self.bucket.trim().is_empty()
                    && !self.username.trim().is_empty()
            }
        }
    }

    pub fn save(self, state: &AppState) -> Result<Settings, AppError> {
        if !self.valid() {
            return Err(AppError::validation("invalid storage preferences"));
        }
        let settings = settings_get(state)?;
        let mut sync = settings.sync.unwrap_or_default();
        // An omitted password keeps the sealed value in settings.update. Never
        // attach it to a different provider, destination or identity implicitly.
        if self.secret.is_empty()
            && settings.has_sync_password == Some(true)
            && (sync.provider != self.provider.key()
                || !sync
                    .endpoint
                    .as_deref()
                    .is_some_and(|saved| same_storage_origin(saved, &self.endpoint))
                || sync.username.as_deref().unwrap_or_default() != self.username)
        {
            return Err(AppError::unauthorized(
                "re-enter credentials for this account",
            ));
        }
        sync.provider = self.provider.key().into();
        sync.endpoint = Some(self.endpoint.trim().to_owned());
        sync.username = Some(self.username);
        sync.password = (!self.secret.is_empty()).then_some(self.secret);
        if self.provider == Provider::S3 {
            sync.region = Some(self.region.trim().to_owned());
            sync.bucket = Some(self.bucket.trim().to_owned());
        } else {
            sync.region = None;
            sync.bucket = None;
        }
        settings_update(&json!({"sync": sync}), state)
    }

    /// Only explicitly entered credentials are tested. A saved setting is not a
    /// test result, and a failed response is not a successful transport check.
    pub async fn test(self, state: &AppState, deadline: Duration) -> TestOutcome {
        if !self.valid()
            || (self.secret.is_empty()
                && (self.provider == Provider::S3 || !self.username.is_empty()))
        {
            return TestOutcome::Invalid;
        }
        let request = async {
            match self.provider {
                Provider::WebDav => {
                    sync_webdav_test(
                        WebDavConfig {
                            url: self.endpoint,
                            username: self.username,
                            password: self.secret,
                        },
                        state,
                    )
                    .await
                }
                Provider::S3 => {
                    sync_s3_test(
                        S3Config {
                            endpoint: self.endpoint,
                            region: self.region,
                            bucket: self.bucket,
                            access_key_id: self.username,
                            secret_access_key: self.secret,
                        },
                        state,
                    )
                    .await
                }
            }
        };
        match tokio::time::timeout(deadline, request).await {
            Err(_) => TestOutcome::Timeout,
            Ok(Err(error)) => match error.code {
                ErrorCode::SsrfBlocked => TestOutcome::Blocked,
                ErrorCode::Validation => TestOutcome::Invalid,
                ErrorCode::Timeout => TestOutcome::Timeout,
                _ => TestOutcome::Failed,
            },
            Ok(Ok(result)) => match result.failure {
                Some(ConnectionFailure::Denied) => TestOutcome::Denied,
                Some(ConnectionFailure::Redirect) => TestOutcome::Redirect,
                Some(ConnectionFailure::Timeout) => TestOutcome::Timeout,
                Some(ConnectionFailure::Network) => TestOutcome::Failed,
                None => TestOutcome::Connected,
            },
        }
    }
}
