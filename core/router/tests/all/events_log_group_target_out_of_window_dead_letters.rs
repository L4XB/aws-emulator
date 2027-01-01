// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount — EventBridge, CloudWatch Logs and Amazon SQS, which it registered
//! itself rather than taking from the assembled router — and the rule it pinned is pinned
//! there already, over wider tables, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/log_group_target_window_dead_letter.rs`:
//! a delivery whose `PutLogEvents` wrote no log event is dead-lettered in EventBridge's own
//! vocabulary — `ERROR_CODE` one of EventBridge's delivery conditions and `ERROR_MESSAGE` its
//! sentence for the call it could not complete — and WHICH condition follows from whether the
//! group's ingestion window can ever take that event, with the retry accounting of the
//! delivery beside it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the merge
//! gate measures: a suite whose services one crate already mounts costs that budget nothing
//! when it runs there. The fixer tool set that wrote this can write a file but not remove
//! one, and sibling headers still name this module; `automod` declares it as an empty
//! module, which runs no test.
