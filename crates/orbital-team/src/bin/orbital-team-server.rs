//! The self-hosted Orbital team server. See docs/TEAMS.md.
//!
//! Settings (environment):
//!   ORBITAL_TEAM_DB                 database file (default ./orbital-team.db)
//!   ORBITAL_TEAM_BIND               address to listen on (default 127.0.0.1:8787)
//!   ORBITAL_TEAM_BOOTSTRAP_TOKEN    the token that allows creating a team (16+ characters);
//!                                   if not set, one is made and printed the first time only
//!   ORBITAL_TEAM_OPEN               set to 1 to let anyone create a team (rate limited, with
//!                                   per-team limits on members and storage)
//!
//! It speaks plain HTTP: put a reverse proxy with TLS in front of it.

use orbital_team::{
    crypto::random_bytes,
    server,
    store::{Limits, Store},
};
use std::path::Path;

fn fail(msg: impl std::fmt::Display) -> ! {
    eprintln!("orbital-team-server: {msg}");
    std::process::exit(1)
}

fn setting(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

#[tokio::main]
async fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("orbital-team-server {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!("{}", include_str!("help.txt"));
        return;
    }
    let db = setting("ORBITAL_TEAM_DB", "orbital-team.db");
    let bind = setting("ORBITAL_TEAM_BIND", "127.0.0.1:8787");
    let store = Store::open(Path::new(&db)).unwrap_or_else(|e| fail(format!("cannot open {db}: {e:?}")));

    match std::env::var("ORBITAL_TEAM_BOOTSTRAP_TOKEN") {
        Ok(t) if t.len() >= 16 => store.set_bootstrap(&t).unwrap_or_else(|e| fail(format!("{e:?}"))),
        Ok(_) => fail("ORBITAL_TEAM_BOOTSTRAP_TOKEN must be at least 16 characters"),
        Err(_) => {
            if !store.has_bootstrap().unwrap_or_else(|e| fail(format!("{e:?}"))) {
                let token = hex::encode(random_bytes::<24>());
                store.set_bootstrap(&token).unwrap_or_else(|e| fail(format!("{e:?}")));
                println!("Setup token (shown only now; you need it once to create the first team):\n\n    {token}\n");
            }
        }
    }

    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .unwrap_or_else(|e| fail(format!("cannot listen on {bind}: {e}")));
    println!(
        "orbital-team-server {} listening on http://{bind} (database {db})",
        env!("CARGO_PKG_VERSION")
    );
    let app = if setting("ORBITAL_TEAM_OPEN", "") == "1" {
        println!("Anyone who can reach this server can create a team on it.");
        server::App::open(store.with_limits(Limits::open()))
    } else {
        server::App::new(store)
    };
    if let Err(e) = server::serve(listener, app).await {
        fail(e);
    }
}
