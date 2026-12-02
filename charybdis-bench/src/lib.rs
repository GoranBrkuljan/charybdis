//! Charybdis compared with the ScyllaDB driver used directly. The benchmark itself is in
//! `benches/orm_vs_native.rs`; this crate holds the models, the scenarios and the measurement.

pub mod harness;
pub mod models;
pub mod native;
pub mod report;
pub mod scenarios;
pub mod setup;
