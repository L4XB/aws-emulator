// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a chain its named
//! siblings pin, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: the Amazon RDS snapshot-export estate a stack deploys, read by a client whose
//! ONLY call while the deployment runs is `DescribeStacks` on an interval of its own — a terminal
//! `StackStatus` within one further read of that interval, the stack's outputs carrying the
//! identities the owning services minted, and each declared resource answered for by its owner at
//! the moment the stack reports it created.
//!
//! Who holds that chain: [`crate::cloudformation_rds_stack_settles_without_being_read`] pins the
//! same deployment on the same started binary for a client that reads the stack late, and
//! [`crate::cfn_custom_resource_rds_export_settles`] and
//! [`crate::cloudformation_rds_export_estate_teardown`] pin the values and the teardown of the
//! same estate over the in-process router — as this file's own note said. That a started stack
//! operation is carried to a terminal status by the CLOCK rather than by what its caller reads is
//! the rule those siblings rest on too: neither of them calls an owning service before the stack
//! has settled for it.
//!
//! What is knowingly given up: the narrowest leg of that axis — a client that touches NOTHING but
//! `DescribeStacks`, at its own interval, while the deployment runs.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second driving of a chain siblings already pin is
//! where that reach is bought most cheaply, which is why this directory already keeps husks of
//! exactly that kind. It asserts nothing, on purpose, and is to be removed by any change that can
//! delete a path.
