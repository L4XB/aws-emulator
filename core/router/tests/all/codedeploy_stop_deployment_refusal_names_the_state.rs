// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! service it drove.
//!
//! It read the sentence a `StopDeployment` is REFUSED with once its deployment has reached its
//! own outcome — `The deployment <deploymentId> is already in state <STATE>`, with the id the
//! request carried and the internal name of the status the service itself reports. That rule,
//! over both outcomes the clock settles a deployment in and over the compute platforms,
//! deployment types and revision forms it generalises across, is read by
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/stop_deployment_already_in_state_sentence.rs`
//! (which this suite's own header already named as holding the same rule), beside
//! `tests/all/stop_deployment.rs` and `tests/all/deployment_progress_refusal_sentences.rs`,
//! which word the same state the operations over a deployment's PROGRESS state it. The half
//! that needed a second service — that such a stop leaves the deployment's own record exactly
//! as it was — is read by that crate's `tests/all/lambda_deployment_target_identity.rs`, which
//! mounts AWS Lambda beside CodeDeploy on one engine and stops a deployment of a function
//! Lambda holds.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
