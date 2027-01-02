// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the OWNING crate.
//!
//! What it held — that a configuration item Config records for a resource INVOKES every active
//! change-triggered Custom Lambda rule whose scope covers that resource, handing the rule's
//! evaluator the item's own `ConfigurationItemChangeNotification` as its `invokingEvent`, that
//! a rule naming an evaluator Config may not invoke is refused at write time, that each member
//! of the event travels as the type it is declared as, and that a rule written while its
//! evaluator is still provisioning is evaluated once that function serves — now lives, row for
//! row and assertion for assertion, in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/config_change_triggered_custom_rule_push_invocation.rs`.
//! That crate mounts CloudFormation, IAM, Lambda and Amazon SQS beside Config on one engine in
//! its own integration tests, so every leg is driven there unchanged. Nothing it asserted is
//! unasserted now.
//!
//! It is retired from here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A suite whose services the OWNING crate already mounts is where
//! that reach is bought most cheaply.
//!
//! What is left is this file, and only because `automod` declares one module per `.rs` file
//! beside it; `automod` declares it as an empty module, which runs no test, and the next change
//! to touch this directory should delete it.
