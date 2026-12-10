Issue-Source: trace-sweep-divergence
Issue-Trace: networkmanager-site-created-at-epoch-seconds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: networkmanager-site-created-at-epoch-seconds networkmanager-attachment-actions-on-unknown-attachment-refused networkmanager-attachment-refusals-without-live-policy networkmanager-connect-peers-of-new-core-network networkmanager-core-network-resource-policy-empty-read-and-remove networkmanager-core-network-without-edges-attachment-listings networkmanager-site-to-site-vpn-attachment-without-live-policy-rejected networkmanager-unexecuted-policy-change-set-and-events networkmanager-connect-peer-associations-of-new-global-network networkmanager-core-network-change-events-of-unexecuted-policy networkmanager-core-network-policy-delete-latest-version networkmanager-core-network-policy-put-get-list networkmanager-core-network-prefix-list-association-requires-live-policy networkmanager-global-network-resource-counts networkmanager-core-network-change-set-before-execution networkmanager-core-network-change-set-before-first-execution networkmanager-link-created-at-epoch-seconds networkmanager-network-resources-registered-transit-gateway
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager|GetSites|2xx->2xx|$.Sites[*].CreatedAt
Issue-Key: networkmanager|GetCoreNetwork|2xx->2xx|$.CoreNetwork.CreatedAt
Issue-Key: networkmanager|CreateGlobalNetwork|2xx->2xx|$.GlobalNetwork.CreatedAt
Issue-Key: networkmanager|DeleteGlobalNetwork|2xx->2xx|$.GlobalNetwork.CreatedAt
Issue-Key: networkmanager|CreateCoreNetwork|2xx->2xx|$.CoreNetwork.CreatedAt
Issue-Key: networkmanager|PutCoreNetworkPolicy|2xx->2xx|$.CoreNetworkPolicy.CreatedAt
Issue-Key: networkmanager|GetCoreNetworkPolicy|2xx->2xx|$.CoreNetworkPolicy.CreatedAt
Issue-Key: networkmanager|CreateSite|2xx->2xx|$.Site.CreatedAt
Issue-Key: networkmanager|CreateDevice|2xx->2xx|$.Device.CreatedAt
Issue-Key: networkmanager|CreateLink|2xx->2xx|$.Link.CreatedAt
Issue-Key: networkmanager|DeleteLink|2xx->2xx|$.Link.CreatedAt
Issue-Key: networkmanager|GetLinks|2xx->2xx|$.Links[*].CreatedAt
Issue-Key: networkmanager|GetCoreNetwork|2xx->2xx|$.CoreNetwork.Edges
Issue-Key: networkmanager|GetCoreNetwork|2xx->2xx|$.CoreNetwork.Segments
Issue-Key: networkmanager|DeleteCoreNetworkPolicyVersion|2xx->2xx|$.CoreNetworkPolicy.Alias
Issue-Key: networkmanager|DeleteCoreNetworkPolicyVersion|2xx->2xx|$.CoreNetworkPolicy.CreatedAt
Issue-Key: networkmanager|GetCoreNetworkPolicy|2xx->2xx|$.CoreNetworkPolicy.ChangeSetState
Issue-Key: networkmanager|GetCoreNetworkPolicy|2xx->2xx|$.CoreNetworkPolicy.PolicyVersionId
Issue-Key: networkmanager|ListCoreNetworkPolicyVersions|2xx->2xx|$.CoreNetworkPolicyVersions[*]
Issue-Key: networkmanager|RestoreCoreNetworkPolicyVersion|4xx->2xx|$.Fields
Issue-Key: networkmanager|RestoreCoreNetworkPolicyVersion|4xx->2xx|$.Message
Issue-Key: networkmanager|RestoreCoreNetworkPolicyVersion|4xx->2xx|$.Reason
Issue-Key: networkmanager|RestoreCoreNetworkPolicyVersion|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: networkmanager|RestoreCoreNetworkPolicyVersion|4xx->2xx|status
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].Identifier
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].NewValues.DnsSupport
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].NewValues.InsideCidrBlocks
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].NewValues.ServiceInsertionActions
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].NewValues.SharedSegments
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*].NewValues.VpnEcmpSupport
Issue-Key: networkmanager|GetCoreNetworkChangeSet|2xx->2xx|$.CoreNetworkChanges[*]
Issue-Key: networkmanager|GetCoreNetworkChangeEvents|2xx->2xx|$.CoreNetworkChangeEvents[*]
Issue-Key: networkmanager|GetNetworkResourceCounts|2xx->2xx|$.NetworkResourceCounts[*]
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$.NetworkResources[*]
Issue-Key: networkmanager|GetNetworkResources|2xx->2xx|$.NetworkResources[*].ResourceType
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: f2e44f28fdf6f078136999ce82c538ed10b7b55e

