// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of the CloudTrail
//! management-event fan-out, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the GLOBAL half of that fan-out — one rule pinned to several event names of one
//! global service, a twin of it in a second Region, and the writes those names cover — driven
//! against the binary a client starts.
//!
//! The rule — while a trail logs management events of a call's class, every control-plane call the
//! account serves is also published onto the default bus of the Region the record is filed in,
//! with `source` `aws.<endpoint-prefix>`, `detail-type` `AWS API Call via CloudTrail` and the
//! record as `detail`, reaching a rule of that Region's bus and no other Region's — is spanned,
//! row for row and over both the regional and the global service, by
//! [`crate::cloudtrail_api_call_events_by_region`] in process, and the STARTED-binary channel for
//! it is pinned beside this file by
//! [`crate::cloudtrail_api_call_events_on_a_started_emulator`].
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate and every router suite, and it had reached the size ceiling the x86-64 release
//! links under — a second driving of a rule its siblings already pin is the coverage that costs
//! that binary the most and buys the least, and a suite that STARTS the binary carries the
//! largest body of all. It is to be removed by any change that can delete a path.
