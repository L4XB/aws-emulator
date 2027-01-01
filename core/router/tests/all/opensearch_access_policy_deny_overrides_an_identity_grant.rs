// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_fresh_domain_readiness_and_upgrade`,
//! `opensearch_published_endpoint_indexes_what_its_grant_admits`): `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it drove — an explicit `Deny` in an Amazon OpenSearch Service domain's own access
//! policy refusing a signed data-plane request whose principal a BROAD identity grant allows,
//! over the forms the `Deny` can take (the exact action, a list of actions, a wildcarded
//! family, every data-plane action; the role by ARN and every principal; the whole domain and
//! one index of it, where the `Deny` does not reach the request), each judged on the attempt
//! and on a later read of the same document path, and the one CHANGE that serves the identical
//! request once the policy allows it — needs the domain's control plane, its published address
//! and its data plane, with the role's grant and the session it signs as held on ONE shared
//! engine. The owning crate's own test target already holds all of that, so the rows moved,
//! row for row and assertion for assertion, to
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! data_plane_access_policy_deny_forms.rs`, beside `data_plane_iam_authorization.rs`, whose
//! refusal sentences and session, grant and published-address helpers it reuses rather than
//! carrying a second copy of them — so nothing this file asserted is unasserted now.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside
//! the size the merge gate may link: a binary that does not link blocks every release. The
//! fixer tool set that wrote this can write a file but not remove one, and the next change able
//! to delete a path should delete it.
