//! The appservice **registration** — the contract the homeserver loads to trust and route to us.
//!
//! A Matrix homeserver is told about an application service via a registration file (YAML on the
//! homeserver side). It declares the shared tokens, the URL to push transactions to, the bot's sender
//! localpart, and the *namespaces* of users / room aliases / room ids the service is interested in (and
//! optionally claims exclusively). The homeserver then pushes us every event that touches a namespace
//! we registered.
//!
//! [`Registration::build`] produces the standard shape for a 0-suite messaging service:
//! - a **user namespace** `@<prefix>.*` — the service bot and any virtual users. Exclusive: nobody
//!   else may take these.
//! - a **shared user namespace** matching SSO-subject (UUID) localparts, so the service can
//!   pre-provision an account the user later logs into via SSO (the same account).
//! - a **room-alias namespace** `#<role>:<server>` for duty roles ([`crate::roles`]). Shared, so
//!   users can still create their own aliased rooms.

use serde::{Deserialize, Serialize};

/// One namespace entry: a regex over ids, and whether this service claims it exclusively.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Namespace {
    /// Exclusive namespaces may only be used by this appservice; non-exclusive merely means we are
    /// also interested (e.g. logging/search over a room we don't own).
    pub exclusive: bool,
    /// A regex matched against the full id (user id, room alias, or room id).
    pub regex: String,
}

impl Namespace {
    /// An exclusive namespace.
    #[must_use]
    pub fn exclusive(regex: impl Into<String>) -> Self {
        Self {
            exclusive: true,
            regex: regex.into(),
        }
    }

    /// A non-exclusive (shared) namespace — the appservice may act on these ids, but so may ordinary
    /// registration / SSO login.
    #[must_use]
    pub fn shared(regex: impl Into<String>) -> Self {
        Self {
            exclusive: false,
            regex: regex.into(),
        }
    }
}

/// The three namespace buckets a registration declares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Namespaces {
    #[serde(default)]
    pub users: Vec<Namespace>,
    #[serde(default)]
    pub aliases: Vec<Namespace>,
    #[serde(default)]
    pub rooms: Vec<Namespace>,
}

/// A Matrix application-service registration.
///
/// Field names match the on-disk registration the homeserver reads, so this serialises straight to the
/// file the homeserver loads. `as_token`/`hs_token` are secrets — a real generator writes the file with
/// tight permissions and never logs the tokens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Registration {
    /// Unique id for this appservice on the homeserver.
    pub id: String,
    /// URL the homeserver pushes transactions to (None = receive-only / push disabled).
    pub url: Option<String>,
    /// Secret this service presents to the homeserver.
    pub as_token: String,
    /// Secret the homeserver presents to this service on each transaction.
    pub hs_token: String,
    /// Localpart of the service bot user (`@<sender_localpart>:<server>`), the org-as-member bot.
    pub sender_localpart: String,
    /// The id/alias/room namespaces this service registers.
    pub namespaces: Namespaces,
    /// Opt in to the modern appservice transaction extensions (device lists, OTK counts, to-device —
    /// MSC3202/MSC4203) that E2EE rooms need so the bot-as-member can hold keys.
    #[serde(rename = "de.sorunome.msc2409.push_ephemeral", default)]
    pub push_ephemeral: bool,
}

impl Registration {
    /// Build a registration for `server_name` with freshly-supplied tokens.
    ///
    /// `id` is the appservice id, `sender_localpart` the org bot's localpart, and `virtual_user_prefix`
    /// the localpart prefix of the service's own virtual users (without the leading `@`). The user
    /// namespace `@<prefix>.*` is exclusive; a shared UUID-localpart namespace lets the service
    /// pre-provision SSO accounts; the alias namespace `#.*` is shared so duty-role aliases
    /// ([`crate::roles`]) resolve without blocking user-created rooms.
    #[must_use]
    pub fn build(
        id: impl Into<String>,
        sender_localpart: impl Into<String>,
        virtual_user_prefix: &str,
        server_name: &str,
        as_token: String,
        hs_token: String,
        push_url: String,
    ) -> Self {
        // NB: regexes match the *full* id. `\.` escapes the dots in the server name.
        let server = regex_escape(server_name);
        let prefix = regex_escape(virtual_user_prefix);
        Self {
            id: id.into(),
            url: Some(push_url),
            as_token,
            hs_token,
            sender_localpart: sender_localpart.into(),
            namespaces: Namespaces {
                users: vec![
                    Namespace::exclusive(format!(r"@{prefix}.*:{server}")),
                    // Staff users: localpart = SSO `sub` (a UUID). Non-exclusive, so the appservice can
                    // pre-provision the account at invite time AND the user can still log into the same
                    // account via SSO.
                    Namespace::shared(format!(
                        r"@[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}:{server}"
                    )),
                ],
                // Non-exclusive: the appservice resolves virtual duty-role aliases (#on-call-gp …) that
                // have no real room, but users must still be able to create their own aliased rooms — an
                // EXCLUSIVE #.* namespace reserves every alias and blocks room creation (M_EXCLUSIVE).
                aliases: vec![Namespace::shared(format!(r"#.*:{server}"))],
                rooms: vec![],
            },
            push_ephemeral: true,
        }
    }
}

/// Minimal regex escaping for the characters that occur in a Matrix server name or a localpart prefix
/// (dots, and the occasional port colon/hyphen/underscore). Not a general-purpose escaper.
fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '.' | ':' | '-' | '+') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Registration {
        Registration::build(
            "app-messaging",
            "app_bot",
            "app_",
            "example.org",
            "as-secret".to_owned(),
            "hs-secret".to_owned(),
            "http://localhost:8009/".to_owned(),
        )
    }

    #[test]
    fn registration_shapes_namespaces() {
        let reg = sample();
        assert_eq!(reg.sender_localpart, "app_bot");
        assert!(reg.push_ephemeral);
        assert_eq!(reg.namespaces.users.len(), 2);
        assert!(reg.namespaces.users[0].exclusive);
        assert_eq!(reg.namespaces.users[0].regex, r"@app_.*:example\.org");
        // Staff (uuid) users are shared, so SSO login into the pre-provisioned account is allowed.
        assert!(!reg.namespaces.users[1].exclusive);
        assert!(reg.namespaces.users[1].regex.contains("[0-9a-f]"));
    }

    #[test]
    fn registration_round_trips_through_json() {
        // JSON stands in for the YAML the homeserver loads; serde field names are what matter.
        let reg = sample();
        let json = serde_json::to_string(&reg).unwrap();
        let back: Registration = serde_json::from_str(&json).unwrap();
        assert_eq!(reg, back);
    }
}
