Issue-Source: trace-sweep-divergence
Issue-Trace: medialive-multiplex-program-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: medialive-multiplex-program-lifecycle medialive-stop-multiplex-that-never-started multiplex-update-settings-and-alerts
Issue-Shape-Id: com.amazonaws.medialive#MediaLive
Issue-Key: medialive|DescribeMultiplex|2xx->2xx|$.destinations[*]
Issue-Key: medialive|StopMultiplex|2xx->2xx|$.destinations[*]
Issue-Key: medialive|DeleteMultiplex|2xx->2xx|$.destinations[*]
Issue-Key: medialive|UpdateMultiplex|2xx->2xx|$.multiplex.destinations[*]
Issue-Key: medialive|ListMultiplexAlerts|2xx->4xx|$.alerts
Issue-Key: medialive|ListMultiplexAlerts|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.medialive#MediaLive
Issue-Trace-Services: com.amazonaws.medialive#MediaLive
Issue-Commit: a36752f9505bc1f4c8c2d249808132735c067186

# medialive multiplex surface: 5 net-new causes — destinations omit MediaConnect entitlementArn and ListMultiplexAlerts 404s a live multiplex

> _Note: this issue was identified against the code base at commit `a36752f9505bc1f4c8c2d249808132735c067186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMultiplex

## Description
Five net-new wire divergences on the medialive multiplex surface. Causes 1-4 share one root cause (the Multiplex projection never carries the per-pipeline MediaConnect output destinations); cause 5 is the multiplex-alert listing refusing a live multiplex. The resolved issue 20261209T135946Z-medialive-multiplex-and-multiplex-program-responses-pid-allocation.md covered other multiplex divergences and is closed, so it does not cover any of these; no open medialive issue carries these replay keys.

Cause 1 of 5 — DescribeMultiplex omits destinations (fixture medialive-multiplex-program-lifecycle, step task#2).
AWS: a multiplex publishes one output destination per pipeline, each carrying the MediaConnect entitlement that a MediaConnect Flow can use as a source. Smithy: DescribeMultiplexResponse.Destinations -> __listOfMultiplexOutputDestination (jsonName "destinations"); MultiplexOutputDestination.MediaConnectSettings -> MultiplexMediaConnectOutputDestinationSettings (jsonName "mediaConnectSettings"); MultiplexMediaConnectOutputDestinationSettings.EntitlementArn -> __stringMin1 (jsonName "entitlementArn"), documented "The MediaConnect entitlement ARN available as a Flow source." The recording shows a two-element destinations list on a two-pipeline multiplex, element i being {"mediaConnectSettings": {"entitlementArn": "arn:aws:mediaconnect:<region>:<account>:entitlement:<service-generated-entitlement-id>:Multiplex-<multiplexId>-pipeline-<i>"}} with i 0-based. Fixed text of that ARN: the arn:aws:mediaconnect partition/service prefix, the ":entitlement:" resource type and the "Multiplex-", "-pipeline-" literals; variable parts: region and account from the endpoint/caller, the multiplex id from state, the pipeline index, and the opaque entitlement id (a per-run generated value, not itself a requirement).
Emulator: destinations is absent from the 200 body, so both destinations[0] and destinations[1] are missing.
Why: a client that fans a multiplex out to MediaConnect reads entitlementArn off the multiplex to create its Flow source. With no destinations it cannot discover either pipeline's entitlement, so multiplex -> MediaConnect wiring cannot be configured at all.
Fix: the multiplex state must mint one MultiplexOutputDestination per pipeline when the multiplex is created, and the shared Multiplex projection the multiplex serializers use must emit destinations[].mediaConnectSettings.entitlementArn.

Cause 2 of 5 — StopMultiplex omits destinations (fixture medialive-stop-multiplex-that-never-started, step task#3).
AWS: StopMultiplexResponse carries the same Destinations member (Smithy: StopMultiplex output Destinations -> __listOfMultiplexOutputDestination, http 202).
Emulator: 202 with destinations absent; destinations[0] and destinations[1] missing.
Why: the stop response is the client's read-back of the multiplex, so the entitlement ARNs disappear from the one body returned by the stop path.
Fix: same Multiplex projection/state as cause 1, reached from the StopMultiplex handler's serializer.

Cause 3 of 5 — DeleteMultiplex omits destinations (fixture medialive-stop-multiplex-that-never-started, step task#5).
AWS: DeleteMultiplexResponse carries Destinations (Smithy: DeleteMultiplex output Destinations -> __listOfMultiplexOutputDestination, http 202).
Emulator: 202 with destinations absent; destinations[0] and destinations[1] missing.
Why: a client that records the entitlements it must tear down on the MediaConnect side loses them in the delete response.
Fix: same Multiplex projection/state as cause 1, reached from the DeleteMultiplex handler's serializer.

Cause 4 of 5 — UpdateMultiplex omits multiplex.destinations (fixture multiplex-update-settings-and-alerts, step task#3).
AWS: UpdateMultiplexResponse wraps the whole multiplex (Smithy: UpdateMultiplex output Multiplex -> Multiplex, jsonName "multiplex", http 200), and Multiplex carries the same Destinations member.
Emulator: 200 with $.multiplex.destinations[0] and $.multiplex.destinations[1] missing.
Why: an update that does not touch destinations still returns a multiplex with no destinations, so a client refreshing its cached multiplex from the update response drops the entitlement ARNs it had.
Fix: same Multiplex projection/state as cause 1, reached through the nested Multiplex encoder used by UpdateMultiplex.

Cause 5 of 5 — ListMultiplexAlerts answers 404 for a multiplex that still exists (fixture multiplex-update-settings-and-alerts, step task#8).
AWS: GET /prod/multiplexes/{MultiplexId}/alerts answers 200 with the modeled ListMultiplexAlertsResponse — Alerts -> __listOfMultiplexAlert (jsonName "alerts"), serialized as an empty list when the multiplex currently has no alerts — plus the paginated NextToken. The modeled 404 NotFoundException is for a multiplex the account does not hold; AWS does not use it for a live multiplex with no alerts. The recording expects 200 with "alerts": [].
Emulator: 404, with no alerts member in the body. The same fixture serves this multiplex 200 at task#3 (UpdateMultiplex) and at task#5 (DescribeMultiplex) and only deletes it later, at task#9, so the multiplex is live when the alert listing refuses it. Hypothesis: the alert listing resolves the multiplex through its alerts record rather than through the multiplex store, so a multiplex that has never raised an alert reads as a missing resource.
Why: a client polling a multiplex's alerts — the normal way to watch a multiplex for faults — gets NotFoundException for a healthy multiplex and cannot distinguish "no alerts" from "multiplex gone"; monitoring loops abort on a resource they just read successfully.
Fix: the ListMultiplexAlerts handler must resolve the multiplex against the multiplex store and 404 only when that lookup fails, then serialize alerts as an empty list when the resolved multiplex holds none.

## Evidence
Replay of trace set simparity-wire-aws-v1 (50 fixtures, 396 steps, 129 mismatched) reports these five clusters with stub_path empty and owned_by empty (net-new):

1. DescribeMultiplex, medialive-multiplex-program-lifecycle#task#2, expected 200 / actual 200: "$.destinations[0]: missing (expected {'mediaConnectSettings': {'entitlementArn': '<shaped-not-asserted>'}}, got None); $.destinations[1]: missing (expected {'mediaConnectSettings': {'entitlementArn': '<shaped-not-asserted>'}}, got None)". Cluster also covers medialive-multiplex-program-lifecycle#task#7, #task#13, medialive-stop-multiplex-that-never-started#task#4, multiplex-update-settings-and-alerts#task#5.

2. StopMultiplex, medialive-stop-multiplex-that-never-started#task#3, expected 202 / actual 202: "$.destinations[0]: missing (expected {'mediaConnectSettings': {'entitlementArn': 'arn:aws:mediaconnect:us-west-2:000000000000:entitlement:<id>:Multiplex-6000000-pipeline-0'}}, got None); $.destinations[1]: missing (... -pipeline-1 ...)".

3. DeleteMultiplex, medialive-stop-multiplex-that-never-started#task#5, expected 202 / actual 202: both destinations[0] and destinations[1] missing (same mediaConnectSettings.entitlementArn shape). Cluster also covers multiplex-update-settings-and-alerts#task#9.

4. UpdateMultiplex, multiplex-update-settings-and-alerts#task#3, expected 200 / actual 200: "$.multiplex.destinations[0]: missing ...; $.multiplex.destinations[1]: missing ..." (mediaConnectSettings.entitlementArn, pipeline-0 and pipeline-1).

5. ListMultiplexAlerts, multiplex-update-settings-and-alerts#task#8: "status: expected 200, got 404; $.alerts: missing (expected [], got None)".

The concrete ARNs, multiplex id 6000000 and entitlement ids above are one run's values; the requirement is the two-element per-pipeline destinations list with mediaConnectSettings.entitlementArn present, and 200 with an empty alerts list for a live multiplex.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Causes 1-4: create a multiplex (CreateMultiplex with a two-pipeline MultiplexSettings), then call DescribeMultiplex, UpdateMultiplex, StopMultiplex and DeleteMultiplex on it and inspect the destinations member (nested under multiplex for UpdateMultiplex). Each body comes back with no destinations list, where AWS returns one entry per pipeline carrying mediaConnectSettings.entitlementArn. Replay fixtures medialive-multiplex-program-lifecycle#task#2, multiplex-update-settings-and-alerts#task#3, medialive-stop-multiplex-that-never-started#task#3 and #task#5.
3. Cause 5: with that same multiplex still live (before any delete), call ListMultiplexAlerts on its id. The emulator answers 404 with no alerts member; AWS answers 200 with "alerts": []. Replay fixture multiplex-update-settings-and-alerts#task#8 — the step is preceded in the same fixture by a 200 UpdateMultiplex (task#3) and a 200 DescribeMultiplex (task#5) on the same multiplex and followed by its delete at task#9.
