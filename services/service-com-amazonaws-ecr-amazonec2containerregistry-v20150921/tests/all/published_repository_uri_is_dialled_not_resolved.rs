// SPDX-License-Identifier: CC0-1.0

//! Retired, intentionally without items: the rule this suite was added for — that a published
//! `Repository$repositoryUri` is DIALLED rather than resolved, so its authority is an address this
//! emulator's listeners are bound at and never a name this emulator minted — is driven by
//! `crate::published_repository_uri_is_a_bound_socket`, which already spans the same table (the
//! address this emulator is served at, the Region holding the repository, the repository-name
//! forms the model admits and the operation reporting it) and now carries that rule's own
//! assertions: the host needs no resolver, the authority carries no minted registry labels, and a
//! client holding nothing but the value is served the registry API on a connection opened to it.
//!
//! The file is left here rather than filled with a second copy of that table, because this crate
//! already keeps several suites over it and one statement of the rule is what a reader needs.
