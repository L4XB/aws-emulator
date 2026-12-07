Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: bf1d58b30794d670a5c080373616f41a2792afea

# GetRoutingControlState ignores the cluster endpoint it was reached at and serves any cluster's routing control

_Filed: 2026-12-07T12:30:21Z_
_Operation: GetRoutingControlState | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf1d58b30794d670a5c080373616f41a2792afea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

GetRoutingControlState resolves the `RoutingControlArn` straight against the control plane's registry with no cluster-endpoint scoping. Its sibling `ListRoutingControls` in the same crate reads the cluster the request was addressed to (`AddressedCluster::of(ctx.parts())`) and reports only the routing controls that cluster hosts, refusing a control panel of another cluster as `ResourceNotFoundException`. So the two operations of this one API disagree about what a cluster endpoint serves: a `GetRoutingControlState` sent to cluster A's published endpoint for a routing control hosted on cluster B answers 200 with that control's state, while the unfiltered listing at the very same endpoint does not report that control at all (and a filter naming its panel is answered not-found). The handler's own module doc claims the narrower behaviour it does not implement.

The helper the fix needs already exists in the crate (`crate::service::cluster_endpoint::AddressedCluster`, with `hosts()`), and `DataPlane::routing_control` is the one lookup that takes no `addressed` argument while its two neighbours do.

## Evidence

Handler doc claims cluster-endpoint scoping — `src/ops/get_routing_control_state.rs:4-6`:
```
//! IMPLEMENTED: a pure READ of the routing controls this cluster endpoint serves —
//! the control plane's registry joined with this service's switches, through
//! `crate::state`.
```
but the lookup consults no cluster at all — `src/ops/get_routing_control_state.rs:210-218`:
```
        let plane = stores.lock();
        let Some(control) = plane.routing_control(&input.routing_control_arn) else {
```
and `src/state.rs:206-212`:
```
    /// The routing control stored under `arn`, if the control plane holds one.
    pub fn routing_control(&self, arn: &str) -> Option<RoutingControl> {
        self.registry
            .routing_controls
            .get(arn)
```
Sibling handler that DOES hold the request to the addressed cluster — `src/ops/list_routing_controls.rs:301,308,320`:
```
        let addressed = crate::service::cluster_endpoint::AddressedCluster::of(ctx.parts());
...
            if !plane.holds_control_panel(addressed, control_panel_arn) {
...
        let controls = plane.routing_controls_in(addressed, filter);
```
The crate states the rule as a property of the whole API — `src/state.rs:52-56`:
```
//! WHICH of them one request addresses is narrower still, because this is a CLUSTER
//! endpoint API: a request that reached a cluster's own published endpoint
//! ([`crate::service::cluster_endpoint`]) is about that cluster, so the resources this
//! endpoint reports for it are the ones that cluster hosts and no other
```
and `src/service/cluster_endpoint.rs:6-10` grounds it on the model sentence that names the GET as well:
```
//! This is the CLUSTER (data) plane of Route 53 ARC, and a client reaches it at an endpoint
//! of ONE cluster: "You access one of the endpoints for the cluster to get or update the
//! routing control state", and "you must specify Regional endpoints when you work with API
//! cluster operations" — there is no endpoint of this API that stands for the account.
```
Test coverage: `tests/all/cluster_scoped_listing.rs` exercises the scoping for the LISTING only; the get-side tests dial the emulator's own endpoint (`tests/all/common.rs:126` `.uri("/")`, which names no cluster) or a cluster's own control (`tests/all/published_cluster_endpoint.rs:139-184`), so no test pins cross-cluster gets.

## Steps to Reproduce

1. Through the recovery-control-config plane, create cluster A and cluster B, a control panel on each, and one routing control in each panel.
2. Read cluster A's published data-plane endpoint from DescribeCluster (`Cluster.ClusterEndpoints[].Endpoint`).
3. POST `X-Amz-Target: ToggleCustomerAPI.GetRoutingControlState` to cluster A's endpoint with `RoutingControlArn` = cluster B's routing control.
4. Observe 200 with B's `RoutingControlState`/`RoutingControlName`.
5. At the same endpoint call `ListRoutingControls` with no filter: B's control is absent (src/ops/list_routing_controls.rs:320), and `ListRoutingControls` filtered by B's control panel is refused `ResourceNotFoundException` "Control panel not found: '<arn>'" — the two operations disagree about what this endpoint serves.
