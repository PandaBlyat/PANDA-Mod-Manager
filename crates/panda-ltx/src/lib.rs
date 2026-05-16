//! LTX parser and 3-way merger. Phase 2 — interface stubbed for now so the
//! workspace compiles and downstream crates can start depending on it.
//!
//! LTX is the INI-like format STALKER uses for nearly all configuration.
//! Specifics that will matter when this is implemented:
//!
//! - Section inheritance via `[section]:parent_a, parent_b`
//! - `#include "path.ltx"` directives
//! - Comments using `;` or `--`
//! - Keys can repeat (e.g. for ordered lists)
//!
//! See <https://github.com/themrdemonized/xray-monolith> docs for the dialect.

#![allow(dead_code)]

use thiserror::Error;

#[derive(Debug, Error)]
pub enum LtxError {
    #[error("not yet implemented")]
    Unimplemented,
}
