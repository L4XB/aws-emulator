// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites of the crate that OWNS the
//! service, each over a table at least as wide, so its rows live there and this module holds
//! none.
//!
//! What it held: a SNOMED CT inference job whose data-access role this emulator's own IAM
//! answered for — a role trusting this service running its job, a role trusting another service
//! and a role name IAM holds nothing under backing none — with the run reading its documents
//! out of this emulator's own Amazon S3 and writing the ontology-linked analysis back.
//!
//! Who holds those rules now, in
//! `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/tests/all/`:
//!
//! * the data-access ROLE resolved against this account's IAM records before a `JobId` is
//!   minted, with IAM mounted beside the service on one engine and every role created through
//!   IAM's own `CreateRole`, is `async_job_data_access_role.rs`, which asserts it through BOTH
//!   job families this service implements — this one among them — over every FORM a trust
//!   policy can take, which is wider than the three rows this suite read; the two refusal
//!   classes together on one mounted emulator are `data_access_role_refusal_classes.rs`;
//! * what a started job's run writes and how its id resolves is `snomedct_inference.rs`, which
//!   this suite's own header already named for exactly those rows, beside
//!   `snomedct_attribute_concepts.rs`;
//! * the refusal of a `JobId` the family holds no job for is `absent_job_refusal.rs`, over
//!   every per-id job operation of every family.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release, and the merge gate refuses
//! every fix while it is over. A second driving of rules the owning crate pins over wider
//! tables, on the heaviest harness in this workspace, is the coverage that costs that binary
//! the most and buys the least. `automod` declares one module per `.rs` file beside it and the
//! tooling that emptied this one cannot remove a file; the next change that can delete a path
//! should remove it.
