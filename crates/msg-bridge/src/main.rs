//! `msg-bridge` binary — the migration gateway, skeleton form.
//!
//! Brings up a `msg` [`Station`] with **no legacy adapters configured**, so it bridges nothing
//! yet — it exists to show the shape and to be the thing a real SOAP HMS-Online / `C:\HLINK`
//! file-drop adapter plugs into (see the crate docs and `docs/design.md` §8 #3). A real
//! deployment constructs `Bridge::new(station, <ingress>, <egress>, <directory>, <identities>)`
//! and runs its pump loops.

use msg_bridge::{Bridge, NoDirectory, NoIdentities, NullLegacy};
use msg_client::Station;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let station = Station::new(true).await?;

    // Wire the gateway with no-op legacy adapters: it is structurally complete but forwards
    // nothing until a real ingress/egress + directory + identity map are supplied.
    let bridge = Bridge::new(station, NullLegacy, NullLegacy, NoDirectory, NoIdentities);

    println!("msg-bridge up (skeleton)");
    println!("  msg node:        {:?}", bridge.station().peer().addr);
    println!(
        "  org identity:    {}",
        hex32(&bridge.station().org_pubkey())
    );
    println!(
        "  legacy adapters: none configured — bridging nothing (see crate docs, design §8 #3)"
    );
    println!("Ctrl-C to stop.");

    tokio::signal::ctrl_c().await?;
    println!("\nshutting down…");
    Ok(())
}

fn hex32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
