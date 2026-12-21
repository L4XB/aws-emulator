// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests, as
//! `services/service-com-amazonaws-s3-amazons3/tests/all/bucket_lifecycle_identity_authorization.rs`.
//!
//! It read whether a bucket's CREATE and DELETE are served to a role session — the permissions
//! each call needs, the resource a grant names, the `Condition` over the ACL a create names, and
//! what a refused call left behind — and every call it made was a call of ONE service, Amazon S3,
//! with IAM and the token service used only to make the role, its policy and the session. Both of
//! those services are dependencies of that crate already, and the suites beside this one there
//! mount them the same way, so nothing it covered needed the assembled router. It moved unchanged
//! apart from the two wire readers it had borrowed from this crate's `query_wire` helper, which it
//! now takes from the ones that crate's own test binary already states once (its
//! `percent-encoding`-backed form-component encoder and its XML element reader), so the same rules
//! are asserted over the same rows.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
