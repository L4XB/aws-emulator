// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the state
//! whose integration call it drove, as
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/ecs_run_task_run_a_job_sync.rs`,
//! unchanged row for row.
//!
//! What it held — a `Task` state asking for the run-a-job (`.sync`) pattern over Amazon
//! ECS: the task the state starts, the environment its container is handed, the
//! submission the history records, the execution's end following the container's exit
//! status, and the execution role's documents deciding whether the placement happens at
//! all (its action, the revision the reference resolves to, and the cluster condition key)
//! — needs Step Functions, Amazon ECS and IAM, and nothing else. All three are
//! dependencies of the Step Functions crate already, so the suite moved there and mounts
//! them on one shared engine exactly as `core/router/src/lib.rs` mounts them: nothing it
//! asserted is unasserted now, and the XML reader, the form encoder and the Amazon EC2
//! network records it borrowed from this crate root moved with it.
//!
//! It is moved rather than kept because this crate's one integration-test target links
//! every service crate and every router suite of the workspace, and its compiled code has
//! to stay inside the size ceiling the x86-64 release links under: a suite whose services
//! the OWNING crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write
//! a file but not remove one. `automod` declares it as an empty module, which runs no
//! test; the next change to touch this directory should delete it.
