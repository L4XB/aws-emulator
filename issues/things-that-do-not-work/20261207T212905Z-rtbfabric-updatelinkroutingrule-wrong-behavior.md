Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: f2b243562c92f3697f8f442c2d8ef57640aefeb4

# UpdateLinkRoutingRule skips the terminal-link check its own surface's create applies, so a rule routing for a finished link still takes configuration changes

_Filed: 2026-12-07T21:29:05Z_
_Operation: UpdateLinkRoutingRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f2b243562c92f3697f8f442c2d8ef57640aefeb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateLinkRoutingRule` refuses to store a rule for a link that has reached a terminal status (`REJECTED` / `FAILED` / `DELETED`) with `ConflictException` (409), stating the rule explicitly: a link nothing moves out of that status carries no traffic, so it has no configuration left to take, and "a rule that routes for it is one of those" configuration changes. `UpdateLink` and `UpdateLinkModuleFlow` apply the same `Link::terminal()` guard, and `PutLinkFlows` gets it through `accept_link_flows`.

`UpdateLinkRoutingRule` applies no such check. It resolves the rule through `find_routing_rule_mut`, which resolves the link with `find_link` whatever status that link holds, and then gates only on `rule.configurable()` — a property of the RULE's own status, not of the link's. A rule whose link has since been declined is still `ACTIVE`, so the call is accepted 200: the rule's priority and conditions are rewritten, `updated_at` moves, the rule is driven to `UPDATE_IN_PROGRESS`, and an `ROUTING_RULE_UPDATE` record is appended to the gateway's ledger — all for a link that can carry no traffic.

The situation is reachable and is pinned by the crate's own test suite: a rule may be created while its link is merely `REQUESTED` (a non-terminal status), and `tests/all/link_routing_rule_link_status.rs` shows the rule survives the link being declined — the same test then shows a FRESH create on that declined link being refused 409. So after a `RejectLink`, the surface refuses to create a rule for the link but happily reconfigures the rule that is already there.

## Evidence

The create states the rule and enforces it:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/create_link_routing_rule.rs:198-207
    "// A link in a status nothing moves it out of carries no traffic and never
     // will, so it has no configuration left to take: `UpdateLink` and
     // `UpdateLinkModuleFlow` refuse a configuration change to such a link, and a
     // rule that routes for it is one of those. ...
     let link_terminal_conflict = link
         .terminal()
         .then(|| link.status_conflict_message(&input.gateway_id, \"routed for\"));"
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/create_link_routing_rule.rs:254-261
    "// Nothing is stored for a link that has finished: the rule would claim to
     // route traffic for a link that can carry none.
     if let Some(message) = link_terminal_conflict {
         return Err(
             CreateLinkRoutingRuleErrorModeled::ConflictException(ConflictException { message })"

The two sibling configuration writes named in that comment do apply it:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link.rs:228-235
    "if link.terminal() {
         // Nothing moves a link out of these statuses, so it has no
         // configuration left to change.
         return Err(UpdateLinkErrorModeled::ConflictException(ConflictException {"
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link_module_flow.rs:249-258
    "if link.terminal() {
         // Nothing moves a link out of these statuses, so it has no flow left
         // to configure."
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/link_flows.rs:84-92 (the one `PutLinkFlows` takes)
    "if link_status_terminal(self.status) {
         // Nothing moves the link out of this status, so it has no flows left
         // to configure."

The update of a rule checks only the RULE's status, never the link's:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link_routing_rule.rs:231-251
    "let Some(rule) =
         store.find_routing_rule_mut(&input.gateway_id, &input.link_id, &input.rule_id)
     else { ... };

     if !rule.configurable() {
         // The rule is on its way out, or stopped where nothing moves it from, so
         // it has no configuration left to change."
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/routing_rules.rs:94-99
    "pub fn configurable(&self) -> bool {
         matches!(
             self.status.as_str(),
             RULE_STATUS_CREATION_IN_PROGRESS | RULE_STATUS_ACTIVE | RULE_STATUS_UPDATE_IN_PROGRESS"
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state.rs:911-920  `find_routing_rule_mut` resolves through `self.find_link(gateway_id, link_id)?`, which matches a link in ANY status (state.rs:871-875).
  A grep for `terminal()` / `link_status_terminal` across `src/ops/` matches only `update_link.rs:228`, `update_link_module_flow.rs:249` and `create_link_routing_rule.rs:206` — `update_link_routing_rule.rs` is absent.

The reachable state is pinned by the crate's own tests, and no test states a reason for the looser update:
  services/service-com-amazonaws-rtbfabric-rtbfabric/tests/all/link_routing_rule_link_status.rs:507-569 `a_retry_of_an_accepted_create_replays_its_rule_after_the_link_is_declined` creates a rule, declines the link, shows the rule is still there ("expected the retry to report rule"), and then asserts a fresh create is refused: "expected a fresh create on the declined link to conflict with 409".
  services/service-com-amazonaws-rtbfabric-rtbfabric/tests/all/link_routing_rule_link_status.rs:377-379 `a_rule_is_stored_for_a_link_in_every_status_that_still_takes_configuration` — "terminal statuses only, so every other status takes the rule" (so a rule can be created while the link is only REQUESTED, before any decline).
  A grep for `terminal|REJECTED|reject|declin` over tests/all/link_routing_rule_updates.rs returns no matches, so nothing pins the current permissive behaviour.

## Steps to Reproduce

1. Create a requester gateway and a responder gateway (POST /requester-gateway, POST /responder-gateway).
2. Open a link from the requester: POST /gateway/{requesterId}/create-link with the responder as peerGatewayId — note the linkId.
3. Create a routing rule for it: POST /responder-gateway/{responderId}/link/{linkId}/routing-rule with {"clientToken":"r1","priority":10,"conditions":{"pathPrefix":"/bid"}} -> 200, rule ACTIVE after it settles.
4. Have the responder decline the link: POST /gateway/{responderId}/link/{linkId}/reject -> 200, status REJECTED (terminal).
5. Create a SECOND rule on the same link with a fresh token -> 409 ConflictException "link ... is REJECTED and cannot be routed for".
6. Now UPDATE the first rule: PUT /responder-gateway/{responderId}/link/{linkId}/routing-rule/{ruleId} with {"priority":20,"conditions":{"pathPrefix":"/other"}}.
7. Observe 200 with a fresh updateId: the rule's priority/conditions/updatedAt are rewritten and an ROUTING_RULE_UPDATE record is appended to the gateway's ledger (GET /gateway/{responderId}/updates), although the link it routes for is terminal and the create on that same surface refuses for exactly that reason.
