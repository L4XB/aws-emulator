// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read, over the assembled router, that the three services behind the one `personalize`
//! SigV4 signing name each claim only their own traffic — the two restJson1 data planes by the
//! URI path space their models declare, the awsJson1_1 control plane by its `X-Amz-Target`
//! prefix — so no request of the family is answered `AmbiguousService` (two claimants) or
//! `UnknownService` (none).
//!
//! That rule is pinned by live suites that mount the SAME three services on one engine and
//! assert each service's OWN answer rather than the absence of a routing refusal, which no
//! request reaches unless exactly one service claimed it:
//!
//! * [`crate::personalize_trained_catalog_column_spellings`], beside this file, where the
//!   catalog the control plane ingested decides the items and the metadata the runtime plane's
//!   own answer carries — all three wire forms plus Amazon S3, in one estate;
//! * the control-plane crate's own `dataset_group_lifecycle/filter_activation` suite, where a
//!   filter created through the control plane (`X-Amz-Target`) decides what
//!   `GetRecommendations` (`POST /recommendations`) answers after `PutEvents` (`POST /events`)
//!   has streamed interactions into it.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of a rule the suites above already pin is that budget spent twice. It asserts
//! nothing, on purpose.
