// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a cross-service suite that MOVED.
//!
//! It deployed an AWS Network Manager global-network estate as a CloudFormation stack and read
//! every object the stack provisioned back through AWS Network Manager's own wire. The two
//! services it needs are CloudFormation and that one, and the CloudFormation crate's own
//! integration target already mounts an owning service beside CloudFormation for exactly this
//! kind of provisioning suite, so the suite now lives there, as
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/networkmanager_global_network_estate_provisioning.rs`,
//! with every row and assertion unchanged; nothing of it was dropped.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
