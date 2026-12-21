// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove CodePipeline's execution plane and its operational CONTROLS — a started execution
//! running every stage to a terminal `PipelineExecutionStatus`, a disabled stage transition
//! withholding exactly one boundary, `RetryStageExecution` re-running a failed stage, and
//! `RollbackStage` re-running a stage with the artifacts of the execution it targets.
//!
//! It called CodePipeline, Amazon S3 and IAM, and every one of those three is reachable from
//! the owning crate's own integration-test target, so it needed none of the other service
//! crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! The same rows now run there, over those three services mounted on one shared engine, at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/execution_controls.rs`.
