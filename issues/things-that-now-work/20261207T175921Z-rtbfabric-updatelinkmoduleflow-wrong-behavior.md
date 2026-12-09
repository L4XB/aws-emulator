Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# UpdateLinkModuleFlow resolves only gateway-to-gateway links, so an external link's flowModules can never be configured and always report empty

_Filed: 2026-12-07T17:59:21Z_
_Operation: UpdateLinkModuleFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateLinkModuleFlow` resolves the addressed link with `store.find_link_mut(...)`, which scans ONLY `store.links` — the records for links between two stored gateways. A link with one end outside the fabric lives in `store.outbound_external_links` / `store.inbound_external_links`, so `UpdateLinkModuleFlow` answers `ResourceNotFoundException` (404) for it.

Two things in this crate contradict that:

1. The sibling flow-configuration write, `PutLinkFlows`, is addressed through the SAME address space (`/gateway/{gatewayId}/link/{linkId}/...`) and deliberately resolves all three kinds of link through `accept_link_flows`, whose module doc states that addressing a link through the gateway it is on "is how every link this store holds is addressed". A test pins exactly that for all three kinds.

2. Both external-link creates initialise `flow_modules`/`pending_flow_modules` under a comment naming `UpdateLinkModuleFlow` as what fills them — but nothing in the crate ever writes those two fields on an external-link record (they are only ever constructed as `Vec::new()`). So `GetOutboundExternalLink`, `GetInboundExternalLink` and the external entries of `ListLinks` report `flowModules: []` and `pendingFlowModules: []` for the lifetime of the record, no matter what the caller configures.

## Evidence

The handler resolves only one of the three link maps:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/update_link_module_flow.rs:238-247
    "let Some(link) = store.find_link_mut(&input.gateway_id, &input.link_id) else {
         return Err(UpdateLinkModuleFlowErrorModeled::ResourceNotFoundException(..."
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state.rs:879-883
    "pub fn find_link_mut(&mut self, gateway_id: &str, link_id: &str) -> Option<&mut Link> {
         self.links
             .values_mut()"

The sibling write on the same address space resolves every kind, and the crate states that as the rule:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/link_flows.rs:5-8
    "//! `PutLinkFlows` addresses a link through the gateway it is on, which is how
     //! every link this store holds is addressed: a link between two gateways
     //! ([`Link`](super::Link)) and a link with one end outside the fabric, of either
     //! direction."
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/link_flows.rs:147-176  `accept_link_flows` tries `find_link_mut`, then `find_inbound_external_link_mut`, then `find_outbound_external_link_mut`
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/put_link_flows.rs:280-288
    "// The change, applied to whichever kind of link the addressed gateway
     // holds under this id. Nothing is written unless it is accepted.
     let accepted = match store.accept_link_flows("

The external-link creates name UpdateLinkModuleFlow as what fills the fields it can never reach:
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/create_outbound_external_link.rs:285-287
    "// No module flow is configured until UpdateLinkModuleFlow runs.
     flow_modules: Vec::new(),
     pending_flow_modules: Vec::new(),"
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/create_inbound_external_link.rs:314-316  (identical comment and initialisation)
  services/service-com-amazonaws-rtbfabric-rtbfabric/src/ops/get_outbound_external_link.rs:202-203
    "flow_modules: Some(link.flow_modules.clone()),
     pending_flow_modules: Some(link.pending_flow_modules.clone()),"
  A grep over `src/` shows `pending_flow_modules` on an external-link record is only ever written at the two `Vec::new()` sites above.

Test coverage: tests/all/link_flows.rs:455 `every_kind_of_link_takes_a_flow_configuration` drives `PutLinkFlows` through `/gateway/{gatewayId}/link/{linkId}/flows` for "a link between two gateways", "a link whose traffic arrives from outside the fabric" and "a link whose traffic leaves the fabric" (rows at lines 510-529) and asserts each takes the configuration. tests/all/link_module_flow.rs exercises `UpdateLinkModuleFlow` only against a link between two gateways (`fabric.linked_pair(...)`), so no test states a reason for the narrower resolution.

## Steps to Reproduce

1. Create a responder gateway with "gatewayType": "EXTERNAL" (POST /responder-gateway).
2. Create an inbound external link on it: POST /responder-gateway/{gatewayId}/inbound-external-link with {"logSettings": {...}, "clientToken": "t1"} — note the returned linkId.
3. Configure its module flow: POST /gateway/{gatewayId}/link/{linkId}/module-flow with {"clientToken": "t2", "modules": [{"name": "Observe"}]}.
4. Observe 404 ResourceNotFoundException, while PUT /gateway/{gatewayId}/link/{linkId}/flows on the very same link and gateway is accepted (200).
5. Read the link: GET /responder-gateway/{gatewayId}/inbound-external-link/{linkId}. `flowModules` and `pendingFlowModules` are empty and no call in the API can ever make them otherwise.
