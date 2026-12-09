Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-asset-relationships-path-to-root-follows-association
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-asset-relationships-path-to-root-follows-association iotsitewise-assistant-conversation-continues-and-empty-message-refused iotsitewise-interpolated-values-linear-and-carried-forward iotsitewise-gateway-calls-on-unregistered-gateway-id iotsitewise-list-gateways-max-results-bound
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|ListAssetRelationships|2xx->2xx|$.assetRelationshipSummaries[*]
Issue-Key: iotsitewise|ListAssetRelationships|2xx->2xx|$.assetRelationshipSummaries
Issue-Key: iotsitewise|InvokeAssistant|2xx->2xx|$.__wire_eventstream__[*].keys[*]
Issue-Key: iotsitewise|GetInterpolatedAssetPropertyValues|2xx->4xx|$.interpolatedAssetPropertyValues
Issue-Key: iotsitewise|GetInterpolatedAssetPropertyValues|2xx->4xx|status
Issue-Key: iotsitewise|DescribeGatewayCapabilityConfiguration|4xx->4xx|$.message
Issue-Key: iotsitewise|UpdateGatewayCapabilityConfiguration|4xx->4xx|$.message
Issue-Key: iotsitewise|ListGateways|4xx->4xx|$.message
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# iotsitewise asset-relationship, assistant stream, interpolation and gateway reads diverge in five net-new causes

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAssetRelationships

## Description
Five distinct root causes in the iotsitewise emulator, found by replaying the wire fixture corpus (8 diverging clusters) and not covered by any open issue. Each must be closed before this issue is submitted.

Cause 1 of 5: ListAssetRelationships(PATH_TO_ROOT) omits the terminal, root-ward summary of the path.
AWS: Smithy — ListAssetRelationships GET /assets/{assetId}/assetRelationships with a required traversalType whose only value is PATH_TO_ROOT; output assetRelationshipSummaries is a required list of AssetRelationshipSummary{relationshipType (HIERARCHY), hierarchyInfo (AssetHierarchyInfo: parentAssetId/childAssetId)}. Recorded behavior: the path is returned as one summary per step from the queried asset up to the root, and the LAST summary is the root-most asset itself — its hierarchyInfo carries only childAssetId (the asset) with no parentAssetId. An asset with no parent therefore still yields exactly ONE summary, and an asset one hop below the root yields TWO (the parent/child hop, then the root entry).
Emulator: only summaries that have both parentAssetId and childAssetId are produced. A root asset is reported with an empty list, and a one-hop path reports 1 of the 2 summaries; the list never settles to the recorded length however long a client polls.
Why: a client walking an asset's lineage loses the top of the hierarchy, cannot tell 'this asset is a root' (empty list, which it reads as 'no relationships at all') from 'this asset has no hierarchy', and any poll waiting for the full path hangs.
Fix: the ListAssetRelationships PATH_TO_ROOT traversal must emit the terminal root summary (childAssetId only) after the parent/child hops, including when the queried asset is itself a root.
Traces: iotsitewise-asset-relationships-path-to-root-follows-association#task#9 (same cluster: #task#12), #task#11, #task#16.

Cause 2 of 5: InvokeAssistant's event stream serializes optional InvocationOutput members that carry no value.
AWS: Smithy — InvokeAssistant output body targets the streaming union ResponseStream (members trace, output); InvocationOutput has two OPTIONAL members, message and citations. Recorded behavior: the first output event of a conversation turn serializes exactly one member, message; citations appears only in an event that actually carries citations.
Emulator: the first event serializes both keys, citations first and then message, so citations is present on an event that has none.
Why: a client consuming the stream cannot distinguish 'no citations for this chunk' from 'an empty citation list', and consumers that key on the members present in each event (or assert the event shape) mis-handle the first chunk of every response.
Fix: the InvokeAssistant event-stream serializer must omit optional InvocationOutput members with no value rather than emitting them empty.
Traces: iotsitewise-assistant-conversation-continues-and-empty-message-refused#task#1 (same cluster: #task#2).

Cause 3 of 5: GetInterpolatedAssetPropertyValues refuses a request AWS serves.
AWS: Smithy — GetInterpolatedAssetPropertyValues GET /properties/interpolated with required startTimeInSeconds, endTimeInSeconds, quality, intervalInSeconds and type (InterpolationType); output interpolatedAssetPropertyValues is required. Recorded behavior: the interpolation request in this fixture — a window spanning ingested values with an interval dividing it — is answered HTTP 200 with one InterpolatedAssetPropertyValue per interval boundary, each carrying a timestamp {timeInSeconds, offsetInNanos} and the interpolated/carried-forward value (doubleValue here).
Emulator: HTTP 400 with no interpolatedAssetPropertyValues member, so the whole read is refused.
Why: a client charting or down-sampling property history gets no data at all for a request AWS serves, and the refusal looks like a client error it cannot correct.
Fix: the GetInterpolatedAssetPropertyValues input-validation/handler path must accept this parameter combination and compute the interval series instead of refusing; compare the validation stage against the modeled ranges (intervalInSeconds 1..320000000, intervalWindowInSeconds 1..320000000, maxResults min 1) rather than adding extra preconditions.
Traces: iotsitewise-interpolated-values-linear-and-carried-forward#task#10.

