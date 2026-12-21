// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — every rule it read is pinned by the suites named
//! below, which between them span a wider row set than it did.
//!
//! It read the run-a-job (`.sync`) pattern over Glue: that the task makes the integration's
//! own starting call, parks the execution until the started run reaches a terminal status,
//! ends as that run did, and that a stop of the parked execution stops the run it
//! submitted. Where each leg is read now:
//!
//! * `glue_sync_task_run_observed_running_then_stopped` — the Glue-owned sibling: a run
//!   started by a `.sync` task, by its second revision (`.sync:2`) and by a client's own
//!   `StartJobRun`, observed through `GetJobRun` while in flight, and brought to rest by a
//!   stop of the owning execution (with an error and a cause, and with neither), by
//!   `BatchStopJobRun`, or by nothing at all — with the run's id read off the task's own
//!   submission event, as this suite read it;
//! * `sfn_run_a_job_reports_no_sooner_than_its_job_moves` — that the execution stays parked
//!   until the submitted job moves, rather than reporting an outcome of its own;
//! * `sfn_stop_cancels_every_parked_run_a_job` — the stop leg over every integration the
//!   pattern's catalogue holds (Glue, Athena, a nested execution), for a stop carrying an
//!   error and a cause, an error alone, and neither;
//! * `sfn_athena_run_a_job_sync` and `sfn_ecs_run_task_run_a_job_sync` — the same rule over
//!   two other services, so what is read is the PATTERN rather than one target;
//! * `sfn_glue_relayed_refusal_names_its_request` — what a Glue call the service refuses
//!   reaches the state as;
//! * `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/
//!   dynamodb_task_definition_rules.rs` and `.../integration_request_members.rs` — the
//!   document a payload template builds for the invoked operation, over the whole
//!   per-operation table.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
