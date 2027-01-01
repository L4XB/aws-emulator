// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, asserting nothing on purpose.
//!
//! It exists because the tool set that writes this directory can write a file but not remove
//! one: this file carried a throwaway probe of the Elastic Beanstalk CloudFormation deploy loop
//! against the emulator a client STARTS, used to find out where that loop stops. It reported
//! what it observed and failed on purpose, so it was never a check anything could rely on, and
//! its content is gone.
//!
//! The rule it was used to investigate — an accepted stack that declares an application, a
//! version built from a source bundle in object storage, the identities its environment runs on
//! and a single-instance enhanced-health environment reaches a TERMINAL `StackStatus`, and that
//! environment then reports `Ready` with a running `HealthStatus` — is pinned in the OWNING
//! crate's own test binary, which mounts CloudFormation, Amazon S3, IAM, Amazon EC2, Amazon EC2
//! Auto Scaling and Elastic Load Balancing beside Elastic Beanstalk on one engine, over wider
//! tables than a probe can carry: `tests/all/declared_estate_deploy_settles.rs`,
//! `tests/all/declared_estate_template_language.rs`,
//! `tests/all/declared_estate_settles_on_a_client_poll_cadence.rs`,
//! `tests/all/declared_estate_with_granted_roles.rs` and `tests/all/unread_stack_progress.rs`.
//!
//! Why it is not a suite of this target instead: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures. A driving the owning crate's own
//! test binary can carry is where that reach is bought most cheaply, which is the trade the
//! hundreds of husks beside this file record. The next change to touch this directory should
//! delete the file.
