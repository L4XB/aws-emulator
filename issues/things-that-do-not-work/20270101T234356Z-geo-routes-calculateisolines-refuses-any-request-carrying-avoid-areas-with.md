Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: geo-routes.calculate-isolines-avoid-polygon-second-ring-rejected
Issue-Shape-Id: com.amazonaws.georoutes#RoutesService
Issue-Key: geo-routes|CalculateIsolines|NotImplemented
Issue-Finder-Service: com.amazonaws.georoutes#RoutesService
Issue-Trace-Services: com.amazonaws.georoutes#RoutesService
Issue-Commit: 36db062be89b1fead0ddb3deec4ac068ecb159d4

# CalculateIsolines refuses any request carrying Avoid.Areas with NotImplemented instead of honouring the avoidance area and validating the single-ring Polygon constraint

> _Note: this issue was identified against the code base at commit `36db062be89b1fead0ddb3deec4ac068ecb159d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CalculateIsolines

## Description
REOPENS 20261029T183444Z-geo-routes-calculateisolines-stub.md: its fix left the call refused.

Cause 1 of 1: `CalculateIsolines` answers the scaffold's NotImplemented (HTTP 501) for every request whose `Avoid.Areas` member is present, so neither the successful single-ring case nor the modelled length constraint on `Avoid.Areas[].Geometry.Polygon` is reachable. Failing check id: geo-routes.calculate-isolines-avoid-polygon-second-ring-rejected.

AWS: `Avoid` (IsolineAvoidanceOptions) is a modelled, optional input member of `CalculateIsolines`, and its `Areas` member (IsolineAvoidanceAreaList of IsolineAvoidanceArea, whose `Geometry` is required) is documented as a best-effort preference: "Specifies geographic areas to avoid where possible. Routes may still pass through these areas if no reasonable alternative exists." AWS therefore ACCEPTS a well-formed `Avoid.Areas` request and returns the normal 200 response (Isolines, one per threshold, each with its TimeThreshold/DistanceThreshold and non-empty Geometries). The only modelled errors for the operation are AccessDeniedException (403), InternalServerException (500), ThrottlingException (429) and ValidationException (400) — NotImplemented is not among them and AWS never returns it. Smithy: `IsolineAvoidanceAreaGeometry$Polygon` targets `LinearRings` with `@length(min: 1, max: 1)` ("The first ring defines the outer boundary; subsequent rings will be ignored."), so a Polygon carrying two rings violates a modelled constraint and is refused with ValidationException (HTTP 400, code `ValidationException`). The message is the standard constrained-member sentence: fixed text `'` + member path + `' must have length at most ` + the modelled maximum — here the member path is taken from the request's own shape (`Avoid.Areas[0].Geometry.Polygon`, with the list index coming from the request) and the limit from the model (1), giving `'Avoid.Areas[0].Geometry.Polygon' must have length at most 1`. Reference: https://docs.aws.amazon.com/location/latest/APIReference/API_IsolineAvoidanceAreaGeometry.html

Emulator: any `CalculateIsolines` call that sets `Avoid.Areas` is refused outright — botocore reports `An error occurred (NotImplemented) when calling the CalculateIsolines operation: operation CalculateIsolines with Avoid.Areas is scaffolded but not implemented in this emulator`. This is deliberate in the handler: its module docs state "`Avoid.Areas` and `Avoid.ControlledAccessHighways` answer 501, as they do on the sibling operations". Consequently the valid single-ring request (one closed outer ring, TravelMode=Car, Thresholds.Time=[300]) never gets its 200/Isolines answer, and the invalid two-ring request never gets the 400/ValidationException it must get — both collapse into the same 501/NotImplemented.

Why: a client that passes avoidance areas — the ordinary way to exclude a construction zone or a restricted neighbourhood from a service-area calculation — gets no isolines at all from the emulator, and an unmodelled error code its SDK error handling cannot classify (NotImplemented is not in the operation's error set, so retry/validation branches that key on ValidationException or on a 2xx never fire). Worse, a genuinely invalid request (two rings) is indistinguishable from a valid one, so input validation built against AWS is never exercised and a bug in the caller's polygon construction ships undetected.

Fix: `CalculateIsolines`'s handler and its input validation in services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_isolines.rs — remove the Avoid.Areas 501 refusal so the operation proceeds (the avoidance preference may be honoured best-effort or, as AWS permits when no reasonable alternative exists, not alter the computed boundary), and add the modelled `@length(min:1,max:1)` check on `IsolineAvoidanceAreaGeometry$Polygon` (and the parallel `PolylinePolygon`) to the request validator so a second ring yields ValidationException (400) with the constrained-member message quoted above, with the member path built from the offending request path.

Traces: geo-routes.calculate-isolines-avoid-polygon-second-ring-rejected. Neither open geo-routes issue covers this: 20261212T053159Z-geo-routes-calculateisolines-snappedorigin-is-a-point-on-the-synthetic.md concerns the SnappedOrigin value and 20261229T143858Z-geo-routes-route-metrics-and-pricingbucket-are-not.md concerns route metrics/PricingBucket; both presume the call succeeds. File and line citation: the refusal policy is documented at services/service-com-amazonaws-georoutes-routesservice/src/ops/calculate_isolines.rs lines 41-44.

## Evidence
Check geo-routes.calculate-isolines-avoid-polygon-second-ring-rejected.

Request A (must succeed): CalculateIsolines(Origin=[lon,lat], TravelMode="Car", Thresholds={"Time":[300]}, Avoid={"Areas":[{"Geometry":{"Polygon":[<one closed ring>]}}]}).
  Expected (AWS): HTTP 200 with Isolines of length 1, Isolines[0].TimeThreshold == the requested threshold (300), and a non-empty Isolines[0].Geometries.
  Actual (emulator): HTTP 501, Error.Code="NotImplemented", Error.Message="operation CalculateIsolines with Avoid.Areas is scaffolded but not implemented in this emulator" (botocore.exceptions.ClientError raised in client.py _make_api_call).

Request B (must be refused): the same call with Polygon carrying two closed rings (an outer ring and an inner ring inside it).
  Expected (AWS): HTTP 400, Error.Code="ValidationException", Error.Message="'Avoid.Areas[0].Geometry.Polygon' must have length at most 1" — fixed text "'<path>' must have length at most <max>", with <path> taken from the request (the avoidance-area index is the request's) and <max>=1 from the Smithy @length trait on IsolineAvoidanceAreaGeometry$Polygon.
  Actual (emulator): the same HTTP 501 / NotImplemented as Request A; the check never reaches this assertion because Request A already fails.

Model evidence (smithy_query shape=IsolineAvoidanceAreaGeometry, model services/service-com-amazonaws-georoutes-routesservice/smithy-model/com-amazonaws-georoutes-routesservice.json): member Polygon -> target LinearRings, length {min:1, max:1}. smithy_query operation=CalculateIsolines errors: AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400) — no NotImplemented.

## Steps to Reproduce
1. Boot the geo-routes emulator from this checkout.
2. Call CalculateIsolines with Origin=[-122.3321, 47.6062], TravelMode="Car", Thresholds={"Time":[300]} and Avoid={"Areas":[{"Geometry":{"Polygon":[[[-122.32,47.60],[-122.31,47.60],[-122.31,47.61],[-122.32,47.61],[-122.32,47.60]]]}}]}. Observe HTTP 501 NotImplemented instead of a 200 carrying one isoline for the 300s threshold.
3. Repeat the call with a second, inner ring appended to the same Polygon. Observe the same 501 NotImplemented instead of HTTP 400 ValidationException with message "'Avoid.Areas[0].Geometry.Polygon' must have length at most 1".
4. Replay geo-routes.calculate-isolines-avoid-polygon-second-ring-rejected to confirm.
