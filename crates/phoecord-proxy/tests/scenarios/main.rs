//! Scenario tests: the real proxy with the built-in plugin chain between a stand-in client and a
//! stand-in Discord on loopback. Each test turns some plugins on and asserts what reaches the
//! client and what goes upstream. No network, no Discord, no client.
//!
//! `cargo test -p phoecord-proxy --test scenarios`; how to add one is in `CONTRIBUTING.md`.

mod harness;

mod files;
mod filters;
mod history;
mod logger;
mod mentions;
mod sends;
mod services;
mod voice;
