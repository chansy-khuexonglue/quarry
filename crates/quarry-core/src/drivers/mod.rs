//! Database backends. To add one: create a module here implementing
//! [`Driver`](crate::Driver), add a `DbKind` variant in `config.rs`, and
//! register it in [`connect`](crate::connect).

pub mod mysql;
pub mod postgres;
pub mod sqlite;

// Shared imports for the backend modules (`use super::*;`).
#[allow(unused_imports)]
pub(crate) use crate::{
    config::{ConnectionConfig, DbKind},
    dialect::Dialect,
    driver::{Driver, cell_str, first_rows, synth_ddl},
    model::*,
};
