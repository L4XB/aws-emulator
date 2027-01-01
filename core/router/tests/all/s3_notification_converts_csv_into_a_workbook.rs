// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the artifact-BYTES reading of an armed Lambda notification,
//! kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: an `s3:ObjectCreated:*` configuration filtered to a `raw/` prefix and a
//! `.csv` suffix, a `python3.12` handler that builds an OPC spreadsheet package from the
//! delivered object and stores it through its own credentials, and three digests of the
//! stored package — the handler's own, the handler's read-back and the client's — compared
//! against each other, beside the media type the write stamped and a second admitted write
//! made after the first conversions were read.
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired:
//! [`crate::s3_notification_pipeline_lifecycle`] drives the SAME wiring — the same armed
//! filtered configuration and the same package-building handler — and pins that the stored
//! object opens as a package, carries its OPC parts and holds the source rows, over signed
//! requests and through the teardown that follows; the Amazon S3 crate's own
//! `notification_lambda_handler_run` spans what the key-name filter admits and its
//! `notification_suffix_rule_case_symmetry` spans the case of a rule's own value. What is
//! NOT retained, stated plainly: the digest comparison itself — that the bytes the handler
//! wrote are the bytes a client reads rather than a package that merely opens — and the
//! served `Content-Type` of the handler's write.
//!
//! `s3_notification_key_filter_is_literal.rs` beside it names this file and
//! `s3_notification_delivers_once_per_object_write.rs` as the two that carry the
//! assembled-router table of a key differing from an admitted one only in case, each
//! deploying its estate with one `CreateStack`; that table stays with the second of them.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose setting a
//! sibling already drives, over a handler this target runs nowhere else, is where that reach
//! is bought most cheaply. The fixer tool set that wrote this can write a file but not remove
//! one; the next change able to delete a path should delete it.
