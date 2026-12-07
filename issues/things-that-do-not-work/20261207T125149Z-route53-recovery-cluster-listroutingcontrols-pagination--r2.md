Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Commit: 674317b97fc776176c916759a2ea6cd07dbd6b4a

# NextToken is bound to the ControlPanelArn filter but not to the cluster endpoint that decides the listing set

_Filed: 2026-12-07T12:51:49Z_
_Operation: ListRoutingControls | Class: pagination_

> _Note: this issue was identified against the code base at commit `674317b97fc776176c916759a2ea6cd07dbd6b4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

ListRoutingControls encodes its cursor as (the `ControlPanelArn` filter, the ARN the next page resumes at) and, on read-back, refuses a token whose encoded filter differs from the one THIS request carries. But the filter is only ONE of the two things the handler itself uses to decide which routing controls are listed: the other is the cluster whose endpoint the request was sent to (`AddressedCluster::of(ctx.parts())`), which the handler computes a few lines earlier and passes to `routing_controls_in` / `holds_control_panel`. The cursor records nothing about it and `decode_cursor` never re-binds it.

Consequence: a `NextToken` issued by an unfiltered call at cluster A's published endpoint decodes cleanly at cluster B's published endpoint (both encode the empty filter), and the page is served with HTTP 200 out of B's set, resumed at a position taken from A's walk — so every routing control of B whose ARN sorts below that position is silently omitted from the answer, and the client is handed a page that continues no walk it ever made. The same holds between the emulator's own account-wide endpoint (which the crate deliberately answers the account's whole set for) and any cluster endpoint. The crate already refuses exactly this class of token when the OTHER determinant of the set differs (`"one issued for another ControlPanelArn"` → `ValidationException` 400), so the two determinants of the same listing are treated inconsistently, and a token issued for a different set turns an error into a partial success.

## Evidence

The cursor binds only the panel filter — services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/src/ops/list_routing_controls.rs:152-176:
```
fn encode_cursor(control_panel_arn: Option<&str>, resume_at: &str) -> String {
    hex::encode(format!(
        "{CURSOR_VERSION}|{}|{resume_at}",
        control_panel_arn.unwrap_or_default()
    ))
}
...
fn decode_cursor(token: &str, control_panel_arn: Option<&str>) -> Option<String> {
...
    if panel != control_panel_arn.unwrap_or_default() {
        return None;
    }
```

The handler's own rule for a token issued for another listing — same file, lines 24-29:
"A `ControlPanelArn` no control panel was minted for is a `ResourceNotFoundException`; a token this service did not issue — one it cannot decode, one in a form this build does not know, or one issued for another `ControlPanelArn` — is a `ValidationException` (400)."

The other determinant of the set, available in the same handler and used for the set but not for the token — same file, lines 301-346:
```
        let addressed = crate::service::cluster_endpoint::AddressedCluster::of(ctx.parts());
...
        let controls = plane.routing_controls_in(addressed, filter);

        let offset = match input.next_token.as_deref() {
            None => 0,
...
            Some(token) => {
                let resume_at = decode_cursor(token, filter).ok_or_else(|| {
```
(`addressed` is passed to `routing_controls_in`, never to `decode_cursor`.)

That the addressed cluster decides the set is this crate's own stated rule — src/state.rs:248-252:
"A cluster endpoint of this API serves ONE cluster — an unfiltered listing \"lists all the routing controls in the cluster\" — so `addressed`, the cluster whose endpoint the request was sent to, is what decides which routing controls are reported at all"

And the handler header states the paging guarantee the cross-endpoint replay breaks — src/ops/list_routing_controls.rs:20-23: "the pages walk the whole set without repeats or omissions".

Test coverage today: tests/all/routing_control_toggle.rs:393 `a_next_token_is_only_valid_for_the_call_that_issued_it` covers only tokens replayed under a different `ControlPanelArn`, undecodable tokens and unknown version tags — every row is sent to the emulator's own endpoint (`emulator()`), so no row replays a token across two cluster endpoints. tests/all/cluster_scoped_listing.rs pages each cluster endpoint only with tokens issued at that same endpoint (`list_all_at`, line 144), so the cross-endpoint replay is pinned by nothing.

## Steps to Reproduce

1. Mount the emulator at a base URL and create two clusters through the recovery-control config (control) plane, each with a control panel and several routing controls, as tests/all/cluster_scoped_listing.rs `fixture` (line 216) does.
2. Read each cluster's published data-plane endpoint from DescribeCluster (`Cluster.ClusterEndpoints[].Endpoint`), as `published_endpoint` (line 70) does.
3. POST `ToggleCustomerAPI.ListRoutingControls` with `{"MaxResults": 1}` to cluster ALPHA's published endpoint and keep the returned `NextToken`.
4. POST `ToggleCustomerAPI.ListRoutingControls` with `{"MaxResults": 1, "NextToken": <that token>}` to cluster BETA's published endpoint.
5. Observed: HTTP 200 — the token decodes (both encode the empty `ControlPanelArn`) and the page is resumed inside BETA's set at an ARN position taken from ALPHA's listing, so BETA's controls sorting below it are never reported; with a position past BETA's last ARN the answer is an empty page and no `NextToken`.
6. Compare with the same token replayed at the same endpoint under a different `ControlPanelArn`, which src/ops/list_routing_controls.rs:329-343 refuses with 400 `ValidationException` "NextToken is not a token this call issued for the requested ControlPanelArn".
