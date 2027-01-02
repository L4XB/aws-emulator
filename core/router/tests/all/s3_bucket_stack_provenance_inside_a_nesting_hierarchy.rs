// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving of a rule its sibling pins, kept
//! because `automod` declares one module per `.rs` file beside it and the tool set that emptied
//! this one can write a file but not remove it.
//!
//! What it held: the three `aws:cloudformation:*` tags a bucket carries when the stack that
//! declared it is itself a NESTED stack — the stack-level tags of every level with the innermost
//! declaration winning a collided key, and the three records naming the innermost stack rather
//! than the root the client deployed — read back through Amazon S3's own `GetBucketTagging`.
//!
//! Who holds that rule now: [`super::s3_bucket_stack_provenance_deployment_paths`], which pins
//! the rule itself — that a provisioned bucket carries the stack-level tags in force plus
//! `aws:cloudformation:stack-name`, `aws:cloudformation:stack-id` and
//! `aws:cloudformation:logical-id` naming the stack that declared it and the logical id it is
//! declared under, over how the bucket came to exist and what the template states — and
//! [`super::s3_bucket_tag_read_modify_write_on_a_stack_bucket`], which pins that a caller's own
//! tag writes leave those three as CloudFormation set them. What this file added was the same
//! stamping driven again over one more axis, the DEPTH of the declaring stack.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving of a rule a sibling already pins over a wider table is the
//! coverage that costs that binary the most and buys the least. The next change able to delete a
//! path should delete this one.
