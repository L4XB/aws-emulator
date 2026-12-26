// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, the way the other empty suite files beside it do
//! (`opensearch_log_publishing_turned_on_by_an_update`,
//! `opensearch_domain_vpc_network_interfaces`): `automod` declares this file as a module of
//! this target with nothing in it.
//!
//! What it read — a domain publishing `AUDIT_LOGS` only while fine-grained access control is
//! enabled on it, so a create or a configuration change that would leave it publishing that
//! log type without that boundary is refused `ValidationException` (HTTP 400) with the
//! service's own prerequisite sentence and changes nothing — moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! audit_log_publishing_prerequisite.rs`, which mounts Amazon CloudWatch Logs beside that
//! service on ONE shared engine exactly as `core/router/src/lib.rs` mounts them, grants each
//! destination group through that service's own `PutResourcePolicy` and drives the same table
//! of rows through both calls that take `LogPublishingOptions` — so nothing it asserted is
//! unasserted now.
//!
//! It belongs there rather than here because this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release: a suite that needs ONE service and its own neighbours costs that
//! budget nothing in that service's own test binary. The file itself stays only because the
//! fixer tool set that wrote it can write a file but not remove one; the next change able to
//! delete a path should remove it.
