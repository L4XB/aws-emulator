Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-calculate-isolines-distance-threshold
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-calculate-isolines-distance-threshold
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateIsolines|2xx->2xx|$.SnappedOrigin[*]
Issue-Commit: 2915410a129dfd1002f081e324df4f47a78422d4

# CalculateIsolines SnappedOrigin is a point on the synthetic grid network, not the road-snapped anchor

> _Note: this issue was identified against the code base at commit `2915410a129dfd1002f081e324df4f47a78422d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CalculateIsolines

## Description
This issue carries ONE cause (Cause 1 of 1). It is the only geo-routes divergence cluster in this replay that reports stub_path "" AND owned_by [] — the six other clusters are owned by the two open geo-routes issues (20261208T090220Z-geo-routes-route-matrix-waypoint-optimization-and-snap-to-roads.md and 20261208T171215Z-geo-routes-calculateroutes-leg-place-coordinates-are-synthesized-originalposition-is.md) and are not re-filed here. Neither of those open issues names CalculateIsolines$SnappedOrigin. Several RESOLVED issues report this same member (20261114T030203Z-geo-routes-calculateisolines-snappedorigin-is-the-request-origin-rounded-not.md, 20261123T182046Z-geo-routes-calculateisolines-snappedorigin-is-the-request-origin-rounded-instead.md, 20261129T220209Z-geo-routes-calculateisolines-snappedorigin-is-the-request-origin-quantized-not.md); they are marked fixed and therefore cover nothing, and the cluster is live against this checkout, so it is filed here as the remainder/regression. The earlier shape of the defect (SnappedOrigin = the request Origin rounded/quantized) is gone — the emulator now moves the position in BOTH coordinates — but the point it moves it to is still not the point AWS's road network snaps to.

=== Cause 1 of 1: CalculateIsolines SnappedOrigin is the anchor matched onto the emulator's uniform synthetic road grid instead of the road-network point the isoline was actually computed from — fixture geo-routes-calculate-isolines-distance-threshold, step task#1 ===
AWS: Smithy com.amazonaws.georoutes#CalculateIsolines (http POST /v2/isolines, code 200 [defaulted], readonly; input Origin -> Position @length 2..2 @sensitive, Destination -> Position @length 2..2 @sensitive, Thresholds @required; output Isolines @required @length 1..5, IsolineGeometryFormat @required, PricingBucket @required header x-amz-geo-pricing-bucket, SnappedOrigin -> Position @length 2..2 @sensitive, SnappedDestination -> Position @length 2..2 @sensitive; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500 retryable). The model documents SnappedOrigin as "The actual point on the road network used for calculations, which may differ from the requested origin if Origin was not directly on a road" (SnappedDestination likewise for the destination-anchored form). SnappedOrigin is therefore a DERIVED value with two properties that hold independently of any one recording's numbers: (a) it is a coordinate OF the road network AWS routes on — the nearest point of the carriageway the anchor's travel mode may use, so both of its coordinates come off that network and neither is the submitted coordinate re-emitted or a lattice value of some fixed spacing; and (b) it is the SAME point the returned Isolines were computed from, so the offset between Origin and SnappedOrigin is exactly how far the caller's own point lay off a usable road. The status and shape are otherwise correct here: the recorded and the served response are both HTTP 200 with no error code, so no error code or error message diverges — the divergence is confined to the value of the SnappedOrigin member.
Emulator: the step returns 200 but SnappedOrigin diverges in both coordinates. Replay reports $.SnappedOrigin[0]: value_mismatch (expected -122.3421045, got -122.3421048) and $.SnappedOrigin[1]: value_mismatch (expected 47.6097019, got 47.6096652) — the latitude is displaced by ~3.7e-5 degrees, about 4 m on the ground, which is the order of the snap offset itself, so the reported snap is to a different point of road than AWS's. The cause is that the emulator has no road network: state.rs builds a UNIFORM SYNTHETIC GRID (ROAD_SPACING_DEG = 0.0005 with a whole-precision CARRIAGEWAY_OFFSET_DEG and a CARRIAGEWAY_BOW_M = 1.5 bow between junctions) and ComAmazonawsGeoroutesRoutesserviceState::snap projects the anchor onto the nearest grid carriageway its travel mode may use; the handler then publishes that projection verbatim as SnappedOrigin. Any anchor therefore snaps to a grid artefact whose position is a function of the request coordinate and the grid constants, and only coincidentally near a real road — the same synthetic-network root cause the open route-matrix/snap-to-roads and CalculateRoutes-leg issues describe for other members, surfacing on this member.
Why: a client that relies on AWS's behaviour reads SnappedOrigin to show the caller where its isoline anchor actually sits, to decide whether the submitted Origin was on a road at all, and to measure how far off it was (the Origin-to-SnappedOrigin offset); it also uses SnappedOrigin as the common anchor when it overlays the isoline on a map or compares the isoline against a CalculateRoutes/SnapToRoads result for the same point. Against the emulator all of those read a grid-lattice point several metres from the road AWS would have used, so a map overlay is anchored off-road, an "is my point on a road / how far off is it" check returns the wrong offset, and the isoline is anchored somewhere a real client-side cross-check cannot reproduce. Because the member is modelled @sensitive and the response is a plain 200, nothing signals the substitution: the client silently consumes a wrong coordinate.
Fix: the shared road model's position matcher in the geo-routes service state — the snap/match component that CalculateIsolines' handler consumes for its anchor and republishes as SnappedOrigin/SnappedDestination. It is NOT a serializer defect (the member is present, is a 2-element Position, and is placed on the right side of the origin/destination split) and not a validation defect; it is the state layer's road-network model, which must match the anchor onto a network whose geometry is the one the recorded isolines were derived from, so that the published snap point and the isoline it anchors come from the same roads. The same component feeds the sibling operations' snapped/matched positions, so fixing it there keeps isoline, route, matrix and snap-to-roads answers for one position in agreement.
Traces: fixture geo-routes-calculate-isolines-distance-threshold, step task#1 (divergence_key service=geo-routes|CalculateIsolines|status=200->200|keys=$.SnappedOrigin[0],$.SnappedOrigin[1]; affected_count 1). Code citations for the fixer: services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_isolines.rs lines 455-473 (matched position -> snapped_origin/snapped_destination) and services/service-com-amazonaws-georoutes-routesservice/src/state.rs line 1203 (pub fn snap) with the grid constants at lines 100-126 (ROAD_SPACING_DEG, CARRIAGEWAY_OFFSET_DEG) and line 1726 (CARRIAGEWAY_BOW_M).

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200; bootstrap_signal false; 30 steps, 17 passed, 13 mismatched).

Cluster (verdict mismatch, stub_path "", owned_by []):
  service: geo-routes
  operation: CalculateIsolines
  fixture_id: geo-routes-calculate-isolines-distance-threshold
  step_key: task#1
  expected_status: 200   actual_status: 200
  detail:
    $.SnappedOrigin[0]: value_mismatch (expected -122.3421045, got -122.3421048)
    $.SnappedOrigin[1]: value_mismatch (expected 47.6097019, got 47.6096652)

Expected (recorded AWS): SnappedOrigin = [-122.3421045, 47.6097019] — a point of the road network the isoline was computed from.
Actual (emulator): SnappedOrigin = [-122.3421048, 47.6096652] — the anchor projected onto the synthetic grid carriageway (latitude displaced ~3.7e-5 deg, ~4 m; longitude ~3e-7 deg).

No status, error code or error message divergence: both responses are HTTP 200 and the only diverging members are the two SnappedOrigin coordinates. The coordinates above are this fixture's instance of the fault, not the requirement: the requirement is that SnappedOrigin be the nearest point of the road network the returned Isolines were computed from, read off that network in both coordinates.

The three earlier issues on this member are all status=fixed and so cover nothing; the two open geo-routes issues appear as owned_by on other clusters of this same replay and do not name CalculateIsolines$SnappedOrigin.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this checkout (the geo-routes service, com.amazonaws.georoutes#RoutesService, answers on the data listener).
2. Replay fixture geo-routes-calculate-isolines-distance-threshold, step task#1: POST /v2/isolines with the fixture's Origin and its distance Thresholds, signed with SigV4.
3. Observe HTTP 200 with the expected Isolines/PricingBucket shape, and compare $.SnappedOrigin against the recorded response.
4. SnappedOrigin[0] is -122.3421048 instead of -122.3421045 and SnappedOrigin[1] is 47.6096652 instead of 47.6097019 — the anchor is matched onto the emulator's uniform synthetic road grid rather than onto the road network the recorded isolines were derived from, displacing it ~4 m.
5. Re-replay the same fixture/step after the fix: SnappedOrigin must be the road-network point the returned Isolines were computed from, with both coordinates read off that network.
