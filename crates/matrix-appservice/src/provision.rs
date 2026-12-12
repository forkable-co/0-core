//! Outbound provisioning: mint a user's Matrix account (and set their display name) ahead of time, so
//! they are immediately messageable — visible in the directory and DM-able — before they ever open the
//! chat themselves. Acts as the application service (the `as_token`), registering the user and then
//! masquerading as them (`?user_id=`) to set their profile.
//!
//! When the user's localpart is their SSO subject (e.g. a UUID) covered *non-exclusively* by the
//! registration's user namespace, the account pre-created here is the very same account the user later
//! logs into via SSO.

use crate::{Config, Error, Result};

/// A thin outbound client to the homeserver, authenticated as the appservice.
pub struct Provisioner {
    config: Config,
    http: reqwest::Client,
}

impl Provisioner {
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            config,
            http: reqwest::Client::new(),
        }
    }

    /// The fully-qualified Matrix id for a localpart on this server.
    #[must_use]
    pub fn mxid(&self, localpart: &str) -> String {
        format!("@{}:{}", localpart, self.config.server_name)
    }

    /// The public homeserver base URL browsers reach (vs the internal `homeserver_url` used here).
    #[must_use]
    pub fn public_homeserver(&self) -> String {
        format!("https://{}", self.config.server_name)
    }

    /// Mint a Matrix access token for a namespaced user, acting as the appservice — so the host app can
    /// hand a logged-in user a ready Matrix session without a second login. The account must exist
    /// (`ensure_user` first). Returns `(user_id, access_token, device_id)`.
    ///
    /// # Errors
    /// [`Error::Http`] / [`Error::Homeserver`] if the homeserver rejects the login.
    pub async fn login_as(
        &self,
        localpart: &str,
        device_id: Option<&str>,
    ) -> Result<(String, String, String)> {
        let base = self.config.homeserver_url.trim_end_matches('/');
        let mut body = serde_json::json!({
            "type": "m.login.application_service",
            "identifier": { "type": "m.id.user", "user": localpart },
        });
        // A stable per-browser device id keeps one Matrix device per client instead of minting a new
        // one each call (which churns sessions and strands the client's local store).
        if let Some(d) = device_id.filter(|d| !d.is_empty()) {
            body["device_id"] = serde_json::Value::String(d.to_string());
        }
        let resp = self
            .http
            .post(format!("{base}/_matrix/client/v3/login"))
            .bearer_auth(&self.config.as_token)
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Homeserver {
                status,
                body: body.chars().take(300).collect(),
            });
        }
        #[derive(serde::Deserialize)]
        struct LoginResp {
            access_token: String,
            user_id: String,
            #[serde(default)]
            device_id: String,
        }
        let d: LoginResp = resp.json().await?;
        Ok((d.user_id, d.access_token, d.device_id))
    }

    /// Establish the user's cross-signing identity server-side and return the custodiable
    /// `SecretsBundle` (JSON) for the caller to seal and store. Acts as the user via an appservice
    /// login, publishes a fresh master/self/user-signing identity to the homeserver, then retires the
    /// ephemeral session. This is the server-side equivalent of the browser "setup" step: because a
    /// first-time cross-signing upload needs no interactive auth (MSC3967) and the homeserver does not
    /// verify the uploaded signatures, the appservice can mint the identity directly — so a user's
    /// device comes up verified on first link with no IT-assisted browser setup.
    ///
    /// Idempotency is the CALLER's responsibility: only call when the user has no identity yet (a
    /// second upload would require interactive auth and be rejected). Guard on custody presence.
    ///
    /// # Errors
    /// [`Error::Http`] / [`Error::Homeserver`] if the login or the key upload fails.
    pub async fn establish_cross_signing(&self, localpart: &str) -> Result<String> {
        let base = self.config.homeserver_url.trim_end_matches('/');
        let (user_id, token, _device) = self.login_as(localpart, None).await?;
        let boot =
            crate::crosssigning::build(&user_id).map_err(|e| Error::Crypto(e.to_string()))?;

        // 1. Publish the cross-signing identity (first-time upload: no UIA).
        let resp = self
            .http
            .post(format!(
                "{base}/_matrix/client/v3/keys/device_signing/upload"
            ))
            .bearer_auth(&token)
            .json(&boot.upload)
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            let _ = self.logout(&token).await;
            return Err(Error::Homeserver {
                status: status.as_u16(),
                body: body.chars().take(300).collect(),
            });
        }

        // 2. Set up key backup (best-effort): create the version and custody its private key, so a
        // later device restores history silently. If it can't be created, fall back to a
        // cross-signing-only bundle — linking still works, just without history recovery.
        let bundle = match self
            .create_backup_version(base, &token, &boot.backup_auth_data)
            .await
        {
            Some(version) => boot.bundle(&version),
            None => boot.bundle_without_backup(),
        };

        // Retire the ephemeral broker session (keys are account-level, so logout does not unpublish).
        let _ = self.logout(&token).await;
        Ok(bundle)
    }

    /// Establish a key-backup for a user who already has a cross-signing identity, given their master
    /// cross-signing seed (read from the custodied bundle). Returns `(version, backup_key_b64)` for the
    /// caller to inject into the stored bundle, or `None` if a backup already exists.
    ///
    /// # Errors
    /// [`Error::Http`] / [`Error::Homeserver`] if the login fails, [`Error::Crypto`] if keygen fails.
    pub async fn establish_backup(
        &self,
        localpart: &str,
        master_seed: &[u8; 32],
    ) -> Result<Option<(String, String)>> {
        let base = self.config.homeserver_url.trim_end_matches('/');
        let (user_id, token, _device) = self.login_as(localpart, None).await?;
        let setup = crate::crosssigning::build_backup(&user_id, master_seed)
            .map_err(|e| Error::Crypto(e.to_string()))?;
        let version = self
            .create_backup_version(base, &token, &setup.auth_data)
            .await;
        let _ = self.logout(&token).await;
        Ok(version.map(|v| (v, setup.key_b64)))
    }

    /// Create a key-backup version if the user has none, returning its id. Best-effort: returns `None`
    /// on any failure, or if a backup already exists (we must never clobber a version whose private key
    /// we do not hold).
    async fn create_backup_version(
        &self,
        base: &str,
        token: &str,
        auth_data: &serde_json::Value,
    ) -> Option<String> {
        let existing = self
            .http
            .get(format!("{base}/_matrix/client/v3/room_keys/version"))
            .bearer_auth(token)
            .send()
            .await;
        if let Ok(r) = existing
            && r.status().is_success()
        {
            return None;
        }
        let resp = self
            .http
            .post(format!("{base}/_matrix/client/v3/room_keys/version"))
            .bearer_auth(token)
            .json(&serde_json::json!({
                "algorithm": crate::crosssigning::BACKUP_ALGORITHM,
                "auth_data": auth_data,
            }))
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        #[derive(serde::Deserialize)]
        struct VersionResp {
            version: String,
        }
        resp.json::<VersionResp>().await.ok().map(|v| v.version)
    }

    /// Invalidate an access token / device (best-effort session cleanup).
    async fn logout(&self, token: &str) -> Result<()> {
        let base = self.config.homeserver_url.trim_end_matches('/');
        self.http
            .post(format!("{base}/_matrix/client/v3/logout"))
            .bearer_auth(token)
            .send()
            .await?;
        Ok(())
    }

    /// Download the bytes behind an `mxc://server/mediaId` reference, acting as the appservice, so the
    /// bytes of a message attachment can be copied into the host app's own store. Uses the
    /// authenticated media endpoint (modern homeservers refuse the unauthenticated `/media/v3` path).
    /// Returns the raw bytes and the response `Content-Type`.
    ///
    /// # Errors
    /// [`Error::Media`] if `mxc` is malformed, [`Error::Http`]/[`Error::Homeserver`] if the fetch fails.
    pub async fn download_media(&self, mxc: &str) -> Result<(Vec<u8>, String)> {
        let rest = mxc
            .strip_prefix("mxc://")
            .ok_or_else(|| Error::Media(format!("not an mxc uri: {mxc}")))?;
        let (server, media_id) = rest
            .split_once('/')
            .ok_or_else(|| Error::Media(format!("malformed mxc uri: {mxc}")))?;
        let base = self.config.homeserver_url.trim_end_matches('/');
        let resp = self
            .http
            .get(format!(
                "{base}/_matrix/client/v1/media/download/{server}/{media_id}"
            ))
            .bearer_auth(&self.config.as_token)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Homeserver {
                status,
                body: body.chars().take(300).collect(),
            });
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = resp.bytes().await?.to_vec();
        Ok((bytes, content_type))
    }

    /// Ensure the user exists and carries `display_name`. Idempotent: an already-registered user is
    /// fine (the homeserver answers `M_USER_IN_USE`), and the display name is then (re)asserted.
    ///
    /// # Errors
    /// Returns [`Error::Http`] / [`Error::Homeserver`] if the homeserver call fails for a reason other
    /// than the user already existing. Callers in an invite flow should treat this as non-fatal.
    pub async fn ensure_user(&self, localpart: &str, display_name: Option<&str>) -> Result<()> {
        let base = self.config.homeserver_url.trim_end_matches('/');

        // 1. Register as the appservice. `inhibit_login` — we only need the account to exist.
        //
        // `password: "*"` is an ACTIVATION sentinel, not a usable credential. Some homeservers (e.g.
        // tuwunel) mark a deactivated account by an EMPTY stored password and reject any login (incl.
        // the SSO callback) for it. A plain appservice registration leaves the password empty, so a
        // user we pre-create for the chat dock would read as deactivated and could never do the
        // OIDC/SSO step-up a device-link flow needs. Matching the homeserver's own SSO
        // auto-registration sentinel keeps such accounts active. (It is never a real password: SSO is
        // the only interactive login.)
        let reg = self
            .http
            .post(format!("{base}/_matrix/client/v3/register"))
            .bearer_auth(&self.config.as_token)
            .json(&serde_json::json!({
                "type": "m.login.application_service",
                "username": localpart,
                "password": "*",
                "inhibit_login": true,
            }))
            .send()
            .await?;
        if !reg.status().is_success() {
            let status = reg.status().as_u16();
            let body = reg.text().await.unwrap_or_default();
            // Already-registered is the expected idempotent case; anything else is a real failure.
            if !body.contains("M_USER_IN_USE") {
                return Err(Error::Homeserver {
                    status,
                    body: body.chars().take(300).collect(),
                });
            }
        }

        // 2. Set the display name, masquerading as the user via `?user_id=`. Only when we HAVE a real
        // name — never stamp the raw subject/UUID as a display name (worse than leaving it unset and
        // overwrites a good name on every reconnect).
        let Some(display_name) = display_name.filter(|n| !n.is_empty() && *n != localpart) else {
            return Ok(());
        };
        let mxid = self.mxid(localpart);
        let enc = enc(&mxid);
        let resp = self
            .http
            .put(format!(
                "{base}/_matrix/client/v3/profile/{enc}/displayname?user_id={enc}"
            ))
            .bearer_auth(&self.config.as_token)
            .json(&serde_json::json!({ "displayname": display_name }))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let body = resp.text().await.unwrap_or_default();
            return Err(Error::Homeserver {
                status,
                body: body.chars().take(300).collect(),
            });
        }
        Ok(())
    }
}

/// Minimal percent-encoding for a Matrix id used in a path segment / query value: the `@` and `:` that
/// every mxid contains. The rest of an mxid (hex, hyphens, dots) is URL-safe.
fn enc(mxid: &str) -> String {
    mxid.replace('@', "%40").replace(':', "%3A")
}
