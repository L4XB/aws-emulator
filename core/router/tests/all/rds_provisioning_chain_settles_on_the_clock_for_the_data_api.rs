// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into a crate whose own test target mounts
//! every service it drives.
//!
//! What it held — that a resource a create answers in a NON-TERMINAL status reaches its
//! terminal status on the CLOCK alone and that sibling resources are owed their transitions
//! CONCURRENTLY, so a client that waits for the step it started LAST finds every earlier step
//! already terminal (the cluster `available`, each member `available`, the managed secret
//! `active` with its credentials retrievable, and `ExecuteStatement` answering at the end of the
//! chain) — needs Amazon RDS, Secrets Manager and the RDS Data API, and nothing else. The Data
//! API crate's own test target assembles exactly that emulator (`call_preconditions::Cloud`
//! mounts those owners beside it over one engine), so the suite moved there row for row and
//! assertion for assertion, as
//! `services/service-com-amazonaws-rdsdata-rdsdataservice/tests/all/provisioning_chain_converges.rs`
//! — the same three rows, the same one poll for the step started last, and the same `DATE`-hint
//! rows at the end, so nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are all
//! mounted by ONE service crate's own test target belongs in that crate's test binary. The
//! fixer tool set that wrote this can write a file but not remove one; `automod` declares it as
//! an empty module, which runs no test, and the next change able to delete a path should delete
//! it.
