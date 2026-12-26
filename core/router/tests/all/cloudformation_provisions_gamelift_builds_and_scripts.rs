// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the `AWS::GameLift::Build` and `AWS::GameLift::Script` types a CloudFormation
//! template may declare, over the four services whose agreement the rule needs on one engine
//! (CloudFormation submits the template and makes the calls, Amazon GameLift Servers serves them,
//! Amazon S3 holds the zip file it reads and IAM holds the role it reads it under): that each
//! declaration is deployed by CALLING the owning service, that the stack publishes the id that
//! service minted and the ARN it built around it, that deleting the stack takes the resource away
//! there, and that a declaration that service refuses is a FAILED RESOURCE carrying its own
//! refusal rather than a template-format error.
//!
//! It now lives in the crate that OWNS those resources, at
//! `services/service-com-amazonaws-gamelift-gamelift/tests/all/cloudformation_declared_builds_and_scripts.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare. Its rows, its rule
//! and its assertions moved with it unchanged; CloudFormation and IAM are mounted on the one
//! engine there as `[dev-dependencies]` beside Amazon S3, which that crate already depends on, and
//! the XML element readers it needs are that crate's own `tests/all/aws_query_wire.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory at once, and the x86-64
//! release refuses to link a binary whose compiled code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that needs no started
//! binary, and whose services a service crate can mount itself, is what moves out of this target
//! first. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a file should delete it.
