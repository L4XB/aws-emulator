// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose every row the OWNING crate drives over the same
//! published address.
//!
//! What it held: a client dialling the address an Application Load Balancer publishes, served
//! by a `forward` to a `lambda` target group — the load balancer's own HTTP 502 for a response
//! the Lambda-target contract refuses, the function's own answer otherwise, the function having
//! RUN either way, and the registration surviving every refusal.
//!
//! The ELBv2 crate's own `tests/all/alb_lambda_target_published_address.rs` drives exactly
//! those rows in that crate's own test target: a real TCP connection to the published
//! `DNSName`, every one of the contract-violation classes this suite tabled (no `statusCode`,
//! a payload that is no response object, a status outside the HTTP range, a response past the
//! size a Lambda target may answer with, a run that raised), both shapes of a well-formed
//! answer, and a well-formed row last so a refusal is seen to cost one request and no more —
//! with the function created through Lambda's own API, run as a session of an execution role
//! IAM holds, and every invocation reported to an Amazon SQS queue so a row answered without
//! the handler having been reached fails. So nothing this suite asserted is unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against: the same budget
//! [`super::elbv2_lambda_target_on_an_authenticating_router`] was retired for, which is why
//! both husks now rest on that crate-local suite rather than on each other.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
