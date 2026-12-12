#!/usr/bin/env bash
# Boundary gate: 0-core crates are the shared, platform-free substrate. None may depend on
# persistence, tenancy, or an app's platform kernel — those belong in app-side adapter crates
# (see README: the core/adapter split). This keeps the published cores reusable by any app and by
# external consumers.
set -euo pipefail

# Dependency crate names that must never appear in a 0-core crate's manifest.
forbidden='sqlx|diesel|sea-orm|tokio-postgres|rusqlite|platform-kernel'

fail=0
shopt -s nullglob
for toml in crates/*/Cargo.toml; do
    # Match a dependency line: `<name> = ...` or `<name>.workspace = true`, ignoring comments.
    if hits=$(grep -nE "^[[:space:]]*(${forbidden})([[:space:]]*=|\.)" "$toml"); then
        echo "BOUNDARY VIOLATION in ${toml}:"
        echo "${hits}"
        fail=1
    fi
done

if [ "${fail}" -ne 0 ]; then
    echo
    echo "0-core crates must stay platform-free. Move persistence/tenancy/kernel wiring into an"
    echo "app-side adapter crate that depends on the core and implements its ports."
    exit 1
fi

echo "core boundary OK: no persistence/tenancy/kernel deps in shared crates."
