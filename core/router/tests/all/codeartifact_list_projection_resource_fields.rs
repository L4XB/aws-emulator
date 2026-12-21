// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite the OWNING crate now carries.
//!
//! What it held: what a CodeArtifact LIST read projects for each entry it reports —
//! `DomainSummary$encryptionKey` for domains created against every spelling of a key
//! reference, and `PackageGroupSummary$description` for caller-created groups beside the
//! implicit root group — over listings holding several resources at once and over the pages
//! of a paginated walk.
//!
//! It needs CodeArtifact and KMS and nothing else, and the CodeArtifact crate's own test
//! target already mounts exactly that pair (`domain_resource_fields.rs`'s
//! `emulator_with_kms`), so every row it held now runs, unchanged, at
//! `services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice/tests/all/\
//! list_projection_resource_fields.rs`, beside the sibling suites that pin the same values
//! one resource at a time. Nothing it asserted is unasserted now.
//!
//! It is retired here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and its compiled code has to stay inside the
//! link budget the merge gate measures: a binary that does not link blocks every release,
//! and a suite that needs two service crates belongs in the test target of the crate that
//! owns the rule.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
