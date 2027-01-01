// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the identity store's model-surface reading, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! What it held: the `ResourceType` this service's not-found class reports for each class of
//! resource it can fail to find — a user, a group, a membership and the identity store
//! itself — every expectation derived from the model file the crate is built from and then
//! driven over the wire, with IAM Identity Center mounted beside the identity store so a
//! store the account does not have could be asked for.
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired: the
//! owning crate's
//! `services/service-com-amazonaws-identitystore-awsidentitystore/tests/all/error_message_rules.rs`
//! reads the same rule off the same model — every operation the model declares routed to a
//! handler of its crate, the `ResourceType` each not-found class reports, and the page-size
//! bounds the model states — on a test target that links that crate alone. What is NOT
//! retained, stated plainly: the one row that needed IAM Identity Center beside it, where a
//! store no instance of the account holds is reported as the missing resource.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose rows the owning
//! crate's own target reads, less one, is where that reach is bought most cheaply. The fixer
//! tool set that wrote this can write a file but not remove one; the next change able to
//! delete a path should delete it.
