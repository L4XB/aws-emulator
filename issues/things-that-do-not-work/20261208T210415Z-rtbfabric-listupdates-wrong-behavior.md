Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7

# ListUpdates with neither linkId nor ruleId reports a link's and a rule's updates, where the model says it lists the gateway's own updates

_Filed: 2026-12-08T21:04:15Z_
_Operation: ListUpdates | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8f11fcf1c9abb27f5418f4edc3bfa5499f1254a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListUpdatesRequest`'s `linkId` member documents two readings of the filter: stating a `linkId` lists only that link's updates, and omitting both `linkId` and `ruleId` lists "the gateway's own updates". The crate itself draws exactly that distinction on the stored record — `Update::link_id` is `None` only for a change to the gateway itself — so "the gateway's own updates" is a well-defined subset of the ledger.

The handler does not implement the second reading. `Update::selected_by` treats an absent filter as selecting EVERY record (`link_id.is_none_or(...)`), so a call that states neither `linkId` nor `ruleId` reports the gateway's own `GATEWAY_CONFIG_UPDATE` records together with every `LINK_CONFIG_UPDATE`, `LINK_FLOW_UPDATE` and `ROUTING_RULE_UPDATE` the gateway's links and rules accepted. A caller who omits both members to read "the gateway's own updates" is handed a page that mixes in the per-link and per-rule records the same documentation says are reached by stating `linkId`/`ruleId`.

The crate's in-tree reason for the current behaviour ("a filter the caller leaves out selects every record") is precisely the sentence the model contradicts.

## Evidence

Smithy model — `smithy_query(query="doc", shape="ListUpdatesRequest", member="linkId")`:
  "<p>The ID of a link on this gateway, to list only that link's updates. Omit both <code>linkId</code> and <code>ruleId</code> to list the gateway's own updates.</p>"

Handler — services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/list_updates.rs:254-265 passes the caller's members straight through as filters:
```
        let mut mine: Vec<&crate::state::Update> = store
            .updates_of_gateway(&input.gateway_id)
            .into_iter()
            .filter(|update| {
                update.selected_by(
                    input.link_id.as_deref(),
                    input.rule_id.as_deref(),
```

The filter — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:96-111:
```
    /// Whether the stated filters select this update. A filter the caller left
    /// out selects every update; one it stated selects the updates whose record
    /// names exactly that value, so a change to a gateway itself is not one of a
    /// link's changes.
    pub fn selected_by(
...
        link_id.is_none_or(|id| self.link_id.as_deref() == Some(id))
```

The crate's own definition of a gateway-own record — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/updates.rs:61-63:
```
    /// The link the change was accepted on, when the change was to a link or to
    /// one of its routing rules; `None` for a change to the gateway itself.
    pub link_id: Option<String>,
```

Existing test pinning the current answer — services/service-com-amazonaws-rtbfabric-rtbfabric/tests/all/gateway_updates.rs:611-615:
```
            "no filter at all",
            String::new(),
            vec![rule_update.clone(), gateway_update.clone()],
```
(the `rule_update` is a `ROUTING_RULE_UPDATE` on a link of that gateway, created at tests/all/gateway_updates.rs:569-583). The module doc states the reason the model contradicts, tests/all/gateway_updates.rs:11-12: "filtered by the link, the rule, the kind and the status the caller states — a filter the caller leaves out selects every record".

## Steps to Reproduce

1. CreateRequesterGateway and CreateResponderGateway, then CreateLink between them and AcceptLink so the link is ACTIVE.
2. POST /responder-gateway/{responderId}/link/{linkId}/routing-rule to create a routing rule, then PUT .../routing-rule/{ruleId} to update it — this records a ROUTING_RULE_UPDATE on the responder gateway.
3. POST /responder-gateway/{responderId}/update with a description change — this records a GATEWAY_CONFIG_UPDATE on the same gateway.
4. GET /gateway/{responderId}/updates with no linkId and no ruleId query parameter.
5. Observe both update ids in `updates`. The `linkId` member documents that omitting both linkId and ruleId lists the gateway's OWN updates, so only the GATEWAY_CONFIG_UPDATE record (the one whose stored `link_id` is None) belongs on that page.
