// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into a crate whose own test target mounts
//! every service it drives.
//!
//! What it held — that a DB cluster is one storage behind several doors, so a
//! `BacktrackDBCluster` rewinds what the cluster's DATA API door committed: after the rewind
//! the cluster holds exactly what was committed at or before the instant asked for (the schema
//! and the rows together), the call that asks for one is answered `PENDING` and the clock owes
//! it `COMPLETED`, and the report of the cluster's backtracks states the instant it was taken
//! back to — needs Amazon RDS (the cluster, its backtrack window and the rewind), the RDS Data
//! API (the door the writes go through) and Secrets Manager (the managed credential those calls
//! authenticate with), and nothing else. The Data API crate's own test target assembles exactly
//! that emulator (`call_preconditions::Cloud` mounts those owners beside it over one engine), so
//! the suite moved there row for row and assertion for assertion, as
//! `services/service-com-amazonaws-rdsdata-rdsdataservice/tests/all/backtrack_rewinds_a_data_api_write.rs`
//! — the same four instants of the same history, driven through that crate's own
//! cluster-and-secret harness rather than a second copy of it, so nothing this file asserted is
//! unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are all
//! mounted by ONE service crate's own test target belongs in that crate's test binary. The
//! fixer tool set that wrote this can write a file but not remove one; `automod` declares it as
//! an empty module, which runs no test, and the next change able to delete a path should delete
//! it.
