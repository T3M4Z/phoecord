//! Plugin packages: the logic lives in `phoecord-catalog` (the CLI shares it); this re-exports it.

pub use phoecord_catalog::sources::Place;
pub use phoecord_catalog::store::*;
