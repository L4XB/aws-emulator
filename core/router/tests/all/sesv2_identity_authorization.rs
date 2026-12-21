// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/identity_authorization.rs`.
//!
//! It read WHO may call the SESv2 API — every operation of the table decided against the
//! calling principal's identity-based policies, for each kind of principal and each shape of
//! policy — and every call it made was a call of ONE service, SESv2, with IAM and STS used
//! only to make the principals and their documents. Both of those services are dependencies of
//! that crate already, and its own suite
//! `identity_authorization_resource` mounts them beside it on one engine in the same way, so
//! nothing the suite covered needed the assembled router. It moved unchanged apart from the two
//! wire readers it had borrowed from this crate's `query_wire` helper, which it now takes from
//! the ones that crate's own test binary already states once (its `percent-encoding`-backed
//! query-component encoder and its XML element reader), so the same rules are asserted over the
//! same rows.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
