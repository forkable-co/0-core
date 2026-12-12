//! `matrix-appservice` — a reusable Matrix **application service** substrate for the 0 suite.
//!
//! Apps in the suite adopt the Matrix protocol for in-app messaging over a stock homeserver
//! (e.g. tuwunel) and stock clients (`matrix-rust-sdk` / Element X). This crate provides the generic,
//! app-agnostic mechanics that sit beside the homeserver as a Matrix application service:
//!
//! - the **application-service HTTP surface** ([`http`]) the homeserver pushes transactions to and
//!   queries aliases/users on;
//! - **account provisioning** ([`provision`]) — register a user, mint a session as that user
//!   (`m.login.application_service`), set a display name, download media;
//! - **server-side cross-signing + key-backup bootstrap** ([`crosssigning`]) so a user's device
//!   comes up verified and restores history with no interactive setup — the "org-as-member" custody
//!   model;
//! - **role addressing** ([`roles`]) — a message to a duty-role alias resolves, at send time, to
//!   whoever currently holds the role, via the [`roles::RoleAliasResolver`] port;
//! - the **registration** ([`registration`]) the homeserver loads, and bounded transaction
//!   **de-duplication** ([`dedup`]).
//!
//! An application service is the Matrix-sanctioned extension seam: it registers *namespaces* of
//! users / room aliases / room ids ([`registration`]), the homeserver pushes it the events it is
//! "interested" in ([`transaction`]), and it may create rooms, resolve aliases lazily, and inject
//! events.
//!
//! **App-specific behaviour is injected, never baked in.** Which events to act on and how to file
//! them is a [`http::EventSink`] the app supplies; how a duty role maps to current holders is a
//! [`roles::RoleAliasResolver`] the app supplies. Custom event payloads, clinical/record filing,
//! identity schemes, persistence and tenancy all live in the consuming app, so this crate stays a
//! pure, platform-free substrate.
//!
//! **Trust model — org-as-member.** The deployment's service bot is a legitimate member of every
//! room, holding the room keys, so the org can act (search, audit, file) while E2EE stays on. See
//! [`crosssigning`] for the server-side identity/backup bootstrap that makes this work.

pub mod crosssigning;
pub mod dedup;
pub mod http;
pub mod provision;
pub mod registration;
pub mod roles;
pub mod transaction;

/// Errors surfaced by the appservice seam.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A homeserver transaction carried a token that did not match the configured `hs_token`.
    #[error("transaction authentication failed")]
    BadToken,
    /// A role alias was not one this appservice owns, or resolved to nobody currently holding it.
    #[error("role alias {0:?} did not resolve to any current member")]
    UnresolvedRole(String),
    /// A payload could not be (de)serialised.
    #[error("serialisation: {0}")]
    Serde(#[from] serde_json::Error),

    /// An outbound call to the homeserver failed (provisioning a user / setting a display name).
    #[error("homeserver request: {0}")]
    Http(#[from] reqwest::Error),

    /// The homeserver rejected an outbound call with a non-success status.
    #[error("homeserver responded {status}: {body}")]
    Homeserver { status: u16, body: String },

    /// A media reference could not be parsed or fetched.
    #[error("media: {0}")]
    Media(String),

    /// Cross-signing key generation failed (the OS CSPRNG was unavailable).
    #[error("cross-signing keygen: {0}")]
    Crypto(String),
}

/// Result alias for the crate.
pub type Result<T> = std::result::Result<T, Error>;

/// The appservice configuration, sourced from the environment at startup.
///
/// Tokens are the Matrix appservice shared secrets (`as_token` sent *by* this service to the
/// homeserver, `hs_token` expected *on* inbound transactions). They are secrets — never log them.
#[derive(Clone, Debug)]
pub struct Config {
    /// Base URL of the homeserver's client-server API (e.g. `https://matrix.example.org`).
    pub homeserver_url: String,
    /// Shared secret this service presents to the homeserver.
    pub as_token: String,
    /// Shared secret the homeserver presents on inbound transactions; we reject mismatches.
    pub hs_token: String,
    /// The server name this appservice lives on, e.g. `example.org` — used to build fully-qualified
    /// user ids and room aliases.
    pub server_name: String,
    /// Localpart prefix that marks this service's virtual users (without the leading `@`), e.g.
    /// `app_` → the namespace `@app_*`. The homeserver user-query answers "owned" for ids in it.
    pub virtual_user_prefix: String,
}

impl Config {
    /// Authenticate an inbound homeserver transaction by its `hs_token`.
    ///
    /// The homeserver appends `?access_token=<hs_token>` (newer: `Authorization: Bearer`) to every
    /// push. A mismatch means the request did not come from our homeserver — reject it.
    ///
    /// # Errors
    /// Returns [`Error::BadToken`] if `presented` is not the configured `hs_token`.
    pub fn check_hs_token(&self, presented: &str) -> Result<()> {
        // Constant-time comparison is a hardening TODO; a plain compare is fine for the scaffold and
        // unit tests.
        if presented == self.hs_token {
            Ok(())
        } else {
            Err(Error::BadToken)
        }
    }

    /// Build the config from the environment. Returns `None` if any required variable is unset, which
    /// the caller treats as "appservice disabled": `MSG_AS_HOMESERVER_URL`, `MSG_AS_TOKEN`,
    /// `MSG_AS_HS_TOKEN`, `MSG_AS_SERVER_NAME`. `MSG_AS_VIRTUAL_USER_PREFIX` is optional and defaults
    /// to `app_`.
    #[must_use]
    pub fn from_env() -> Option<Self> {
        Some(Self {
            homeserver_url: std::env::var("MSG_AS_HOMESERVER_URL").ok()?,
            as_token: std::env::var("MSG_AS_TOKEN").ok()?,
            hs_token: std::env::var("MSG_AS_HS_TOKEN").ok()?,
            server_name: std::env::var("MSG_AS_SERVER_NAME").ok()?,
            virtual_user_prefix: std::env::var("MSG_AS_VIRTUAL_USER_PREFIX")
                .unwrap_or_else(|_| "app_".to_owned()),
        })
    }
}

/// Run the appservice as a standalone service from environment config, with a static (empty) role
/// resolver and no event sink — enough for a smoke deploy. A consuming app instead builds the router
/// with its own resolver and sink and mounts it. Binds `MSG_AS_BIND` (default `127.0.0.1:8009`).
///
/// # Errors
/// Returns `InvalidInput` if the `MSG_AS_*` config is incomplete (see [`Config::from_env`]), and
/// otherwise propagates the server's bind/accept I/O errors.
pub async fn run() -> std::io::Result<()> {
    let Some(config) = Config::from_env() else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "appservice needs MSG_AS_HOMESERVER_URL/TOKEN/HS_TOKEN/SERVER_NAME",
        ));
    };
    let addr: std::net::SocketAddr = std::env::var("MSG_AS_BIND")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| std::net::SocketAddr::from(([127, 0, 0, 1], 8009)));
    let state = http::AppState {
        config: std::sync::Arc::new(config),
        resolver: std::sync::Arc::new(roles::StaticRoleResolver::default()),
        seen: dedup::Dedup::new(),
        sink: None,
    };
    http::serve(state, addr).await
}
