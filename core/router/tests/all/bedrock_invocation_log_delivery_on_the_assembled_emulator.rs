// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove model invocation logging on the WHOLE assembled service set with request
//! signatures verified. Its own header named the sibling that pins the rule it read —
//! [`super::bedrock_model_invocation_logging_resumes_after_a_re_put`], which holds the same
//! lifecycle (a configuration in force delivers one record per inference, a delete stops the
//! records, a re-install resumes them for the invocations served after it and flushes none of
//! the ones served while none was installed) over the three services that have to agree, with
//! rows spanning the inference surface, the destination prefix and the per-datatype switch —
//! beside [`super::bedrock_model_invocation_log_names_the_answered_call`], which pins which
//! call a delivered record names. The axis this file alone added was the authenticating
//! router.
//!
//! That axis is one rule of the EMULATOR rather than of any one service — a call a handler
//! makes in process through the emulator's own callback is accepted on a router that
//! authenticates every request — and this directory re-drove it once per service. The suites
//! that keep it are [`super::rds_s3_export_grant_on_an_authenticating_router`],
//! [`super::sfn_execution_status_change_on_an_authenticating_router`] and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`], with
//! [`super::boot_serve`] for the served front door itself, which is also where a request an
//! SDK signed and addressed with a percent-encoded URI label is answered.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release
//! is measured against: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins is the first thing to go.
