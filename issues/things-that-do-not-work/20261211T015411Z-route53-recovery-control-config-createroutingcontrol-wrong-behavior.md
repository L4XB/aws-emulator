Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.route53recoverycontrolconfig#Route53RecoveryControlConfig
Issue-Commit: c1cce34a3cfae26e6f207eacea3251e718838c6e

# CreateRoutingControl fingerprints the raw optional ControlPanelArn, so a replay that spells the default panel the other way is refused 409

_Filed: 2026-12-11T01:54:11Z_
_Operation: CreateRoutingControl | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c1cce34a3cfae26e6f207eacea3251e718838c6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every create of this crate builds an idempotency fingerprint for the request a `ClientToken` stands for, and `CreateCluster` normalises its optional member's DEFAULT into that fingerprint before comparing: `NetworkType` is resolved to `IPV4` first, then fingerprinted, so a replay that omits the member and a replay that spells `IPV4` out are the SAME request and the first cluster is returned.

`CreateRoutingControl` has exactly the same shape of optional member — `ControlPanelArn`, which the handler itself resolves to `cluster.default_control_panel_arn` when absent — but it fingerprints the RAW `Option` (empty string when omitted) and only resolves the default AFTERWARDS, further down the same handler. The two spellings of one request therefore fingerprint differently.

Consequence: `CreateRoutingControl` with `ClientToken: T` and no `ControlPanelArn` creates a control in the cluster's default panel. A retry under the same token that names that same default panel explicitly (or, the other way round, a first call that named it explicitly followed by a retry that omits it) hits `TokenOutcome::Mismatch` and is refused `ConflictException` (409) "ClientToken was already used for a CreateRoutingControl request with different parameters" — even though the parameters denote the identical resource in the identical panel, which the handler's own default-resolution rule says so. The sibling create's normalisation is the helper this path needs and skips.

## Evidence

The sibling normalises the default BEFORE fingerprinting — `src/ops/create_cluster.rs:196-201`:
```
        // `NetworkType` is an enum member with no declared default, so a cluster
        // created without one is the IPv4 cluster AWS creates by default.
        let network_type = input
            .network_type
            .clone()
            .unwrap_or_else(|| DEFAULT_NETWORK_TYPE.to_string());
```
and `src/ops/create_cluster.rs:224-230`:
```
        // The request this `ClientToken` stands for, so a replay of the SAME request
        // returns the first cluster and a replay with different parameters is refused.
        let fingerprint = format!(
            "{}|{network_type}|{}",
            input.cluster_name,
            crate::state::tags_fingerprint(input.tags.as_ref())
        );
```
(the fingerprint interpolates `network_type`, the DEFAULTED value, not `input.network_type`).

This handler fingerprints the raw option — `src/ops/create_routing_control.rs:202-207`:
```
        let fingerprint = format!(
            "{}|{}|{}",
            input.cluster_arn,
            input.control_panel_arn.as_deref().unwrap_or_default(),
            input.routing_control_name
        );
```
and only resolves the default afterwards, 40 lines later — `src/ops/create_routing_control.rs:246-251`:
```
        // `ControlPanelArn` is optional: without it the routing control belongs to the
        // cluster's default control panel.
        let panel_arn = match input.control_panel_arn.clone() {
            Some(arn) => arn,
            None => cluster.default_control_panel_arn.clone(),
        };
```

The refusal the mismatched fingerprint produces — `src/ops/create_routing_control.rs:218-227`:
```
            crate::state::TokenOutcome::Mismatch => {
                return Err(CreateRoutingControlErrorModeled::ConflictException(
                    ConflictException {
                        message: "ClientToken was already used for a CreateRoutingControl \
                                  request with different parameters"
                            .to_string(),
                    },
                )
                .into());
            }
```

The store's own statement of what a fingerprint is for — `src/state.rs:656-658`:
```
    /// The request the first call carried, so a token replayed with different
    /// parameters is distinguishable from a true retry.
    fingerprint: String,
```

Test coverage: the idempotency suite never replays a token across the two spellings of `ControlPanelArn`. `tests/all/recovery_control_lifecycle.rs:539-543` (`a_replayed_client_token_returns_the_first_resource`) replays identical bodies only — `json!({ "ClusterName": "idem", "ClientToken": "token-a" })` twice and the panel case at lines 582-599 — and `tests/all/recovery_control_lifecycle.rs:904` (`a_routing_control_without_a_panel_lands_in_the_default_panel`) exercises the omitted form without a `ClientToken`. So nothing pins the current fingerprint.

## Steps to Reproduce

1. `POST /cluster` with `{"ClusterName":"idem-rc"}` -> note `ClusterArn`; read the default panel ARN from `GET /controlpanels?ClusterArn=<cluster>` (the entry with `DefaultControlPanel: true`).
2. `POST /routingcontrol` with `{"ClusterArn":"<cluster>","RoutingControlName":"rc-1","ClientToken":"tok-1"}` (no `ControlPanelArn`) -> 200; the control lands in the default panel.
3. Replay the same logical request, naming the panel the first call resolved to: `POST /routingcontrol` with `{"ClusterArn":"<cluster>","ControlPanelArn":"<default panel arn>","RoutingControlName":"rc-1","ClientToken":"tok-1"}`.
4. Observe `ConflictException` (409) "ClientToken was already used for a CreateRoutingControl request with different parameters". Expected, by the normalisation `CreateCluster` applies to its own optional member's default: the first routing control returned, as for any replay of the same request.
5. Compare with the cluster path: `POST /cluster {"ClusterName":"idem-c","ClientToken":"tok-2"}` then `POST /cluster {"ClusterName":"idem-c","NetworkType":"IPV4","ClientToken":"tok-2"}` -> the SAME cluster is returned, because the default was folded into the fingerprint first.
