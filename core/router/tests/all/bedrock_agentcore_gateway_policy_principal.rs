// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! What it held — a gateway policy statement's PRINCIPAL position deciding only the calls the
//! IAM identity it names makes, with an assumed-role session presenting the ROLE it was
//! assumed from, and a `tools/call` no `permit` applies to denied by default under the
//! JSON-RPC error `-32002` — moved unchanged, row for row, into
//! `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/tests/all/gateway_policy_principal.rs`,
//! which mounts IAM, the token service, Lambda and the control plane on one shared engine
//! exactly as `core/router/src/lib.rs` mounts them: the first two are that crate's own
//! dependencies and Lambda is already mounted beside it by its gateway-interceptor suite.
//! Nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose services another test target already mounts costs that budget
//! nothing there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
