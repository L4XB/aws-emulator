// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the
//! OWNING crate's own suite pins.
//!
//! It drove what a trail that is already logging delivers once its advanced event selectors
//! are REPLACED — the set widened by one more event-bus ARN and then narrowed back — against
//! the emulator a customer starts, asserting a delivery by the key layout and by how many
//! files arrived under the trail's own area.
//!
//! That rule — "a trail's event selectors are evaluated PER CALL against the set in force
//! when that call is served", and `PutEventSelectors` replacing that set wholesale — is read
//! over the same widening and narrowing, and over the records inside each delivered file, by
//! the crate that owns the trail:
//! `services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/tests/all/data_event_selector_replacement.rs`,
//! whose test target links that crate alone. What this file added was the same legs once
//! more, over the started binary.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving
//! of a rule the owning crate already pins is where that reach is bought most cheaply. It
//! asserts nothing, on purpose, and is kept only because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
