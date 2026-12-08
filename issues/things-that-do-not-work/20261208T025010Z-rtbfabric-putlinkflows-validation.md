Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: e6486c389b6369bbdb2f10c1462c56a1be99dfe4

# PutLinkFlows never checks a flow module's moduleVersionArn against the catalog, so a flow attaches a version that does not exist (or one the crate calls unattachable)

_Filed: 2026-12-08T02:50:10Z_
_Operation: PutLinkFlows | Class: validation_

> _Note: this issue was identified against the code base at commit `e6486c389b6369bbdb2f10c1462c56a1be99dfe4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutLinkFlows` is the only operation of this service that takes `FlowModule`, and it is the only place a `moduleVersionArn`, `selectedActions` or `configurationValues` ever reaches the service. The handler reads the stated modules for exactly one thing — how MANY there are, for its own module-count bound — and then hands `input.flows` straight to `accept_link_flows`, which stores the configuration verbatim. Nothing resolves the stated `moduleVersionArn` against the module catalog the crate holds, so:

* a flow naming a module the catalog does not hold (`.../modules/module-doesnotexist/versions/9.9.9`) is accepted 200, an update id is minted, and `GetLink` reports the flow once it commits;
* a flow naming a version the crate's own constant calls unattachable (`DEPRECATED`) is accepted on a link that was not already running it;
* `selectedActions` is never compared with the named version's `configurableActions` (it is never read at all), and `configurationValues` is never validated against that version's `configurationSchema`.

The crate already holds the lookup this needs, and its sibling handlers use it: `crate::state::find_available_module` + `AvailableModule::listed_version` is exactly how `GetAvailableModuleVersion` and `ListAvailableModuleVersions` resolve a version, and `crate::state::MODULE_VERSION_STATUS_ACTIVE` / `MODULE_VERSION_STATUS_DEPRECATED` are exported from `crate::state` but read by no handler. `PutLinkFlows` already declares the `ValidationException` (400) this refusal would travel on. The crate's own wire test even states the invariant it does not enforce.

## Evidence

Smithy, the documented requirement on the member itself — `smithy_query(query="doc", shape="FlowModule", member="moduleVersionArn")`:
  "The version to attach. It must be ACTIVE and available to you (see ListAvailableModuleVersions). You can keep a version that's already in the link's flows after it's deprecated, but you can't give it a higher share of traffic."
Same shape, the two sibling members — `smithy_query(query="shape", shape="FlowModule")`:
  `selectedActions`: "The capabilities to turn on, chosen from the version's configurableActions. If the version exposes one, it's the default. If the version exposes more than one, this field is required. If it exposes none, omit this field."
  `configurationValues`: "RTB Fabric validates the value against the version's configurationSchema and rejects a value that fails with ValidationException. Omit it when the schema is empty or fully defaulted."

The crate's OWN statement of the same rule — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/modules.rs:43-47:
```
/// `ModuleVersionStatus` member: the version is attachable.
pub const MODULE_VERSION_STATUS_ACTIVE: &str = "ACTIVE";
/// `ModuleVersionStatus` member: terminal, the version can no longer be attached
/// but is still listed.
pub const MODULE_VERSION_STATUS_DEPRECATED: &str = "DEPRECATED";
```
and src/state/modules.rs:39-41: `/// `SubscriptionStatus` member: the access is current, so the module's versions can be attached.`

The handler, which reads the stated modules only to count them — src/ops/put_link_flows.rs:258-267:
```
let stated_modules: usize = input
    .flows
    .iter()
    .map(|flow| match &flow.pipeline {
        FlowPipeline::Sequential(pipeline) => pipeline.modules.len(),
        FlowPipeline::Phased(pipeline) => {
            pipeline.phases.iter().map(|phase| phase.modules.len()).sum()
        }
    })
    .sum();
```
…then stores them unexamined — src/ops/put_link_flows.rs:282-288 `store.accept_link_flows(&input.gateway_id, &input.link_id, &input.lock_token, input.flows, now)`, and src/state/link_flows.rs:111 `self.flows.accept(flows);`.

The helper the crate already has, used by a sibling handler — src/ops/get_available_module_version.rs:182-183:
```
let version = crate::state::find_available_module(&input.module_id)
    .and_then(|module| module.listed_version(&input.version));
```
`grep -r 'module_version_arn|selected_actions|configuration_values' src/` returns only the generated type (src/ops/types/shared_types.rs:199-203), the module READERS' own output construction, and one unit-test fixture (src/state/flows.rs:67) — no handler ever reads these three members.

Test coverage: every wire case in tests/all/link_flows.rs builds its ARN from the catalog on purpose — tests/all/link_flows.rs:59-61:
```
/// The ARN of an attachable version of a module this emulator's catalog holds,
/// which is what a flow's module names. Read out of the catalog the module reads
/// answer from, so a flow states a version that really exists.
```
so no test exercises an ARN the catalog does not hold, and nothing pins the current acceptance.

## Steps to Reproduce

1. POST /requester-gateway and POST /responder-gateway to create a gateway pair, then POST /gateway/{requesterId}/create-link and POST /gateway/{responderId}/link/{linkId}/accept; poll GET /gateway/{requesterId}/link/{linkId} until status is ACTIVE.
2. Read the link's concurrency precondition from that GET: `lockToken`.
3. PUT /gateway/{requesterId}/link/{linkId}/flows with body {"clientToken":"t1","lockToken":"<lockToken>","flows":[{"name":"F1","pipeline":{"sequential":{"modules":[{"name":"Bogus","moduleVersionArn":"arn:aws:rtbfabric:us-east-1::modules/module-doesnotexist/versions/9.9.9","selectedActions":["OBSERVE"]}]}}}]} — the ARN matches the modelled @pattern, so boundary validation passes it through.
4. Observe HTTP 200 with a minted `updateId`, instead of the ValidationException (400) the member's documentation requires for a version that is not ACTIVE and available.
5. Confirm GET /available-modules/module-doesnotexist answers 404 ResourceNotFoundException — the catalog holds no such module — and that GET /gateway/{requesterId}/link/{linkId} reports the stored flow carrying that ARN once the change commits.
6. Repeat with a `moduleVersionArn` naming a DEPRECATED version of a real catalog module on a link whose flows did not already contain it: also accepted 200, although src/state/modules.rs:45-47 states that status means "the version can no longer be attached".
