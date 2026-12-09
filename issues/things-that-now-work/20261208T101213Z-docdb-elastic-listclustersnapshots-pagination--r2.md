Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c

# ListClusterSnapshots mints its cursor before applying clusterArn/snapshotType, so it returns a nextToken when no more matching data exists

_Filed: 2026-12-08T10:12:13Z_
_Operation: ListClusterSnapshots | Class: pagination_

> _Note: this issue was identified against the code base at commit `2c4d8eb63f4c49d4dbdcef3f969a4694a0c5667c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListClusterSnapshots` walks the snapshot map and checks "is the page full?" BEFORE it applies the two filters the request carried (`clusterArn`, `snapshotType`). The consequence: as soon as the page is full, the cursor is minted at the very next record the walk visits, even when that record — and every record after it — is excluded by the filters. The response therefore carries a `nextToken` although there is no further data the request would ever be answered with, and the page the client fetches with that token reports zero snapshots (and no token).

The model states the opposite rule for this very member: `ListClusterSnapshotsOutput$nextToken` documents that "If there is no more data in the responce, the `nextToken` will not be returned."

The crate already implements the compliant order in a sibling listing: `ListPendingMaintenanceActions` applies its "this record contributes nothing" filter FIRST and only then asks whether the page is full, so it carries the walk past excluded records and emits no cursor when nothing further qualifies. `ListClusters` (which has no filter at all) is likewise compliant. `ListClusterSnapshots` is the only one of the three listings that can hand back a cursor for data that does not exist.

The existing test pins the current shape, but the reason it states is purely mechanical ("the page-size check is reached before the filters") and cites no model text; the quoted `nextToken` sentence contradicts the behaviour that reason produces.

## Evidence

Model (smithy_query query="doc" shape="ListClusterSnapshotsOutput" member="nextToken"), and the identical sentence on `ListClusterSnapshotsInput$nextToken`:
  "A pagination token provided by a previous request. If this parameter is specified, the response includes only records beyond this token, up to the value specified by max-results.
   If there is no more data in the responce, the `nextToken` will not be returned."

Handler — cursor minted ahead of both filters, services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/list_cluster_snapshots.rs:208-230:
```
208            record.settle_reported();
209            if snapshots.len() == page_size {
210                // The next page resumes at this key and re-applies the filters, so a
211                // record a filter skips is neither lost nor listed twice.
212                next_token = Some(state::encode_page_token(
213                    state::CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG,
214                    snapshot_arn,
215                ));
216                break;
217            }
218            if input
219                .cluster_arn
220                .as_deref()
221                .is_some_and(|wanted| wanted != record.cluster_arn)
222            {
223                continue;
224            }
225            if wanted_type
...
229                continue;
230            }
```

Sibling listing of THIS crate, filter first and page check second — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/list_pending_maintenance_actions.rs:186-196:
```
186            record.settle_reported();
187            if record.pending_maintenance_actions.is_empty() {
188                continue;
189            }
190            if resource_pending_maintenance_actions.len() == page_size {
191                next_token = Some(state::encode_page_token(
192                    state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
193                    cluster_arn,
194                ));
195                break;
196            }
```

Test coverage that demonstrates the symptom and states its (implementation-shaped) reason — services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/tests/all/cluster_snapshot_listing.rs:352-358:
```
352 async fn list_cluster_snapshots_pages_a_filtered_selection_exactly_once() {
353     // A filter and paging together: the page-size check is reached before the
354     // filters, so a page of a filtered walk can be shorter than `maxResults` and a
355     // page can even be empty while the previous one carried a cursor. Whatever the
356     // page shapes, the walk must report the filtered subset exactly once and nothing
357     // outside it.
```
That "a page can even be empty while the previous one carried a cursor" is exactly the state the quoted model sentence forbids: the previous response returned a `nextToken` when there was no more data behind it. Other coverage of this walk: tests/all/snapshot_listing_is_repeatable.rs, tests/all/pagination_cursor_is_per_listing.rs, tests/all/paged_reads_settle_every_record_visited.rs.

## Steps to Reproduce

1. Create two clusters, A and B (`POST /cluster`).
2. Create 25 snapshots of A and 25 snapshots of B, interleaved (`POST /cluster-snapshot`), so the two clusters' snapshots are mixed in `snapshotArn` order inside the store's BTreeMap.
3. Page the filtered listing: `GET /cluster-snapshots?clusterArn=<A>&maxResults=20`, then follow each returned `nextToken`.
4. Observe a response that carries a `nextToken` whose next page reports `snapshots: []` and no token — the walk minted the cursor at a snapshot of cluster B (excluded by the filter) at src/ops/list_cluster_snapshots.rs:209-216, before the filter at :218-224 could skip it. The crate's own test tests/all/cluster_snapshot_listing.rs:352-358 states this page shape is reachable.
5. Contrast with `GET /pending-actions?maxResults=<n>` over clusters where only some have pending actions: src/ops/list_pending_maintenance_actions.rs:187-196 skips the non-contributing records before the page check, so that listing never hands back a cursor for data that does not exist.
