// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the OWNING crate.
//!
//! What it held — that a CloudFormation stack declaring `AWS::Config::ConfigurationRecorder`,
//! `AWS::Config::DeliveryChannel` and `AWS::Config::ConfigRule` provisions the recording Config
//! itself reports, each resource read back through Config's own API — now lives, row for row
//! and assertion for assertion, in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/cloudformation_provisions_config_recording.rs`.
//! That crate mounts CloudFormation and Amazon S3 beside Config on one engine in its own
//! integration tests, so every leg is driven there unchanged. Nothing it asserted is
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
