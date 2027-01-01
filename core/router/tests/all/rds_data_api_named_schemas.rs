// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate that owns the operation it
//! drives.
//!
//! What it held — that a Data API database holds its stored objects in named SCHEMAS
//! (`CREATE SCHEMA` defines one, a qualified name reads that schema's own relation, `DROP
//! SCHEMA` removes one and takes its objects only when the statement says CASCADE), that a
//! schema the database does not hold, one it already holds and a relation of a schema nothing
//! created are each refused as PostgreSQL refuses them with its own SQLSTATE, and that a
//! QUALIFIED column reference is resolved against the relations the statement's own clauses
//! make visible — needs the RDS Data API, Amazon RDS (which holds the cluster and whether its
//! HTTP endpoint is on) and Secrets Manager (which holds the credentials a call authenticates
//! with), and nothing else. That is the very emulator the Data API crate's own test target
//! assembles (`call_preconditions::Cloud` mounts those owners beside it over one engine), so
//! the suite moved there row for row and assertion for assertion, as
//! `services/service-com-amazonaws-rdsdata-rdsdataservice/tests/all/named_schemas.rs` — built
//! on that crate's own cluster-and-secret harness rather than on a second copy of it, so
//! nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose services are all
//! mounted by ONE service crate's own test target belongs in that crate's test binary. The
//! fixer tool set that wrote this can write a file but not remove one; `automod` declares it as
//! an empty module, which runs no test, and the next change able to delete a path should delete
//! it.
