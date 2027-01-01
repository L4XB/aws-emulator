// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it now lives in that crate.
//!
//! What it held — that the `issuer` a Cognito user-pool identity source reports, and the
//! deprecated `details.discoveryUrl` it replaced, are the string the named pool stamps into
//! the `iss` claim of every token it mints, that two pools report two issuers, and that a
//! source whose pool is GONE still reports the issuer its stored ARN names — needs Verified
//! Permissions and the Amazon Cognito user pools service and nothing else. The Verified
//! Permissions crate depends on the user-pool crate already (an identity source RESOLVES the
//! `userPoolArn` it names against that service's own state), and its shared test harness
//! mounts both on one engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! It moved into
//! `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/tests/all/identity_sources.rs`,
//! as `an_identity_source_reports_the_issuer_its_user_pool_mints_tokens_under`, which drives
//! both pools, both tokens of a sign-in, both readers of a stored source and the deleted pool,
//! and reads a token's claims through this workspace's own reading of a compact JWS
//! (`service_common::jwt`) rather than a decoder of its own. The deployments this suite varied
//! — the emulator's own served endpoint, this service's published regional host, and an
//! emulator served on no port — are driven there by that suite's
//! `reported_endpoint_urls_lead_back_to_this_emulator` over a superset of endpoint forms, and
//! the row for an OIDC provider outside the emulator by that crate's
//! `identity_source_configuration_writers` and `oidc_identity_source_authorization` suites. So
//! nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures:
//! a suite that needs ONE service's own estate belongs in that service's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
