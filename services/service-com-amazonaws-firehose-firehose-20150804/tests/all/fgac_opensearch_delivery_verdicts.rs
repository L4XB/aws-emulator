// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — what it read is pinned by the suites beside it.
//!
//! It was the router suite that delivered a Firehose stream into an Amazon OpenSearch Service
//! domain running fine-grained access control, brought into this crate so the router's one test
//! target — which links every service crate of the workspace — would stop carrying it. While it
//! was in flight the same split landed on the mainline: the delivery half is read by
//! [`super::opensearch_fgac_destination_delivery`] in this crate, over a role a role mapping
//! binds and a role nothing binds, and the CLUSTER's own verdicts are read in the Amazon
//! OpenSearch Service crate's own fine-grained-access-control suites, each on the address the
//! domain publishes. Nothing is left for a second copy here to add.
//!
//! The file is left without items rather than carrying a suite that asserts what its siblings
//! already do.
