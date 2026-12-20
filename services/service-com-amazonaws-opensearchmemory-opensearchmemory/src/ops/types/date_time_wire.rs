// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and not declared by `types/mod.rs`.
//!
//! The `@timestampFormat("date-time")` correction this service needs is NOT written per
//! shape here: it lives once for the whole workspace in
//! `service_common::date_time_json`, taken at the protocol seam `src/service.rs` owns,
//! over the member list in `crate::service::date_time_members`.
