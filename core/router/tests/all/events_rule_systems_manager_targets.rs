// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove a rule carrying one Systems Manager target of each kind a rule addresses — a
//! command document, an automation definition, and a third resource of that service that is
//! neither — and asserted that the delivery SENDS the command, STARTS the runbook, and does
//! neither for the third. Both halves are asserted, over tables rather than over one rule, by
//! the two suites that stay:
//!
//! * the command document half by the suite that now lives at
//!   `services/service-com-amazonaws-eventbridge-awsevents/tests/all/run_command_target_dispatch_and_settlement.rs`,
//!   which asserts the send over the criteria a target may declare, the parameters it is
//!   delivered with, the settlement Systems Manager reports for the command, and the
//!   dead-letter path of a send that cannot be made;
//! * the automation definition half by `ssm_automation_events_and_eventbridge_targets`, whose
//!   RULE 2 holds every Systems Manager target EventBridge invokes by calling that service to
//!   the role it is invoked as, and whose RULE 3 asserts the start, the parameter document the
//!   target hands it and the dead-letter path of a start that cannot be made.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
