// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every service it mounted is reachable from the owning
//! crate's own test binary, so its rule is read there.
//!
//! It drove an Amazon ECR repository policy as an authorization input to every call scoped to
//! that repository — each repository-scoped operation refused by an explicit deny of its own
//! action, under each spelling a statement may name the action and the caller by, and the
//! identical call served while the deny names another action — over Amazon ECR, IAM (the
//! identities a document names) and the token service (the principal a credential speaks for).
//! Amazon ECR's own crate DEPENDS on both of those
//! (`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/Cargo.toml` names
//! the IAM and STS crates), so its test binary mounts exactly the set this suite built: the
//! rows now live, case for case, in
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/tests/all/repository_policy_decides_every_repository_scoped_call.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget; the next
//! change to touch it should delete it.
