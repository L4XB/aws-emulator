// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, the way the other empty suite files beside it do
//! (`cloudtrail_read_write_class_of_another_services_call`,
//! `generated_root_declares_its_suite_directory`): `automod` declares it as a module of this
//! target with nothing in it.
//!
//! The sequence it drove — create an Amazon OpenSearch Service domain, poll it to readiness,
//! drive the index API on it, then upgrade its engine and read the indexes back — needs ONE
//! service, so it is pinned in that service's own crate, by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! fresh_domain_readiness_and_upgrade.rs`, which drives the same `restJson1` wire path through
//! a router with that service mounted and reaches the per-operation helpers its sibling suites
//! already own instead of carrying a second copy of them. It belongs there rather than here
//! because this binary links every service crate and every suite of this directory and is
//! already at the size the merge gate may link.
