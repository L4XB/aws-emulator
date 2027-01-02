Issue-Source: trace-sweep-divergence
Issue-Trace: geo-routes-snap-to-roads-basic-success
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-routes-snap-to-roads-basic-success geo-routes-snap-to-roads-invalid-coordinate-rejected geo-routes-snap-to-roads-snap-radius-out-of-range-rejected geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected geo-routes-snap-to-roads-truck-height-out-of-range-rejected geo-routes-snap-to-roads-truck-width-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedGeometry.Polyline
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedTracePoints[*].Confidence
Issue-Key: geo-routes|SnapToRoads|2xx->2xx|$.SnappedTracePoints[*].SnappedPosition[*]
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 994cd7e2b6637fa8212fa5d8aa16475fd2d082da

# SnapToRoads snapped positions, confidence scores and snapped geometry are not the road-network match of the submitted trace

> _Note: this issue was identified against the code base at commit `994cd7e2b6637fa8212fa5d8aa16475fd2d082da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SnapToRoads

## Description
This issue carries FOUR causes (Cause 1 of 4 .. Cause 4 of 4), all in service geo-routes, all on operation SnapToRoads, all reported by replay_wire_corpus against trace set simparity-wire-aws-v1 with stub_path "" and owned_by [] — replay names no owning issue on any of them. They are four distinct replay clusters (four distinct divergence_keys over four distinct traces), so a fixer must close and re-replay all four; a change that repairs one trace's matcher behaviour does not demonstrably repair the others, which is why each cause carries its own fixture#step.

The OPEN geo-routes issues do NOT cover these: 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not.md is CalculateRoutes leg metrics plus OptimizeWaypoints hop costs and the pricing-bucket header and does not name SnapToRoads; 20261212T053159Z (CalculateIsolines SnappedOrigin) and 20270101T234356Z (CalculateIsolines Avoid.Areas) are other operations. The several RESOLVED issues that mention snap-to-roads (e.g. 20261220T094047Z, 20261210T113129Z, 20261205T193401Z) are in the resolved folder and a resolved issue never covers a live failure — replay still reports these four clusters against the current checkout.

All four are HTTP 200 -> 200, so no status, error code or error message participates in any cause: the response shape, member presence and required-member coverage are all correct. What diverges is the VALUE of the match.

=== Cause 1 of 4: snapped positions, per-point Confidence and the interpolated SnappedGeometry all differ from the recorded match on a plain multi-point trace — fixture geo-routes-snap-to-roads-basic-success, step task#1 ===
AWS: Smithy com.amazonaws.georoutes#SnapToRoads (POST /v2/snap-to-roads, 200 [defaulted], readonly; input TracePoints -> RoadSnapTracePointList @required @length 2..5000, SnapRadius -> DistanceMeters @range 0..10000 default 0, TravelMode, TravelModeOptions, SnappedGeometryFormat; output SnappedTracePoints @required, SnappedGeometry, SnappedGeometryFormat @required, Notices @required, PricingBucket @required header x-amz-geo-pricing-bucket; errors ValidationException 400, AccessDeniedException 403, ThrottlingException 429, InternalServerException 500). Smithy RoadSnapSnappedTracePoint: SnappedPosition -> Position @required @length 2..2 "Snapped position of the TracePoint provided within the request, at the same index"; OriginalPosition @required "Position of the TracePoint provided within the request, at the same index"; Confidence -> SensitiveDouble @required @range 0..1 "Confidence value for the correctness of this point match". Smithy RoadSnapSnappedGeometry.Polyline -> Polyline @length min 1 "An ordered list of positions used to plot a route on a map in a lossy compression format" (mutually exclusive with LineString). The requirement is value-independent: each SnappedPosition must be the point on the road of the network that the matcher actually matched that trace point onto for the requested travel mode, each Confidence must be the score of THAT match (high where the submitted fix already lies on its road and unambiguous, low where a neighbouring road was an equally good candidate), and SnappedGeometry must be the interpolated path through exactly those snapped points, in order.
Emulator: for the same request the emulator returns a different match entirely. Positions are displaced and, more tellingly, displaced inconsistently per point rather than uniformly: "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.33718, got -122.33633)" and "[1].SnappedPosition[1]: expected 47.61071, got 47.6111" move the point about 60-70 m, while "[0].SnappedPosition[0]: expected -122.33662, got -122.33661" moves only in the last published digit — so the points were matched onto different roads, not merely rounded differently. The confidence scores are uncorrelated with the recorded ones and in places inverted: "[0].Confidence: expected 1, got 0.55" (AWS reports a certain match where the emulator is half-confident), "[1].Confidence: expected 0.05, got 0.66" and "[2].Confidence: expected 0.04, got 0.29" (AWS reports a nearly-unusable match where the emulator is confident). The polyline differs over its whole length ($.SnappedGeometry.Polyline: expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwH...'): the emulator's encodes many short, repeating, axis-aligned segments, while the recorded one encodes longer varied runs. Hypothesis: the matcher snaps to the synthetic axis-aligned grid network materialised in services/service-com-amazonaws-georoutes-routesservice/src/state.rs instead of the road network the recording was made against, and derives Confidence from that grid's offsets; that also explains the repeating short-segment polyline.
Why: a client that draws the snapped trace renders a path on roads the vehicle never travelled, and one that filters fixes by Confidence (the member's whole documented purpose) keeps the points AWS marks unusable and drops the ones AWS certifies — so telematics cleanup, map-matched mileage and any downstream routing from the snapped path are all wrong, and wrong deterministically: the handler reads no clock and no random source, so the same trace always returns the same wrong match.
Fix: the road-snap matcher and its scoring — the snapping/interpolation in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs (its match_confidence and the geometry interpolation) resolving against the road graph in services/service-com-amazonaws-georoutes-routesservice/src/state.rs. The serializer needs no change; the correction belongs in the state/model layer so every operation of this service answers from one consistent network.
Traces: geo-routes-snap-to-roads-basic-success#task#1 (cluster representative; affected_count 1).

=== Cause 2 of 4: the same matcher divergence on a trace replayed after a rejected request, including the polyline — fixture geo-routes-snap-to-roads-invalid-coordinate-rejected, step task#3 ===
AWS: same model citations as Cause 1 (SnappedTracePoints @required with per-index SnappedPosition/OriginalPosition/Confidence, SnappedGeometry.Polyline). Requirement unchanged: the published match must be the road-network match of the submitted trace, and the polyline the interpolation through it.
Emulator: a distinct cluster (its own divergence_key over this fixture) reporting "$.SnappedTracePoints[0].Confidence: value_mismatch (expected 0.14, got 0.56)" — an inversion, AWS judging the match poor where the emulator judges it good — alongside "[1].Confidence: expected 1, got 0.95", "[0].SnappedPosition[0]: expected -122.34181, got -122.34211", "[0].SnappedPosition[1]: expected 47.60998, got 47.61016", "[1].SnappedPosition: expected [-122.34277, 47.61098], got [-122.34283, 47.611]", and "$.SnappedGeometry.Polyline: expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'". Status 200 and every required member is present.
Why: as Cause 1 — the snapped trace and its confidences are this operation's product. This cluster additionally shows the defect is not confined to a clean first request in a fixture: the step that follows a rejected request returns the same wrong match, so a client retrying after a validation failure gets no better answer.
Fix: same component as Cause 1 — services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs over the road graph in src/state.rs.
Traces: geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (cluster representative) and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2 (affected_count 2).

=== Cause 3 of 4: Confidence collapses on a trace whose positions are nearly right, so the scores alone diverge — fixture geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected, step task#1 ===
AWS: same model citations; RoadSnapSnappedTracePoint.Confidence -> SensitiveDouble @required @range 0..1, "Confidence value for the correctness of this point match". Where a submitted fix already lies on its road and no other road is a comparable candidate, AWS reports the top of the range for that point.
Emulator: this cluster's positions agree to within the last published digit ("[0].SnappedPosition[0]: expected -122.6765, got -122.67649", "[1].SnappedPosition[1]: expected 45.52259, got 45.52267") yet the scores collapse: "[0].Confidence: value_mismatch (expected 1, got 0.37)" and "[1].Confidence: expected 1, got 0.07" — AWS certifies both matches while the emulator reports the second as all but unmatched. Because the positions here are essentially right, this cluster isolates the SCORING from the snapping: the confidence formula is wrong on its own terms, not merely a consequence of matching the wrong road, so a fix to the geometry alone leaves this cluster diverging and it must be re-replayed separately.
Why: Confidence is the member clients threshold on to decide whether to trust or discard a fix. Reporting 0.07 where AWS reports 1 makes a correctly matched point look unusable, so a client's filter discards good data and its coverage metrics understate the matched share of every trace.
Fix: the match-confidence computation in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs (match_confidence and the precision it is read off at), scoring against the road graph in src/state.rs: score the point's own displacement against the next-best candidate road so an unambiguous on-road fix takes the range maximum.
Traces: geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#1 (cluster representative; affected_count 1).

=== Cause 4 of 4: truck-mode traces snap to a different path, with positions diverging by more than 80 m and confidences inverted — fixture geo-routes-snap-to-roads-truck-height-out-of-range-rejected, step task#1 ===
AWS: same model citations, plus SnapToRoadsRequest.TravelMode -> RoadSnapTravelMode and TravelModeOptions -> RoadSnapTravelModeOptions: the matcher must only match onto roads the requested travel mode may use, so a truck trace snaps to the truck-usable network.
Emulator: a distinct cluster reporting the largest positional divergence of the four — "$.SnappedTracePoints[1].SnappedPosition[0]: value_mismatch (expected -122.67444, got -122.67519)" with "[1].SnappedPosition[1]: expected 45.52413, got 45.52417" (≈60 m), "[0].SnappedPosition[0]: expected -122.676, got -122.67585", "[2].SnappedPosition: expected [-122.6744, 45.52525], got [-122.67434, 45.5252]" — and inverted scores "[0].Confidence: expected 0.66, got 0.15" and "[2].Confidence: expected 0.88, got 0.02", i.e. AWS reports a good match where the emulator reports a near-total miss. The polyline again differs over its whole length (expected 'BG8nw62C_xx_pHA8GA0eU4XUgoBgtBvCssBjDsOTkNTwHA0KAA0F', got 'BGkkw62Czox_pH8BAwHUkIoBwHnBkITwHUkIoBwHnB…'), with the emulator's made of repeating short axis-aligned runs.
Why: as Cause 1, and for truck traffic the consequence is larger: a matched path on roads a truck may not use, combined with confidences that mark the genuinely matched points as noise, makes the operation unusable for the mode it was requested for.
Fix: same component as Cause 1 — the matcher and its travel-mode road filter in services/service-com-amazonaws-georoutes-routesservice/src/ops/snap_to_roads.rs over the road graph in src/state.rs.
Traces: geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#1 (cluster representative) and geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#1 (affected_count 2).

Every coordinate, confidence and polyline quoted above is the recording's value illustrating the fault; the requirement is that SnappedPosition be the road-network match of the trace point at the same index, Confidence the score of that match, and SnappedGeometry the interpolation through them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: emulator_up true, bootstrap_signal false, 35 fixtures replayed, 91 steps (69 passed, 22 mismatched, 0 errored, 0 blocked), score_pct 75.8, divergence_count 8. All four clusters below are service geo-routes, operation SnapToRoads, verdict mismatch, expected_status 200 / actual_status 200, stub_path "", owned_by [].

CAUSE 1 — geo-routes-snap-to-roads-basic-success#task#1
  $.SnappedTracePoints[0].Confidence: expected 1, got 0.55
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.33662, got -122.33661
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 47.61009, got 47.61016
  $.SnappedTracePoints[1].Confidence: expected 0.05, got 0.66
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.33718, got -122.33633
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 47.61071, got 47.6111
  $.SnappedTracePoints[2].Confidence: expected 0.04, got 0.29
  $.SnappedTracePoints[2].SnappedPosition[0]: expected -122.33678, got -122.33599
  $.SnappedTracePoints[2].SnappedPosition[1]: expected 47.61293, got 47.61216
  $.SnappedTracePoints[3].Confidence: expected 0.12, got 0.1
  $.SnappedTracePoints[3].SnappedPosition[0]: expected -122.33605, got -122.33568
  $.SnappedTracePoints[3].SnappedPosition[1]: expected 47.61324, got 47.61317
  $.SnappedGeometry.Polyline: expected 'BG0u856C326qpHwHnGgP3NgP3Nof_dkNvM8GnGoL_JkN7L8QvR8Lkc4IoVgKkX8B4D0UkwB8GoQ8G8Q', got 'BGgz856Cj26qpHAoBUkITwHkITwHUkIoBwHnBkITwHUkIoB4DT4DTkITwHUkIoBwHnBkITwHUkIoBwHnBUkITwHAoGA8BAwHkIoBwHnBkITwHUkIoBwHnBkITwHUoBkIT8B'
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0].Confidence,…,$.SnappedTracePoints[3].SnappedPosition[1]
  affected (1): geo-routes-snap-to-roads-basic-success#task#1
  Reading: per-point displacements differ by two orders of magnitude between indexes (last digit on [0], ~60-70 m on [1] and [2]) and the confidences are inverted — a different road match, not rounding.

CAUSE 2 — geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3
  $.SnappedTracePoints[0].Confidence: expected 0.14, got 0.56
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.34181, got -122.34211
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 47.60998, got 47.61016
  $.SnappedTracePoints[1].Confidence: expected 1, got 0.95
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.34277, got -122.34283
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 47.61098, got 47.611
  $.SnappedGeometry.Polyline: expected 'BG4n856Cj7krpHkIwMoGsJkD4DsJ_JkNjS4cjwBnGrJ', got 'BGgz856C7tlrpHAnGAjIUvHTjIAvHAjIkITwHUkIoBwHnBkITwHU0FU'
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0].Confidence,$.SnappedTracePoints[0].SnappedPosition[0],$.SnappedTracePoints[0].SnappedPosition[1],$.SnappedTracePoints[1].Confidence,$.SnappedTracePoints[1].SnappedPosition[0],$.SnappedTracePoints[1].SnappedPosition[1]
  affected (2): geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3, geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2
  Reading: confidence inversion on index 0 (0.14 -> 0.56) with a whole-length polyline difference.

CAUSE 3 — geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#1
  $.SnappedTracePoints[0].Confidence: expected 1, got 0.37
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.6765, got -122.67649
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 45.52306, got 45.52316
  $.SnappedTracePoints[1].Confidence: expected 1, got 0.07
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.6752, got -122.67519
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 45.52259, got 45.52267
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedTracePoints[0].Confidence,$.SnappedTracePoints[0].SnappedPosition[0],$.SnappedTracePoints[0].SnappedPosition[1],$.SnappedTracePoints[1].Confidence,$.SnappedTracePoints[1].SnappedPosition[0],$.SnappedTracePoints[1].SnappedPosition[1]
  affected (1): geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#1
  Reading: no SnappedGeometry divergence and positions agreeing to the last published digit, yet both confidences collapse from 1 — the scoring is its own defect and needs its own re-replay.

CAUSE 4 — geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#1
  $.SnappedTracePoints[0].Confidence: expected 0.66, got 0.15
  $.SnappedTracePoints[0].SnappedPosition[0]: expected -122.676, got -122.67585
  $.SnappedTracePoints[0].SnappedPosition[1]: expected 45.52307, got 45.52301
  $.SnappedTracePoints[1].Confidence: expected 0.06, got 0.07
  $.SnappedTracePoints[1].SnappedPosition[0]: expected -122.67444, got -122.67519
  $.SnappedTracePoints[1].SnappedPosition[1]: expected 45.52413, got 45.52417
  $.SnappedTracePoints[2].Confidence: expected 0.88, got 0.02
  $.SnappedTracePoints[2].SnappedPosition[0]: expected -122.6744, got -122.67434
  $.SnappedTracePoints[2].SnappedPosition[1]: expected 45.52525, got 45.5252
  $.SnappedGeometry.Polyline: expected 'BG8nw62C_xx_pHA8GA0eU4XUgoBgtBvCssBjDsOTkNTwHA0KAA0F', got 'BGkkw62Czox_pH8BAwHUkIoBwHnBkITwHUkIoBwHnBkITwHUUkITwHTkIUwHUkIAoBToGTkIUwHUkITwHTkIUwHkInBwHoBkIoBwHnBkInBwHoBkIoBwHnBwCA'
  divergence_key: service=geo-routes|SnapToRoads|status=200->200|keys=$.SnappedGeometry.Polyline,$.SnappedTracePoints[0..2].Confidence,$.SnappedTracePoints[0..2].SnappedPosition[*]
  affected (2): geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#1, geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#1
  Reading: largest positional divergence of the four (~60 m on index 1) with confidence 0.88 -> 0.02 on index 2.

All four clusters are HTTP 200 -> 200: no status, error code or error message diverges, and every @required member is present. Nothing per-run participates (no request id, timestamp or clock value appears in any key), so all four are deterministic.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus, no arguments). Confirm emulator_up true and bootstrap_signal false.
2. Cause 1: replay geo-routes-snap-to-roads-basic-success#task#1 — POST /v2/snap-to-roads with a multi-point trace. Compare SnappedTracePoints[*].SnappedPosition and .Confidence and SnappedGeometry.Polyline against the recorded 200: every point is matched onto a different road and the confidences are uncorrelated (index 0 expected 1, got 0.55; index 1 expected 0.05, got 0.66).
3. Cause 2: replay geo-routes-snap-to-roads-invalid-coordinate-rejected#task#3 (and geo-routes-snap-to-roads-snap-radius-out-of-range-rejected#task#2) — the snap step that follows a rejected request. SnappedPosition, Confidence (index 0 expected 0.14, got 0.56) and the whole Polyline diverge.
4. Cause 3: replay geo-routes-snap-to-roads-trace-point-speed-below-zero-rejected#task#1 — here the positions agree to the last published digit and SnappedGeometry does not diverge at all, yet both Confidence values collapse from the expected 1 to 0.37 and 0.07. This isolates the scoring from the snapping: a geometry-only fix leaves this step diverging.
5. Cause 4: replay geo-routes-snap-to-roads-truck-height-out-of-range-rejected#task#1 (and geo-routes-snap-to-roads-truck-width-out-of-range-rejected#task#1) — a truck-mode trace. SnappedPosition[1] is ~60 m off, Confidence on index 2 is 0.02 against the expected 0.88, and the Polyline differs over its whole length.
6. All four are deterministic (no clock or random source participates). Re-replay ALL FOUR representatives to confirm a fix: repairing the matcher geometry alone leaves Cause 3 diverging, and repairing the confidence formula alone leaves Causes 1, 2 and 4 diverging.
