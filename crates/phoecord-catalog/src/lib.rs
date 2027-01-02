//! Plugin packages and the community catalog, shared by `phoecord` (CLI) and the installer window.
//!
//! - [`store`]: stage a package into `plugins-staging/`, check it, commit it into `plugins/<id>`,
//!   remove it (what the window's Plugins tab always did; it moved here so the CLI can use it).
//! - [`index`]: the catalog file `catalog/plugins.json`: parsing, validation, update detection.
//! - [`catalog`]: fetching the index and a hash-checked download of an entry.
//! - [`sources`]: the official list and the user's own, and which updates each may offer.
//! - [`asks`]: a package's events and rights in words, for every confirm dialog.
//! - [`auto`], [`data`], [`signed`]: what updates on its own, the signed plugin data bundle and
//!   the signature check (docs/plugin-updates.md).

pub mod asks;
pub mod auto;
pub mod catalog;
pub mod data;
pub mod index;
pub mod net;
pub mod signed;
pub mod sources;
pub mod store;
