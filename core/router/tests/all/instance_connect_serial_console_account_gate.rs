// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it now lives in that crate.
//!
//! What it held — that the account's EC2 serial-console grant is ONE fact owned by Amazon EC2,
//! so `SendSerialConsoleSSHPublicKey` is decided by the status EC2 reports at the time of the
//! call (refused `SerialConsoleAccessDisabledException` whatever instance id it names while
//! the account has no grant, falling through to the instance decisions once it has one), and
//! that the setting gates that push only — needs EC2 Instance Connect and Amazon EC2 and
//! nothing else. The EC2 Instance Connect crate depends on the EC2 crate already (the grant is
//! moved and reported through EC2's own operations), so its own test target mounts both on one
//! engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! It moved, row for row, into
//! `services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/tests/all/ec2_owned_instances.rs`,
//! as `the_serial_console_push_gates_on_the_account_grant_amazon_ec2_reports`, which drives
//! the same six ways the grant can stand when a push arrives, crossed with the two instance
//! answers behind the gate, with this service's own copy of the toggle left at the opposite of
//! EC2's status in every row and the ungated `SendSSHPublicKey` served throughout. So nothing
//! it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures:
//! a suite that needs ONE service's own estate belongs in that service's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