Cause 4 of 5: the gateway not-found refusal uses the crate's generic template instead of the service's account-qualified message.
AWS: Smithy — DescribeGatewayCapabilityConfiguration (GET /20200301/gateways/{gatewayId}/capability/{capabilityNamespace}) and UpdateGatewayCapabilityConfiguration both model ResourceNotFoundException (HTTP 404). Recorded behavior: a gatewayId that no registered gateway holds is refused 404 with the message template "The given Gateway <accountId>_<gatewayId> doesn't exist during list" — the fixed text is 'The given Gateway ' and " doesn't exist during list", and the single variable part is the account id and the requested gateway id joined by '_'.
Emulator: same status and class, but 'Gateway with ID <gatewayId> not found' — the crate's generic resource wording, without the account qualification.
Why: clients and suites matching the service's refusal text do not recognise the refusal, and the message is indistinguishable from every other resource the crate reports missing.
Fix: the gateway-resolution path shared by the gateway capability handlers must raise ResourceNotFoundException with that template.
Traces: iotsitewise-gateway-calls-on-unregistered-gateway-id#task#2, #task#3.

Cause 5 of 5: the ListGateways over-cap maxResults report omits the rejected value AWS quotes.
AWS: Smithy — ListGateways.maxResults targets MaxResults with @range min 1 max 250. Recorded behavior: a maxResults above the cap is refused HTTP 400 with "1 validation error detected: Value '<maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 250" — the fixed text is the report scaffolding, and the variable parts are the violation count, the rejected value (quoted, for this range constraint), the member name and the modeled limit.
Emulator: the same report with the "Value '<maxResults>' " clause dropped: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 250".
Why: the report text is what clients and suites match, and the rejected value is the part that tells a caller which input was wrong when several members are bounded.
Fix: the constraint-violation report serializer must quote the rejected value for a @range violation. Note for the fixer: resolved issue 20261103T025010Z-iotsitewise-validation-messages-quote-the-rejected-value-aws-omits.md removed the quoted value for the length/pattern violations where AWS omits it — AWS quotes it for range violations, so this must be made constraint-kind-specific rather than reverted globally.
Traces: iotsitewise-list-gateways-max-results-bound#task#2 (same cluster: #task#3).

## Evidence
Cause 1 — ListAssetRelationships(PATH_TO_ROOT): expected a 2-item list [{hierarchyInfo:{parentAssetId:'d10738a9-…',childAssetId:'d30f68d3-…'},relationshipType:'HIERARCHY'}, {hierarchyInfo:{childAssetId:'d10738a9-…'},relationshipType:'HIERARCHY'}]; got only the first item ('poll: 1 item(s), not 2 after 30 attempt(s)'). For a root asset: expected [{hierarchyInfo:{childAssetId:'d30f68d3-…'},relationshipType:'HIERARCHY'}]; got [] ('poll: 0 item(s), not 1 after 30 attempt(s)'). Status 200 on both sides.

Cause 2 — InvokeAssistant first event: expected the event's member keys to be ['message']; got ['citations', 'message'] (keys[0] value_mismatch expected 'message' got 'citations'; keys[1] extra 'message'). Status 200 on both sides.

Cause 3 — GetInterpolatedAssetPropertyValues: expected status 200 with three interpolatedAssetPropertyValues (timestamps at the interval boundaries, doubleValue 10.0 / 10.0 / 30.0 in this run); got status 400 with the member missing.

Cause 4 — DescribeGatewayCapabilityConfiguration / UpdateGatewayCapabilityConfiguration on an unregistered gatewayId: expected "The given Gateway 000000000000_5f2b8e1c-6a4d-4e9b-b3c7-a663a22e86d0 doesn't exist during list" (and …_7c1d4e2a-… for the update); got 'Gateway with ID 5f2b8e1c-6a4d-4e9b-b3c7-a663a22e86d0 not found'. Status 404 on both sides.

Cause 5 — ListGateways?maxResults=251: expected "1 validation error detected: Value '251' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 250"; got "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 250". Status 400 on both sides.

(The asset ids, gateway ids, account id, values and timestamps above are per-run values filling the templates; only the statuses, error classes, list shapes and fixed message text are requirements.)

## Steps to Reproduce
1. Create two asset models with a hierarchy, create a parent and a child asset, AssociateAssets them, then ListAssetRelationships(assetId=<child>, traversalType=PATH_TO_ROOT) — only the parent/child hop is returned, the terminal {childAssetId:<parent>} summary is missing; DisassociateAssets and list the former parent (a root) — an empty list is returned instead of one summary naming it as childAssetId (Cause 1).
2. InvokeAssistant(message='<any question>') and read the first output event — it carries both 'citations' and 'message' keys instead of 'message' alone (Cause 2).
3. Ingest a few property values, then GetInterpolatedAssetPropertyValues over a window covering them with an interval that divides it (quality=GOOD) — answered 400 instead of 200 with one value per interval boundary (Cause 3).
4. DescribeGatewayCapabilityConfiguration (then UpdateGatewayCapabilityConfiguration) with a well-formed gatewayId no gateway holds — message is 'Gateway with ID <id> not found' instead of "The given Gateway <accountId>_<id> doesn't exist during list" (Cause 4).
5. ListGateways?maxResults=251 — the validation report omits the "Value '251' " clause (Cause 5).
