// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — the way the other empty suite files beside it are
//! (`eventbridge_ecs_task_target`, `eventbridge_ecs_target_hands_over_every_task_role`):
//! `automod` declares it as a module of this target with nothing in it.
//!
//! The rule it drove — that of two Amazon ECS task targets of one rule differing only in whether
//! their invocation role may hand Amazon ECS the roles the task assumes, the granted one launches
//! a task per matching event whose container's line reaches the configured log group in that
//! task's own stream while the other launches nothing, and that granting exactly the missing
//! statement makes the same target launch for the NEXT event — is pinned in the owning service's
//! OWN crate, over the same two rows and the same three events, with every value read back
//! through the owning service's own API:
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/`
//! `ecs_target_pass_role_differential_logs.rs`.
//!
//! That this delivery chain also completes when a CLIENT'S OWN `PutEvents` fires it against the
//! STARTED emulator — every call signed and verified at its own front door, which is what the
//! in-process suites cannot show — stays pinned beside this file by
//! `eventbridge_ecs_target_launch_on_a_started_emulator`, which drives the same rule's ECS targets
//! on the started binary.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! link budget the merge gate may link: a second copy of a rule the owning crate already pins is
//! budget spent twice.
