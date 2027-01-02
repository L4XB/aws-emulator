// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it now lives in that crate.
//!
//! What it held — the AWS-PUBLISHED public parameters that carry the ARN of a Lambda layer AWS
//! publishes, read through Systems Manager's own `/aws/service` hierarchy and resolved against
//! the layer version Lambda itself serves — needs Systems Manager and Lambda and nothing else,
//! and the Lambda crate's own integration-test target already links Systems Manager.
//!
//! It moved, assertion for assertion, into
//! `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/published_extension_layer_parameters.rs`,
//! where both services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them. So nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures:
//! a suite that needs only services one crate's own test target already links belongs in that
//! crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
