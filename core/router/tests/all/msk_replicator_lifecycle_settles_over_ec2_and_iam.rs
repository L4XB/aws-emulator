// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the lifecycles,
//! as
//! `services/service-com-amazonaws-kafka-kafka/tests/all/replicator_lifecycle_settles_over_ec2_and_iam.rs`.
//!
//! Every call it made reached Amazon MSK, the AWS IAM that holds the service-execution role
//! (that crate's own dependency) or the Amazon EC2 that holds the subnets a cluster and a
//! replicator are placed in (now its test dependency, mounted beside it there), so all three
//! halves of the hand-off are driven in that crate's own test target and the suite needed no
//! service this crate alone assembles.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
