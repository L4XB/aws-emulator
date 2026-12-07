Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: bf1d58b30794d670a5c080373616f41a2792afea

# UpdateRoutingControlStates takes the batch's cluster from its first entry instead of from the endpoint it was reached at

_Filed: 2026-12-07T12:30:21Z_
_Operation: UpdateRoutingControlStates | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf1d58b30794d670a5c080373616f41a2792afea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The batch update enforces that all entries live in ONE cluster, but that cluster is whatever the FIRST entry resolves to — the handler never reads the cluster whose endpoint the request was actually sent to, even though the comment above the check states the rule as a property of the endpoint ("A cluster endpoint only serves its own cluster"). As a result a batch sent to cluster A's published endpoint whose entries all name cluster B's routing controls is accepted and commits B's switches, while the sibling `ListRoutingControls` at that same endpoint will not even report those controls. The refusal message the handler emits for a mixed batch is also derived from the first entry ("All routing controls in the request must be in cluster {first}"), so which cluster a batch is held to depends on entry order rather than on the address the request reached.

The crate already has the helper for the endpoint's cluster (`crate::service::cluster_endpoint::AddressedCluster::of` / `hosts`), used by `ListRoutingControls` and by nothing else.

## Evidence

The check derives the cluster from the entries, not the endpoint — `src/ops/update_routing_control_states.rs:304-321`:
```
            let cluster = plane
                .cluster_for_update(&entry.routing_control_arn)
                .map_err(update_refused)?;

            // A cluster endpoint only serves its own cluster, so one batch cannot
            // span two of them.
            match &batch_cluster {
                Some(first) if first != cluster => {
                    return Err(entry_arn_refused(
                        format!(
                            "All routing controls in the request must be in cluster {first}"
                        ),
```
No cluster-endpoint term appears anywhere in this handler: `grep -n 'AddressedCluster|addressed' src` matches only `src/state.rs`, `src/service/cluster_endpoint.rs` and `src/ops/list_routing_controls.rs:301,308,320`.

Sibling handler that holds a request to the addressed cluster — `src/ops/list_routing_controls.rs:296-301`:
```
        // WHICH cluster this listing is about: the one whose endpoint the request was sent
        // to, read from the request's own address before any store is consulted.
...
        let addressed = crate::service::cluster_endpoint::AddressedCluster::of(ctx.parts());
```
The crate's own statement of the rule — `src/service/cluster_endpoint.rs:6-10`:
```
//! This is the CLUSTER (data) plane of Route 53 ARC, and a client reaches it at an endpoint
//! of ONE cluster: "You access one of the endpoints for the cluster to get or update the
//! routing control state" ... there is no endpoint of this API that stands for the account.
```
and the suite that pins the listing side says the two must not disagree — `tests/all/cluster_scoped_listing.rs:14-15`:
```
//! The same rule is what the batch update already holds a request to ("A cluster endpoint
//! only serves its own cluster"), so the two cannot disagree.
```
Test coverage: the batch rows in `tests/all/routing_control_toggle.rs:1110-1128` ("a batch spanning two clusters", both orderings) dial the emulator's own endpoint (`tests/all/common.rs:126` `.uri("/")`, which names no cluster), so nothing pins the cross-endpoint case.

## Steps to Reproduce

1. Create cluster A and cluster B through the recovery-control-config plane, with a control panel and two routing controls on cluster B.
2. Read cluster A's published data-plane endpoint from DescribeCluster.
3. POST `X-Amz-Target: ToggleCustomerAPI.UpdateRoutingControlStates` to cluster A's endpoint with `UpdateRoutingControlStateEntries` naming both of cluster B's routing controls with `RoutingControlState: "On"`.
4. Observe 200 and both of B's switches moved, even though `ListRoutingControls` at cluster A's endpoint reports neither control (src/ops/list_routing_controls.rs:320).
5. Send the same batch with one entry from cluster A and one from cluster B: which cluster the refusal names ("All routing controls in the request must be in cluster <arn>") depends on the entry order, not on the endpoint dialled.
