// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! service it drove.
//!
//! It read the `statusMessage` an ACCEPTED `StopDeployment` answers with — CodeDeploy's one
//! FIXED accepted-stop sentence beside the `StopStatus` of a stop that has taken effect,
//! whatever that stop did. That sentence is asserted, over the stops a single service settles,
//! by
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/stop_deployment.rs`,
//! and the row that needed a second service — the stop of a deployment still WALKING a
//! time-based traffic shift, whose alias AWS Lambda owns — is now read by that crate's
//! `tests/all/lambda_deployment_target_identity.rs`, which mounts AWS Lambda beside CodeDeploy
//! on one engine, stops such a deployment mid-shift and asserts the status, the sentence, the
//! interrupted target's own outcome and the rollback the stop decided on, and that a repeat of
//! the stop answers the same sentence and leaves the deployment record exactly as it was.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
