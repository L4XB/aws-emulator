// SPDX-License-Identifier: CC0-1.0

//! Withdrawn module, intentionally empty and no longer part of this crate.
//!
//! It filed the authorization detail of an assume this service refused and answered the clause
//! that pointed the refused caller at it. An assume this service will not perform is answered
//! with the one sentence naming the principal that signed, the action it asked to perform and
//! the role the request addressed, and nothing after it — the service states WHAT it refused and
//! never WHY — so no refusal of it hands a caller an authorization id, and there is no record
//! for one to read. The record of a decision is filed by the services whose own refusals publish
//! an id (`iam::state::authorization::details`), which this module only ever wrote through.
