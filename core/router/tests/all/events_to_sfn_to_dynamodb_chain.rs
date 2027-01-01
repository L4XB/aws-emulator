// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount — EventBridge, Step Functions and DynamoDB, which it registered itself
//! rather than taking from the assembled router — so it now lives there, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/event_to_state_machine_to_table_chain.rs`,
//! with every row and every assertion it carried: a matched event is delivered to the rule's
//! state-machine target, the execution's `Task` state performs the DynamoDB integration its
//! `Resource` names with the document its `Parameters` built from the event, and the item
//! that task wrote is readable through DynamoDB's own `GetItem` — while an event no rule
//! matches writes nothing. The wait for the created table to become `ACTIVE` is a poll loop
//! there rather than the fixed sleep it was here.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the merge
//! gate measures: a suite whose services one crate already mounts costs that budget nothing
//! when it runs there. `automod` declares it as an empty module, which runs no test.