# networkmanager: 8 net-new causes — response bodies and policy-version state diverge (fractional timestamps, change sets, counts)

> _Note: this issue was identified against the code base at commit `f2e44f28fdf6f078136999ce82c538ed10b7b55e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSite, CreateDevice, CreateLink, GetLinks, GetSites, DeleteLink, CreateGlobalNetwork, DeleteGlobalNetwork, CreateCoreNetwork, GetCoreNetwork, PutCoreNetworkPolicy, GetCoreNetworkPolicy, DeleteCoreNetworkPolicyVersion, ListCoreNetworkPolicyVersions, RestoreCoreNetworkPolicyVersion, GetCoreNetworkChangeSet, GetCoreNetworkChangeEvents, GetNetworkResourceCounts, GetNetworkResources

## Description
Eight distinct root causes found by replaying the simparity-wire-aws-v1 wire corpus against the networkmanager emulator; together they account for 22 divergence clusters where the status code is right and the BODY (or the state behind it) is wrong. Each cause must be closed before this issue is submitted; they are numbered and each carries its own failing fixtures/steps under Traces. No open networkmanager issue covers any of them: the open ones are 20261024T052551Z-networkmanager-listcorenetworks-stub.md (the ListCoreNetworks scaffold stub) and the BEHAVIORAL 20261209T093216Z-networkmanager-8-net-new-causes-a-registered-transit.md, whose cause 2 describes the same discovery gap as cause 8 here but carries no wire replay key for this fixture, so this step is not exercised by it.

Cause 1 of 8: every DateTime member is serialized with a sub-second fraction, so no timestamp has the shape AWS's epoch-seconds encoding has.
AWS: Smithy: com.amazonaws.networkmanager#DateTime is a plain timestamp (no timestampFormat trait) on a restJson1 service, so it is serialized as epoch seconds; the members affected are GlobalNetwork.CreatedAt, CoreNetwork.CreatedAt, CoreNetworkPolicy.CreatedAt, CoreNetworkPolicyVersion.CreatedAt, Site.CreatedAt, Device.CreatedAt and Link.CreatedAt. Recorded behavior: the recordings carry whole epoch seconds (the fixtures networkmanager-site-created-at-epoch-seconds and networkmanager-link-created-at-epoch-seconds exist for exactly this), and the corpus asserts the member's SHAPE rather than any one run's instant; a microsecond-fractional value fails that shape.
Emulator: emits the clock reading with its full fraction, e.g. 1796895422.4955919 / 1796896051.320145 (the instants are per-run values and not themselves a requirement; the fractional component is the defect). The divergence appears on CreateGlobalNetwork, DeleteGlobalNetwork, CreateCoreNetwork, GetCoreNetwork, PutCoreNetworkPolicy, GetCoreNetworkPolicy, CreateSite, GetSites, CreateDevice, CreateLink, GetLinks and DeleteLink — i.e. everywhere a DateTime is written.
Why: clients and recorded-contract tests that treat these as integer epoch seconds (or compare serialized bodies) see a value of the wrong shape, and a round-trip through a client that formats the member re-renders a different instant than AWS would.
Fix: the service's timestamp serializer / the state's clock helper must truncate DateTime to whole epoch seconds before serialization, once, for every DateTime member of this crate rather than per handler.
Traces: networkmanager-site-created-at-epoch-seconds#task#3 (representative), networkmanager-attachment-actions-on-unknown-attachment-refused#task#3, networkmanager-connect-peer-associations-of-new-global-network#setup#1 and #task#6, networkmanager-connect-peers-of-new-core-network#setup#3, networkmanager-core-network-change-events-of-unexecuted-policy#task#5 and #task#6, networkmanager-global-network-resource-counts#setup#2, #setup#3, #setup#4 and #task#8, networkmanager-link-created-at-epoch-seconds#task#4.

Cause 2 of 8: GetCoreNetwork emits empty Segments and Edges lists for a core network that has never executed a policy, where AWS omits both members.
AWS: Smithy: CoreNetwork.Segments (CoreNetworkSegmentList) and CoreNetwork.Edges (CoreNetworkEdgeList) are optional members with no default. Recorded behavior: before any policy change set is executed the core network has no segments and no edges, and AWS leaves both members OUT of the response body entirely rather than serializing [].
Emulator: serializes "Segments": [] and "Edges": [] (reported as unexpected_present).
Why: an absent member and an empty list are different facts to a client that uses presence to decide whether the core network's topology has been computed yet; a caller polling for the first edge to appear sees a populated-but-empty structure immediately and can mis-conclude the policy has been executed.
Fix: the GetCoreNetwork serializer (and the shared CoreNetwork response builder) must omit Segments and Edges when the core network has none, instead of defaulting them to empty vectors.
Traces: networkmanager-core-network-change-set-before-first-execution#task#8 (the same step also shows the cause-1 fractional CreatedAt).

Cause 3 of 8: deleting the latest core network policy version does not promote the previous version to LATEST — it mints a phantom new version and never reports the Alias at all.
AWS: Smithy: CoreNetworkPolicy.Alias and CoreNetworkPolicyVersion.Alias target CoreNetworkPolicyAlias (values LIVE, LATEST); DeleteCoreNetworkPolicyVersion returns the deleted CoreNetworkPolicy, GetCoreNetworkPolicy returns the addressed/aliased one, and ListCoreNetworkPolicyVersions lists every version. Recorded behavior: DeleteCoreNetworkPolicyVersion's returned CoreNetworkPolicy carries Alias "LATEST" when the version removed was the latest; afterwards GetCoreNetworkPolicy (no version, no alias) resolves to the surviving earlier version — PolicyVersionId 1 with its own ChangeSetState "READY_TO_EXECUTE" — and ListCoreNetworkPolicyVersions reports exactly the surviving versions, the newest carrying Alias "LATEST". No version is created by a delete.
Emulator: DeleteCoreNetworkPolicyVersion's response omits Alias; GetCoreNetworkPolicy then resolves to PolicyVersionId 3 with ChangeSetState "PENDING_GENERATION" (a version the caller never submitted — it appears to re-stage the policy on delete); ListCoreNetworkPolicyVersions returns two entries, the surviving version 1 with no Alias plus that phantom version 3 {Alias: 'LATEST', ChangeSetState: 'PENDING_GENERATION'}.
Why: the policy-version history a client reads back is not the one it wrote — version numbers are inflated, the alias that tells a client which version is LATEST is missing from the real versions, and a change set that is PENDING_GENERATION forever blocks any client that waits for READY_TO_EXECUTE before calling ExecuteCoreNetworkChangeSet.
Fix: the core network policy state behind DeleteCoreNetworkPolicyVersion — the version store and its alias computation — must delete the version, re-derive LATEST (and LIVE) over the surviving versions, and create nothing; the Alias member must be populated by the shared CoreNetworkPolicy/CoreNetworkPolicyVersion response builder used by Delete, Get and List.
Traces: networkmanager-core-network-policy-delete-latest-version#task#9 (Delete, Alias missing), #task#11 (Get resolves to phantom version 3 / PENDING_GENERATION), #task#13 (List shows the phantom version and no Alias on version 1).

Cause 4 of 8: RestoreCoreNetworkPolicyVersion succeeds when the change set state forbids it, where AWS refuses the request.
AWS: Smithy: RestoreCoreNetworkPolicyVersion (POST /core-networks/{CoreNetworkId}/core-network-policy-versions/{PolicyVersionId}/restore) models ValidationException (400), ConflictException (409) and ResourceNotFoundException (404); ValidationException carries Reason and Fields. Recorded behavior: restoring a version whose change set is not in a restorable state is refused HTTP 400 ValidationException with Message "Change set state for policy is invalid.", Reason "FieldValidationFailed" and Fields [{Name: "changeSetState", Message: "Change set state for policy is invalid."}] — all fixed text; the only request-derived parts are the addressed core network and version in the URI.
Emulator: answers HTTP 200 and restores the version, with no Message, Reason or Fields.
Why: a client is told a restore it cannot have succeeded; subsequent reads of the policy and its change set disagree with what AWS would hold, and error-handling paths that exist precisely to surface "execute or wait for the change set first" are never reached.
Fix: the RestoreCoreNetworkPolicyVersion handler must gate on the target version's ChangeSetState (ChangeSetState enum: PENDING_GENERATION, FAILED_GENERATION, READY_TO_EXECUTE, EXECUTING, EXECUTION_SUCCEEDED, OUT_OF_DATE) and raise the modeled ValidationException with that message/Reason/Fields before mutating state.
Traces: networkmanager-core-network-policy-delete-latest-version#task#8.

Cause 5 of 8: GetCoreNetworkChangeSet's change records carry the wrong Identifier and drop the policy's values.
AWS: Smithy: CoreNetworkChange has Type, Action, Identifier (ConstrainedString, documented as "The resource identifier"), IdentifierPath and NewValues (CoreNetworkChangeValues, whose members include EdgeLocations, Asn, InsideCidrBlocks, SharedSegments, ServiceInsertionActions, VpnEcmpSupport, DnsSupport, SecurityGroupReferencingSupport, SegmentName). Recorded behavior: for the CORE_NETWORK_EDGE and CORE_NETWORK_SEGMENT changes of a freshly staged policy, Identifier is the CORE NETWORK ID (e.g. core-network-<id>, the resource the change belongs to) while IdentifierPath carries the scoped path ("CORE_NETWORK_EDGE/<region>", "CORE_NETWORK_SEGMENT/<region>/<segment-name>"); the edge change's NewValues carry DnsSupport true, VpnEcmpSupport true (as the submitted policy's core-network-configuration states) and an InsideCidrBlocks list (empty when the policy sets none); the segment change's NewValues carry ServiceInsertionActions and SharedSegments as (empty) lists.
Emulator: sets Identifier to the edge location ("us-west-2") or the segment name ("branch", "blue") — the last component of the path instead of the resource id; reports DnsSupport false and VpnEcmpSupport false for the edge (the Boolean shape's default, i.e. the submitted policy document's values are not read); and omits InsideCidrBlocks, ServiceInsertionActions and SharedSegments rather than serializing them as empty lists.
Why: a client that keys changes by Identifier to group them per core network groups them by Region/segment name instead; the booleans it reads back contradict the policy it submitted (ECMP and DNS support read as disabled); and members AWS always presents as lists are absent, so code iterating them hits null.
Fix: the GetCoreNetworkChangeSet change-record builder — Identifier must be the core network id (path detail stays in IdentifierPath), NewValues must be derived from the submitted policy document's core-network-configuration/segments rather than left at the shape defaults, and the list members must be serialized (empty where the policy sets none).
Traces: networkmanager-core-network-change-set-before-execution#task#6, networkmanager-core-network-change-events-of-unexecuted-policy#task#7.

Cause 6 of 8: GetCoreNetworkChangeEvents reports change EVENTS for a change set that has never been executed, where AWS reports none.
AWS: Smithy: GetCoreNetworkChangeEvents (GET /core-networks/{CoreNetworkId}/core-network-change-events/{PolicyVersionId}) returns CoreNetworkChangeEvents. Recorded behavior: change EVENTS are the record of an EXECUTION; for a policy version whose change set is merely staged (READY_TO_EXECUTE, ExecuteCoreNetworkChangeSet never called) AWS returns no events at all for that version. Events appear only once execution starts.
Emulator: returns synthesized events immediately — e.g. {Type: CORE_NETWORK_EDGE, Action: ADD, IdentifierPath: 'CORE_NETWORK_EDGE/<region>', Status: 'NOT_STARTED', EventTime: <now>, Values: {...}} and the matching CORE_NETWORK_SEGMENT event (reported as extra entries).
Why: a client that polls change events to decide whether an execution has begun or finished sees events for an execution that was never requested, so it reports progress on a policy that is still staged and skips the ExecuteCoreNetworkChangeSet call it owes.
Fix: the GetCoreNetworkChangeEvents handler/state must derive events from execution records only, returning an empty list until the version's change set is executed, instead of projecting them from the change set.
Traces: networkmanager-core-network-change-events-of-unexecuted-policy#task#8.

Cause 7 of 8: GetNetworkResourceCounts lists every known resource type with Count 0 instead of the global network's actual inventory.
AWS: Smithy: GetNetworkResourceCounts (GET /global-networks/{GlobalNetworkId}/network-resource-count) returns NetworkResourceCounts, a list of NetworkResourceCount {ResourceType, Count}. Recorded behavior: with no resourceType filter, the response lists the types the global network actually HAS, each with its count — for a global network holding one site, one device and one link: {ResourceType: 'link', Count: 1}, {ResourceType: 'site', Count: 1}, {ResourceType: 'device', Count: 1}. Types with nothing registered are not reported.
Emulator: returns a fixed roster of ~17 types each with Count 0 — attachment, connect-peer, connection, core-network, customer-gateway, dx-gateway, dx-vif, dxcon, peering, transit-gateway, transit-gateway-attachment, transit-gateway-connect-peer, transit-gateway-route-table, vpn-connection ... — so the counts for the resources that do exist are not what the caller reads at those positions.
Why: the single call whose purpose is "what does this global network contain" answers "nothing" for a global network that contains a site, a device and a link; dashboards and capacity checks built on it read zeros, and any client indexing the list positionally reads the wrong type.
Fix: the GetNetworkResourceCounts handler must build the list from the global network's registered resources (one entry per type present, with its real count) rather than from a static type roster.
Traces: networkmanager-global-network-resource-counts#task#7.

Cause 8 of 8: GetNetworkResources never discovers the EC2-side resources of a transit gateway registered with the global network, so the inventory stays empty forever.
AWS: Smithy: GetNetworkResources (GET /global-networks/{GlobalNetworkId}/network-resources) filters by RegisteredGatewayArn and ResourceType and returns NetworkResource entries carrying AccountId, AwsRegion, Definition, DefinitionTimestamp, RegisteredGatewayArn, ResourceArn, ResourceId, ResourceType and Tags. Recorded behavior: after RegisterTransitGateway settles, a read filtered by RegisteredGatewayArn=<tgw arn> and ResourceType='transit-gateway' lists that gateway — ResourceId the gateway id, ResourceArn and RegisteredGatewayArn its ARN, AccountId/AwsRegion the owning account and Region, Definition the EC2 description of the gateway as JSON, and Tags the gateway's tags; the ids, names and timestamps are whatever the account holds, the requirement is that the registered gateway's resources appear at all.
Emulator: answers 200 with {"NetworkResources": []} indefinitely — the step polled for 180s ("poll capped at 180s") and the list never became non-empty, so nothing after the poll in that fixture is exercised.
Why: every Cloud WAN / Network Manager flow that identifies endpoints through this inventory (Route Analyzer, Connect-peer association, the console's resource views) hangs or operates on an empty world; a client waiting for a registration's resources to appear never proceeds.
Fix: the state backing GetNetworkResources — the store's network-resource index, fed by the RegisterTransitGateway path — must report the registered gateway's own record (and its EC2-side attachments/peers) for as long as the registration is live. (The behavioral issue 20261209T093216Z cause 2 describes the same gap for transit-gateway-attachment / transit-gateway-connect-peer; this wire step covers ResourceType='transit-gateway' and is not in that issue's replay key.)
Traces: networkmanager-network-resources-registered-transit-gateway#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator: 358 steps, 257 passed, 92 mismatched, 2 errored, 7 blocked, score 71.8%, 48 divergence clusters — all networkmanager, none blocked by a stub and none owned by an open issue. Expected-vs-actual per cause:

Cause 1 — status 200 both sides; e.g. GetSites (networkmanager-site-created-at-epoch-seconds#task#3) $.Sites[0].CreatedAt: expected shape not satisfied, got 1796896075.478752. Same single difference on CreateGlobalNetwork ($.GlobalNetwork.CreatedAt, 1796895447.9728162), DeleteGlobalNetwork, CreateCoreNetwork ($.CoreNetwork.CreatedAt, 1796895412.285626), GetCoreNetwork, PutCoreNetworkPolicy and GetCoreNetworkPolicy ($.CoreNetworkPolicy.CreatedAt, 1796896060.1660883), CreateSite (1796895422.4955919), CreateDevice (1796895422.5035894), CreateLink/DeleteLink (1796895422.5112443), GetLinks (1796896051.320145). The instants are per-run; the fraction is the defect.

Cause 2 — GetCoreNetwork (networkmanager-core-network-change-set-before-first-execution#task#8), status 200: $.CoreNetwork.Segments unexpected_present (expected None, got []) and $.CoreNetwork.Edges unexpected_present (expected None, got []).

Cause 3 — DeleteCoreNetworkPolicyVersion#task#9: $.CoreNetworkPolicy.Alias expected 'LATEST', got None. GetCoreNetworkPolicy#task#11: $.CoreNetworkPolicy.PolicyVersionId expected 1, got 3; $.CoreNetworkPolicy.ChangeSetState expected 'READY_TO_EXECUTE', got 'PENDING_GENERATION'. ListCoreNetworkPolicyVersions#task#13: expected a single entry {'Alias': 'LATEST', 'ChangeSetState': 'READY_TO_EXECUTE', 'PolicyVersionId': 1, 'Description': 'original version', ...}, got that entry WITHOUT Alias plus an extra [1] = {'PolicyVersionId': 3, 'Alias': 'LATEST', 'ChangeSetState': 'PENDING_GENERATION', ...}.

Cause 4 — RestoreCoreNetworkPolicyVersion#task#8: status expected 400, got 200; $.Message expected 'Change set state for policy is invalid.', got None; $.Reason expected 'FieldValidationFailed', got None; $.Fields expected [{'Name': 'changeSetState', 'Message': 'Change set state for policy is invalid.'}], got None; x-amzn-errortype missing.

Cause 5 — GetCoreNetworkChangeSet#task#6: CoreNetworkChanges[0] expected Identifier 'core-network-00000000000000002' with NewValues {Asn, DnsSupport: True, EdgeLocations, InsideCidrBlocks: [], SecurityGroupReferencingSupport: False, VpnEcmpSupport: True}, got Identifier 'us-west-2' with NewValues {EdgeLocations, Asn, VpnEcmpSupport: False, DnsSupport: False, SecurityGroupReferencingSupport: False} and no InsideCidrBlocks; CoreNetworkChanges[1] expected Identifier 'core-network-00000000000000002' with NewValues including ServiceInsertionActions: [] and SharedSegments: [], got Identifier 'blue' and neither member. networkmanager-core-network-change-events-of-unexecuted-policy#task#7 shows the same with segment identifier 'branch'.

Cause 6 — GetCoreNetworkChangeEvents#task#8, status 200: $.CoreNetworkChangeEvents[0] extra (expected None, got {'Type': 'CORE_NETWORK_EDGE', 'Action': 'ADD', 'IdentifierPath': 'CORE_NETWORK_EDGE/us-west-2', 'EventTime': 1796896060.1660883, 'Status': 'NOT_STARTED', 'Values': {'EdgeLocation': 'us-west-2'}}) and [1] likewise for CORE_NETWORK_SEGMENT.

Cause 7 — GetNetworkResourceCounts#task#7, status 200: expected [{'ResourceType': 'link', 'Count': 1}, {'ResourceType': 'site', 'Count': 1}, {'ResourceType': 'device', 'Count': 1}], got a 17-entry roster beginning {'ResourceType': 'attachment', 'Count': 0}, {'ResourceType': 'connect-peer', 'Count': 0}, {'ResourceType': 'connection', 'Count': 0}, ... including core-network, customer-gateway, dx-gateway, dx-vif, dxcon, peering, transit-gateway*, vpn-connection all at 0.

Cause 8 — GetNetworkResources#task#7, status 200: 'poll capped at 180s'; expected one NetworkResources entry for the registered gateway (ResourceType 'transit-gateway', ResourceId 'tgw-...', ResourceArn/RegisteredGatewayArn its ARN, AccountId, AwsRegion, Definition JSON, Tags), got {'NetworkResources': []} for the whole poll window.

## Steps to Reproduce
Clone the repo, boot the emulator and replay the simparity-wire-aws-v1 fixtures named under each cause (issue_trace/issue_step plus trace_ids). By hand:
1. CreateGlobalNetwork, CreateSite, CreateDevice, CreateLink, CreateCoreNetwork, PutCoreNetworkPolicy and read them back with GetSites/GetLinks/GetCoreNetwork/GetCoreNetworkPolicy — every CreatedAt must be whole epoch seconds, not a microsecond-fractional float.
2. Create a core network, PutCoreNetworkPolicy once but do NOT execute the change set, then GetCoreNetwork — Segments and Edges must be absent from the body, not [].
3. Create a core network, PutCoreNetworkPolicy twice (versions 1 and 2), DeleteCoreNetworkPolicyVersion(2): the response must carry Alias 'LATEST'; then GetCoreNetworkPolicy (no version) must return PolicyVersionId 1 with ChangeSetState 'READY_TO_EXECUTE', and ListCoreNetworkPolicyVersions must list only version 1, carrying Alias 'LATEST' — no version 3, nothing PENDING_GENERATION.
4. On that core network call RestoreCoreNetworkPolicyVersion for a version whose change set is not restorable — expect 400 ValidationException 'Change set state for policy is invalid.' with Reason 'FieldValidationFailed' and Fields[0].Name 'changeSetState', not 200.
5. PutCoreNetworkPolicy with a policy whose core-network-configuration sets vpn-ecmp-support and dns-support true plus one segment, then GetCoreNetworkChangeSet(CoreNetworkId, PolicyVersionId) — each change's Identifier must be the core network id, the edge change's NewValues must carry DnsSupport/VpnEcmpSupport true and InsideCidrBlocks [], and the segment change's NewValues must carry ServiceInsertionActions [] and SharedSegments [].
6. Without executing that change set, call GetCoreNetworkChangeEvents(CoreNetworkId, PolicyVersionId) — expect an empty CoreNetworkChangeEvents list.
7. On a global network holding exactly one site, one device and one link, call GetNetworkResourceCounts(GlobalNetworkId) with no resourceType — expect exactly the link/site/device entries with Count 1.
8. Create an EC2 transit gateway, RegisterTransitGateway it with the global network, wait for the registration to settle, then poll GetNetworkResources(GlobalNetworkId, RegisteredGatewayArn=<tgw arn>, ResourceType='transit-gateway') — the gateway's record must appear instead of empty pages.
