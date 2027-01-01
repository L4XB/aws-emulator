// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! What it held — an agent runtime's `roleArn` resolved against this account's IAM on every
//! write that stores one, refused with the operation's modelled `ValidationException`
//! (HTTP 400) unless IAM holds the role and its trust policy lets the AgentCore service
//! principal assume it, a gateway's role stored as given whatever IAM says, and
//! `ListAgentRuntimes` reporting exactly the runtimes the creates wrote — moved unchanged,
//! row for row, into
//! `services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/tests/all/agent_runtime_execution_role.rs`,
//! which mounts IAM beside the control plane on one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (IAM is that crate's own dependency, so its test
//! target already carries it). Nothing it asserted is asserted anywhere less.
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
