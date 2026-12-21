// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, whose rows the OWNING crate
//! already carries over a wider table.
//!
//! What it held — **the rules for reading a presented token belong to the TOKEN and not to
//! the operation that presented it, so `IsAuthorizedWithToken` and
//! `BatchIsAuthorizedWithToken` share one implementation of them**: one computation of the
//! principal entity types a token call's `entities` slice may not carry, and one translation
//! of a refused token onto each operation's modelled errors — is pinned by the Verified
//! Permissions crate's own target, where every row is likewise asked of BOTH operations and
//! the two answers compared:
//! `services/service-com-amazonaws-verifiedpermissions-verifiedpermissions/tests/all/token_body_decode_refusal.rs`
//! ("`IsAuthorizedWithToken` and `BatchIsAuthorizedWithToken`, because the token rules are
//! the same"),
//! `.../tests/all/identity_source_principal_entity_type.rs` for the entity-type half,
//! `.../tests/all/is_authorized_with_token.rs` and
//! `.../tests/all/batch_is_authorized_with_token.rs` for each operation's own errors, and
//! `.../tests/all/oidc_identity_source_authorization.rs` for the same audience sentence.
//!
//! Its stated reason for living here — that the tokens have to be minted and SIGNED by the
//! Amazon Cognito user-pool service on the same engine, which "a crate-local test can only
//! see one side of" — no longer holds: that crate's own harness
//! (`.../tests/all/harness.rs`) mounts Verified Permissions, the Amazon Cognito user-pool
//! service and KMS on ONE engine and signs in against a real pool, so the rows there turn on
//! the signatures, audiences and claims a pool actually issued.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate and every router suite, and its compiled code has to stay inside the
//! reach the x86-64 release can link — a binary that does not link blocks every release, and
//! a rule the owning crate already drives is where that reach is bought most cheaply.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
