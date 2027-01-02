// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — an EMPTY suite, the husk of a second driving of a chain its siblings pin, kept
//! because `automod` declares one module per `.rs` file beside it and the tool set that emptied
//! this one can write a file but not remove it.
//!
//! What it held: the S3 `Object Created` -> EventBridge -> Lambda -> `CreateInvalidation` chain
//! driven in a Region the caller chooses, with every step of its provisioning polled to the
//! settled state a client waits for, and with the rule scoped to the bucket by
//! `detail.bucket.name` rather than by `resources`.
//!
//! Who holds that chain now:
//! [`super::s3_eventbridge_invalidation_chain_wired_by_api_calls`], which drives every hop —
//! the bucket's `EventBridgeConfiguration`, the rule's own `EventPattern`, the target function's
//! resource-based policy and the execution role's identity policy — breaking and repairing each
//! one in turn and reading CloudFront's own `ListInvalidations`/`GetInvalidation` records back,
//! and [`super::s3_eventbridge_pipeline_repair_delivers_the_next_event`], which pins that the
//! event published while a fault stands is withheld and the same write after the repair carries
//! through. What this file added was the same chain driven again over one more axis, the Region
//! it is provisioned in and the envelope member the rule is scoped by.
//!
//! Why it is empty rather than absent: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it stands at the size ceiling the x86-64 release links
//! under — a binary that does not link blocks every release, and the merge gate refuses every fix
//! while it is over. A second driving of a chain siblings already pin, through the heaviest
//! harness in this target, is the coverage that costs that binary the most and buys the least.
//! The next change able to delete a path should delete this one.
