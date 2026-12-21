// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`opensearch_log_publishing_turned_on_by_an_update`,
//! `cloudtrail_read_write_class_of_another_services_call`): `automod` declares it as a module of
//! this target with nothing in it.
//!
//! The rule it drove — that running the task an EventBridge ECS target describes HANDS Amazon ECS
//! every role that task acts under (the task role its containers assume, taken from the run's own
//! overrides where the target's input names one and from the registered revision otherwise, and
//! the execution role its agent acts as), so the role the target is invoked as needs `iam:PassRole`
//! on EACH of them, and a run one of them is withheld on places nothing — is pinned in the owning
//! service's OWN crate, which mounts Amazon ECS, Amazon EC2, IAM, CloudWatch Logs and Amazon SQS
//! beside EventBridge on one shared engine and reads every value back through the owning service's
//! own API: `services/service-com-amazonaws-eventbridge-awsevents/tests/all/`
//! `ecs_target_handed_role_provenance.rs` holds it over the same four role provenances and a grant
//! that names each of them, both of them, a role the run never hands over, or none at all, with
//! each row's verdict derived from the rule rather than stated;
//! `ecs_target_pass_role_gate.rs` holds the dead letter such a refusal parks, attribute by
//! attribute, beside how the grant may be written; and `ecs_target_pass_role_differential_logs.rs`
//! holds the launched container's own line reaching the group its `awslogs` configuration names,
//! one stream per task.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! link budget the merge gate may link: a second copy of a rule the owning crate already pins is
//! budget spent twice.
