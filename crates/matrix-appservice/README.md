# matrix-appservice

A reusable [Matrix](https://matrix.org) **application-service** substrate for the
[0 suite](https://github.com/forkable-co/0-core). It provides the generic, app-agnostic mechanics for
running secure in-app messaging beside a stock homeserver (e.g. tuwunel) with stock clients:

- the **application-service HTTP surface** the homeserver pushes transactions to and queries
  aliases/users on (`http`);
- **account provisioning** — register a user, mint a session as that user via
  `m.login.application_service`, set a display name, download media (`provision`);
- **server-side cross-signing + key-backup bootstrap** so a user's device comes up verified and
  restores history with no interactive setup — the "org-as-member" custody model (`crosssigning`);
- **role addressing** — a message to a duty-role alias resolves, at send time, to whoever holds the
  role now, via the `RoleAliasResolver` port (`roles`);
- the homeserver **registration** model (`registration`) and bounded transaction
  **de-duplication** (`dedup`).

App-specific behaviour — which events to act on, how to file them, the id scheme, how a role maps to a
roster — is injected through ports (`RoleAliasResolver`, `http::EventSink`), so this crate stays free
of any app's domain, persistence or tenancy.

Licensed under MPL-2.0.
