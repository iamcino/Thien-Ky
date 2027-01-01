//! `tk-host` in a browser. This is the same Host as everywhere, not a second
//! one: here is only what carries messages in and out of its Worker and gives
//! SQLite its files. `web/` has the JavaScript around it.
//!
//! The engine is in the same file, but runs in Workers of its own: a search
//! would hold up every match, and nothing could stop it.
#![cfg_attr(
    not(all(target_family = "wasm", target_os = "unknown")),
    allow(dead_code)
)]
mod ask;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod files;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod host;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod js;
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
mod searches;
