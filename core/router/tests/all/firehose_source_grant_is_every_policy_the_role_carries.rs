// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — its rule is pinned by the Firehose crate's own
//! source-retrieval family, which mounts the same five services on one engine.
//!
//! It held that what a Kinesis-sourced stream may retrieve follows EVERY policy its source role
//! carries, read at each attempt: a role one call short of the read set retrieves nothing and
//! reports that call under the fixed `errorCode` `Kinesis.AccessDenied`, and the moment any
//! policy of that role states the missing call the retrieval is made, with nothing recreated and
//! the records it never took still in the source.
//!
//! That rule is now read over the same five services — Kinesis Data Streams, IAM, Firehose,
//! Amazon S3 and CloudWatch Logs, on ONE engine exactly as `core/router/src/lib.rs` mounts them
//! — in the crate that owns it, whose test target links that crate's own dependency closure
//! instead of every service crate: `kinesis_source_read_refusal` spans which call the role is
//! short of, the permissions that withhold it (an `Allow` stopping short of it, a grant scoped
//! to another stream, an explicit `Deny` beside a grant of everything) and the grant added IN
//! PLACE that makes the next attempt deliver, and `kinesis_source_role_authorization` spans the
//! FORMS a grant arrives in, including one carried by an attached managed policy beside the
//! role's inline one — which is the same "every policy the role carries" reading.
//!
//! The sibling suites that ask it of streams a STACK deployed —
//! `cfn_deployed_firehose_under_permissioned_source_stack` and
//! `cfn_firehose_source_grant_forms_restore_each_retrieval` — are where the deployed-stack half
//! of it still lives.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
