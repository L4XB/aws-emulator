Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: bf1d58b30794d670a5c080373616f41a2792afea

# UpdateRoutingControlState moves a switch of any cluster whatever cluster endpoint it was reached at

_Filed: 2026-12-07T12:30:21Z_
_Operation: UpdateRoutingControlState | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf1d58b30794d670a5c080373616f41a2792afea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The single-entry update resolves and commits the named routing control without ever consulting the cluster whose endpoint the request reached, so a request sent to cluster A's published endpoint can move a routing control hosted on cluster B. The crate reads the addressed cluster in `ListRoutingControls` only; here nothing is held to it, which makes this handler and the listing disagree about the same resource at the same endpoint: the control the update just moved is not one the listing at that endpoint reports, and a listing filtered by its panel is refused `ResourceNotFoundException`. The crate's own reading of the cluster endpoint names the update path explicitly ("to get or update the routing control state"), and the helper to apply it (`AddressedCluster::of` / `hosts`) already exists and is already called by a sibling handler.

## Evidence

The handler drives the write path with no cluster-endpoint term — `src/ops/update_routing_control_state.rs:245-257`:
```
        // Resolve, gate and move the switch under ONE pair of guards, so neither the
        // control nor a rule guarding it can change between the checks and the write.
        let mut plane = stores.lock();
...
        let committed = plane
            .update_states(
                &[(input.routing_control_arn.clone(), new_state)],
                input.safety_rules_to_override.as_deref(),
            )
```
and `crate::state::DataPlane::update_states` resolves only against the registry — `src/state.rs:438-442`:
```
        // An ARN the control plane minted nothing for addresses no resource at all, which
        // is answered before any rule is consulted.
        for (routing_control_arn, _) in proposed {
            self.cluster_for_update(routing_control_arn)?;
        }
```
Sibling handler that does apply the endpoint's cluster — `src/ops/list_routing_controls.rs:301,320`:
```
        let addressed = crate::service::cluster_endpoint::AddressedCluster::of(ctx.parts());
...
        let controls = plane.routing_controls_in(addressed, filter);
```
The crate states the rule for the update path too — `src/service/cluster_endpoint.rs:6-10`:
```
//! This is the CLUSTER (data) plane of Route 53 ARC, and a client reaches it at an endpoint
//! of ONE cluster: "You access one of the endpoints for the cluster to get or update the
//! routing control state" ... there is no endpoint of this API that stands for the account.
```
and `src/state.rs:52-56`: "a request that reached a cluster's own published endpoint ... is about that cluster, so the resources this endpoint reports for it are the ones that cluster hosts and no other".
Test coverage: `tests/all/published_cluster_endpoint.rs:190-220` only updates a control of the cluster whose endpoint it dials, and `tests/all/routing_control_toggle.rs` dials `"/"` (`tests/all/common.rs:126`), which names no cluster — so no test pins the cross-cluster update.

## Steps to Reproduce

1. Create cluster A and cluster B through the recovery-control-config plane, each with a control panel and a routing control.
2. Read cluster A's published data-plane endpoint from DescribeCluster.
3. POST `X-Amz-Target: ToggleCustomerAPI.UpdateRoutingControlState` to cluster A's endpoint with `RoutingControlArn` = cluster B's routing control and `RoutingControlState: "On"`.
4. Observe 200 and that B's switch moved (read it back at cluster B's endpoint).
5. Call `ListRoutingControls` at cluster A's endpoint: the control just moved is not reported there, and filtering by its control panel is refused `ResourceNotFoundException` — the write path and the listing disagree about what this endpoint serves.
