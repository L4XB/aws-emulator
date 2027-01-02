// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite whose rows the OWNING crate already carries.
//!
//! What it drove: `ResourceNotFoundException`'s `ResourceType` and `Message` over every
//! Connector for SCEP operation that answers that error, with Amazon Web Services Private CA
//! mounted beside it so the create's unresolvable `CertificateAuthorityArn` is answered by the
//! service that owns the referenced resource.
//!
//! Where those rows now live, row for row, in
//! `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/`:
//!
//! * `not_found_subject_vocabulary.rs` — the same six operations (both creates and the four
//!   reads), the same word-per-call rule and the same sentence, over a table that also mounts
//!   Private CA beside this service;
//! * `error_resource_type_vocabulary.rs` — the same member across all three error classes that
//!   model it, so the not-found word is pinned beside the conflict and quota words;
//! * `resource_not_found_message.rs` — the sentence itself;
//! * `challenge_metadata.rs`, `connector_lifecycle.rs` and `reader_status_independence.rs` — the
//!   positive control this suite's second test drove: the same ARN forms, for resources that DO
//!   exist, served 200 by each of those reads.
//!
//! Why it is a husk rather than gone: this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget, so a driving
//! that the owning crate already carries is the reach bought most cheaply — the same trade the
//! sibling husks of this directory record. The file itself stays only because the fixer tool set
//! can write a file but not remove one; `automod` declares it as an empty module, which runs no
//! test and compiles to nothing. The next change able to delete a path should delete it.
