// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It isolated what the wait a consumer names on `ReceiveMessage` does to a delivery an
//! EventBridge rule already parked on its Amazon SQS target. That fact is read through both of
//! the rules [`crate::events_custom_bus_delivery_for_a_long_polling_consumer`] states, which is
//! where the behaviour is asserted; this file only re-drove it on the started binary.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
