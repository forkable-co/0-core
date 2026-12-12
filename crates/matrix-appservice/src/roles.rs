//! Role addressing — "message the on-call GP", resolved to whoever holds the role *now*.
//!
//! A duty role (on-call GP, triage nurse, duty pharmacist) is owned by *whoever is assigned now*, not
//! a fixed person. In Matrix terms each role is a **room alias** this appservice owns, e.g.
//! `#on-call-gp:example.org`. When a client resolves or messages that alias, the appservice resolves
//! it — at that moment — to the current holder(s) and stamps the resolved identity onto the delivery.
//!
//! This module defines the port ([`RoleAliasResolver`]) and a static test double. The real
//! implementation that reads a roster is supplied by the consuming app (it lives wherever the
//! appservice is composed with the platform), so this crate stays dependency-light.

use std::collections::BTreeMap;

/// A duty role, named by the localpart of its room alias (the bit before the `:server`).
///
/// e.g. the alias `#on-call-gp:example.org` has role key `on-call-gp`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoleKey(pub String);

impl RoleKey {
    /// Build the role key from a full room alias, if it belongs to this appservice.
    ///
    /// Returns `None` for an alias that isn't a `#<role>:<server_name>` we own.
    #[must_use]
    pub fn from_alias(alias: &str, server_name: &str) -> Option<Self> {
        let rest = alias.strip_prefix('#')?;
        let (local, server) = rest.split_once(':')?;
        (server == server_name && !local.is_empty()).then(|| RoleKey(local.to_owned()))
    }

    /// The full room alias for this role on the given server.
    #[must_use]
    pub fn to_alias(&self, server_name: &str) -> String {
        format!("#{}:{}", self.0, server_name)
    }
}

/// A Matrix user id, e.g. `@jbloggs:example.org`. Opaque here.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(pub String);

/// Resolves a duty role to the user(s) currently holding it.
///
/// Implementations consult the live roster. Resolution happens *per message*, so a handover at midday
/// routes the next message to the incoming holder with no alias change. Async because a real resolver
/// typically queries a roster over a database.
#[async_trait::async_trait]
pub trait RoleAliasResolver: Send + Sync {
    /// The users currently holding `role`. Empty means nobody is on — the caller surfaces that to the
    /// sender rather than silently dropping the message.
    async fn current_holders(&self, role: &RoleKey) -> Vec<UserId>;
}

/// A fixed-mapping resolver for tests and local dev — maps each role to a static set of users.
///
/// The production resolver instead queries a roster; this exists so the appservice and its routing
/// can be exercised without the whole platform wired up.
#[derive(Clone, Debug, Default)]
pub struct StaticRoleResolver {
    holders: BTreeMap<RoleKey, Vec<UserId>>,
}

impl StaticRoleResolver {
    /// Assign `users` as the current holders of `role`.
    #[must_use]
    pub fn with(mut self, role: &str, users: &[&str]) -> Self {
        self.holders.insert(
            RoleKey(role.to_owned()),
            users.iter().map(|u| UserId((*u).to_owned())).collect(),
        );
        self
    }
}

#[async_trait::async_trait]
impl RoleAliasResolver for StaticRoleResolver {
    async fn current_holders(&self, role: &RoleKey) -> Vec<UserId> {
        self.holders.get(role).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alias_round_trips_through_role_key() {
        let key = RoleKey::from_alias("#on-call-gp:example.org", "example.org").unwrap();
        assert_eq!(key, RoleKey("on-call-gp".to_owned()));
        assert_eq!(key.to_alias("example.org"), "#on-call-gp:example.org");
    }

    #[test]
    fn rejects_foreign_or_malformed_aliases() {
        // Wrong server — not ours.
        assert!(RoleKey::from_alias("#on-call-gp:other.nz", "example.org").is_none());
        // Not an alias.
        assert!(RoleKey::from_alias("on-call-gp", "example.org").is_none());
        // Empty localpart.
        assert!(RoleKey::from_alias("#:example.org", "example.org").is_none());
    }

    #[tokio::test]
    async fn static_resolver_returns_current_holders() {
        let resolver = StaticRoleResolver::default()
            .with("on-call-gp", &["@drwho:example.org"])
            .with(
                "triage-nurse",
                &["@nurse1:example.org", "@nurse2:example.org"],
            );

        assert_eq!(
            resolver
                .current_holders(&RoleKey("on-call-gp".to_owned()))
                .await,
            vec![UserId("@drwho:example.org".to_owned())]
        );
        assert_eq!(
            resolver
                .current_holders(&RoleKey("triage-nurse".to_owned()))
                .await
                .len(),
            2
        );
        // Nobody rostered for an unknown role.
        assert!(
            resolver
                .current_holders(&RoleKey("duty-pharmacist".to_owned()))
                .await
                .is_empty()
        );
    }
}
