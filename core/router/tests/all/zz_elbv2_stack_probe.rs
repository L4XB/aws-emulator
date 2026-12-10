// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the Elastic Load Balancing v2 estate a CloudFormation stack deploys through its
//! create, a refused update and the update after it, against the emulator a client STARTS. The
//! rule it asserted is the one [`crate::elbv2_stack_update_drives_its_declared_estate`] states
//! and spans — which KIND of change a deployment states, over a table — so what this file held
//! was a second driving of that same rule through the heaviest harness in this target.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
