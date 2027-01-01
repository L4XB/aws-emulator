// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of rules its neighbours and the owning crates
//! pin over wider tables, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the PRINCIPAL scope of one KMS key-policy deny, observed across three sessions
//! at once — two functions running the role the deny named and one running another role, each
//! reading an object sealed under a customer-managed key through the AWS SDK inside the running
//! handler, over the phases of a `PutKeyPolicy` lifecycle (no deny, a deny naming one role, a
//! deny naming the other, no deny again) and over both references a write can name the key by
//! (the ARN KMS minted and the bare key id).
//!
//! Who holds each axis of that rule now, each over a wider table:
//!
//! * the DECISION itself — which authority an SSE-KMS read is decided by, an explicit deny
//!   beside an allow among them, scoped by key, by object and by service path — by the owning
//!   crate's own
//!   `services/service-com-amazonaws-s3-amazons3/tests/all/sse_kms_decrypt_authorization.rs`,
//!   which tables the authority asked, the kind of caller, the condition a statement is scoped
//!   by and the object's own encryption;
//! * WHICH documents reach a function's own session, each key carrying the document it was
//!   created with, by [`crate::lambda_runtime_sdk_reads_an_sse_kms_object`]; and a handler's OWN
//!   `kms:Decrypt` by [`crate::lambda_in_function_kms_grant_and_key_policy`];
//! * that a read is decided as a SESSION of the function's execution role, and which identity
//!   that session carries, by [`crate::lambda_execution_role_session_identity`] and
//!   [`crate::lambda_execution_role_decides_every_service_it_calls`].
//!
//! What is knowingly given up: those readings observed on three sessions of two roles in one
//! process, so a deny that reached only the session it was first observed on is no longer
//! caught by a suite of this target. The decision is taken per read by the authority the S3
//! crate's suite tables, which is where a per-session leak would have to be introduced.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release, so no fix of any service lands while it is over. A second driving of
//! rules the owning crates pin over wider tables, through the heaviest harness in this target
//! (six crates, a CloudFormation-archived deployment package and a real Python runtime per
//! row), is the coverage that costs that binary the most and buys the least, which is why this
//! file is the one that gave way — exactly as its own sibling
//! [`crate::lambda_in_function_sse_kms_read_follows_the_live_key_policy`] gave way before it.
//!
//! Restoring it belongs with a structural fix for the ceiling (the one `tests/all` target
//! split, which a fixer may not do), or with a port into the owning crate's own target, which
//! mounts KMS, Amazon S3, IAM, the token service and Lambda on one engine already and builds a
//! deployment package without CloudFormation. `automod` declares this file as an empty module,
//! which runs no test; the next change able to delete a file should delete it.
