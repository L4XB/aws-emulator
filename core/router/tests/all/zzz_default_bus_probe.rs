// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch reproduction, kept only because it could not be
//! deleted.
//!
//! It held a throwaway probe of a DEFAULT-bus rule whose `EventPattern` combines a
//! multi-valued `source`, a `detail-type` and a `prefix` matcher under `detail`, driven
//! against a router assembled in process. What it established — that such a rule delivers
//! the matching publication to its Amazon SQS target — is asserted, over a table and against
//! the emulator a customer starts, in `core/router/tests/all/\
//! events_default_bus_detail_filter_delivery_on_a_started_emulator.rs`.
//!
//! `automod` declares it as an empty module, which runs no test; the next change to touch
//! this directory should delete it.
