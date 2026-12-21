// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target already mounts, and both halves of its rule are read there.
//!
//! It drove a CodePipeline `Build` action over CodePipeline, IAM, CodeBuild and Amazon S3 on
//! one engine: that a `StartBuild` is decided against the identity-based policies in force on
//! the role the action is PERFORMED AS before any build exists, over the shapes a grant can
//! take, and that a build the authorized rows start then runs its project's buildspec to a
//! terminal `buildStatus`. Every one of those services is a dev-dependency of
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709`, so the suite needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! Where each half is read now, in that crate's own target:
//!
//! * the authorization half, over the same grant shapes (the project's own ARN, every project
//!   of the account, every action of the service, another project's ARN, a deny beside an
//!   allow, a policy set naming the service not at all, and a role carrying no policy at all)
//!   — `tests/all/build_action_authorization.rs`;
//! * the started build's own run, through to the terminal `buildStatus` its buildspec answers
//!   — `tests/all/pipeline_driven_builds.rs` and `tests/all/build_action_artifacts.rs`.
