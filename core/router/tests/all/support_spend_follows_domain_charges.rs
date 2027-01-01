// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only two services, and the crate that
//! owns the bill they meet on already links the other, so it now lives in that crate.
//!
//! What it held — the account's Support-eligible spend following the charges a client's own
//! calls produce, with domains registered and one restored through
//! `Route53Domains:RegisterDomain`/`RestoreDomain` and the fees read back through
//! `Billing:ListBusinessSupportAccountCharges` and
//! `Billing:ListBusinessSupportSubscriptionHistory` — moved, assertion for assertion, into
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/support_spend_follows_domain_charges.rs`,
//! where both services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them. So nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate
//! measures: a suite that needs one service's own estate belongs in that service's test
//! binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
