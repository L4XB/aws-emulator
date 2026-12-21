// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the IAM instance profile a launch names, resolved against this account's IAM
//! records at LAUNCH time however the launch spells it, reported back with both members IAM
//! publishes for the profile, and refused with EC2's own sentence for a name IAM holds no
//! profile under — needs Amazon EC2 beside the service that OWNS instance profiles and nothing
//! else, and the EC2 crate already depends on that service. It moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/instance_profile_resolved_at_launch.rs`,
//! where both services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now. The two
//! readers it took from `all/query_wire.rs` travelled with it as private helpers of the moved
//! file.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs no service beyond one crate's own dependencies belongs in that crate's own
//! test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
