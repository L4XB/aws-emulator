// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read that a request to the address a load balancer publishes is served by INVOKING the
//! function its `lambda` target group registers, answered from that function's own object only
//! while the object satisfies the Lambda-target response contract and with the load balancer's
//! own 502 otherwise, on a router that VERIFIES request signatures. Its own header named the two
//! suites that already pin that rule; of those, the one that stays is the ELBv2 crate's own
//! `tests/all/alb_lambda_target_published_address.rs`, which drives every class of contract
//! violation and both shapes of a well-formed answer over a real TCP connection to the
//! published authority, with the function run through Lambda's own API and every invocation
//! reported to a queue. Its router-local sibling
//! [`super::elbv2_lambda_target_published_address`] is retired beside this file, for the same
//! budget and against that same crate-local suite.
//!
//! The axis this file alone added was the authenticating router, which is one rule of the
//! EMULATOR rather than of these services — the in-process calls a handler makes through the
//! emulator's own callback are accepted on a router that authenticates every request — and this
//! directory re-drove it once per service. The suites that keep it are
//! [`super::rds_s3_export_grant_on_an_authenticating_router`],
//! [`super::sfn_execution_status_change_on_an_authenticating_router`] and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`], with
//! [`super::boot_serve`] for the served front door itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against; the next change able to remove a path should delete it.
