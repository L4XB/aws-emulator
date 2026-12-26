// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite the OWNING crate now carries.
//!
//! What it held — AppStream's fleet role check: a fleet RUNS AS the role the request hands
//! AppStream (`CreateFleet$IamRoleArn`), so a role this account's IAM does not hold, or one
//! whose trust policy does not let `appstream.amazonaws.com` assume it, is refused with
//! `InvalidRoleException` (HTTP 400) before anything is written, over every `FleetType` the
//! model declares — needs AppStream and IAM and nothing else, which is a pair the OWNING
//! crate's own test binary mounts on one engine.
//!
//! It moved there, row for row and together with the app-block-builder suite whose harness it
//! shared (`all/appstream_app_block_builder_role_trust.rs`, a husk beside this one), as
//! `services/service-com-amazonaws-appstream-photonadminproxyservice/tests/all/role_trust.rs`
//! — one suite, because it is ONE rule about the role and not two rules about two resources.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one service crate and one other belongs in that service's
//! test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
