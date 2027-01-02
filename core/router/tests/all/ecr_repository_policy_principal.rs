// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every service it mounted is reachable from the owning
//! crate's own test binary, so its rule is read there.
//!
//! It drove the identities an Amazon ECR resource-based policy GRANTS TO being resolved
//! against this account's IAM — each `Principal` form a document may name, the entity types
//! and paths IAM holds, the accounts whose IAM this emulator is not the one to ask, and the
//! registry policy beside the repository policy — over Amazon ECR and IAM. Amazon ECR's own
//! crate DEPENDS on the IAM crate (`state::authorization` reads its store), so its test
//! binary mounts exactly the set this suite built: the rows now live, case for case, in
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/tests/all/repository_policy_principal.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget; the next
//! change to touch it should delete it.
