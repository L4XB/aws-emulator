Issue-Source: trace-sweep-divergence
Issue-Trace: cwa-range-operator-threshold-metric-id
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cwa-range-operator-threshold-metric-id cwp-delete-anomaly-detector-describe-empty monitoring-dashboard-tags-and-not-found-boundary
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAnomalyDetectors|2xx->2xx|$.AnomalyDetectors[*].AnomalyDetectorId
Issue-Key: monitoring|PutAnomalyDetector|2xx->2xx|$.AnomalyDetectorId
Issue-Key: monitoring|ListDashboards|2xx->2xx|$.DashboardEntries[*].Size
Issue-Commit: 2dbbb32f7193fef6329ce9dbe7a4059b417f212d

# monitoring: 3 net-new causes — anomaly-detector ids minted as random UUIDs and ListDashboards Size reports a recomputed body length

> _Note: this issue was identified against the code base at commit `2dbbb32f7193fef6329ce9dbe7a4059b417f212d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAnomalyDetectors

## Description
Three net-new CloudWatch (service token `monitoring`) response-value divergences. Every one is a 200 OK whose body carries a field whose VALUE is not shaped the way AWS shapes it, so the status and the envelope look right and only a client that consumes the field notices. All three are net-new: the open monitoring issues 20261206T084107Z-monitoring-alarm-statereasondata-and-historydata-json-documents-diverge.md (alarm StateReasonData/HistoryData documents), 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md (alarm-write validation) and 20261102T112036Z-monitoring-cloudwatch-validationexception-messages-drop-the-offending-value-and.md (ValidationException wording) own the other 12 clusters this replay reported and none of them mentions anomaly detectors or dashboard sizing. A fixer must close ALL THREE causes below before submitting.

Cause 1 of 3: DescribeAnomalyDetectors returns an AnomalyDetectorId that is a freshly generated UUIDv4 instead of an AWS-shaped detector identifier.
AWS: recorded behavior only. Smithy (com.amazonaws.cloudwatch) models AnomalyDetector$AnomalyDetectorId as a string with @length min 1 max 128 and @pattern ^[A-Za-z0-9_./:%()+-]+$, documented only as "The unique identifier of the anomaly detector" — the model fixes no concrete format, so the requirement is the format the recording shows. The recorded DescribeAnomalyDetectors response carries an identifier whose shape the corpus asserts structurally (the fixture's own value is masked as '<shaped-not-asserted>'), and the dashed-hex UUIDv4 form the emulator emits is not that shape. The identifier is also the handle the API addresses a detector by: it is echoed back from PutAnomalyDetector, accepted in DescribeAnomalyDetectors' AnomalyDetectorIds filter (@length max 50) and must therefore denote the SAME detector across calls on the same account. Hypothesis: AWS derives the id from the detector's own metric identity (namespace / metric name / stat / dimensions), which is why the pattern admits '/', ':', '%', '(' and ')' — characters a UUID never produces.
Emulator: DescribeAnomalyDetectors returns AnomalyDetectorId = a random dashed UUIDv4 (the replay observed e.g. a value of the form xxxxxxxx-xxxx-4xxx-xxxx-xxxxxxxxxxxx at $.AnomalyDetectors[0].AnomalyDetectorId), diverging from the recorded identifier shape. Status is 200 and every other member of the AnomalyDetector structure matches.
Why: a client that stores the id from one call and feeds it back as AnomalyDetectorIds, or that keys its own bookkeeping on the detector id, cannot rely on the value: it carries none of the metric identity AWS encodes in it, and anything that parses or validates the id against AWS's documented shape rejects it. Code written against the emulator and run on AWS (or the reverse) resolves a different detector or none.
Fix: the anomaly-detector state for CloudWatch — the id minted when a detector is created and stored alongside it — plus the DescribeAnomalyDetectors handler that projects it into AnomalyDetector$AnomalyDetectorId. The id must be derived deterministically from the detector's identity so the same detector always reports the same id, and must be shaped the way AWS shapes it rather than a random UUID.
Traces: cwa-range-operator-threshold-metric-id#task#7 (representative), cwp-delete-anomaly-detector-describe-empty#task#2.

Cause 2 of 3: PutAnomalyDetector's returned AnomalyDetectorId has the same wrong shape, from the write path.
AWS: recorded behavior only. Smithy: PutAnomalyDetector output member AnomalyDetectorId -> AnomalyDetectorId (@length min 1 max 128, @pattern ^[A-Za-z0-9_./:%()+-]+$); errors InvalidParameterCombinationException, InvalidParameterValueException, LimitExceededException, MissingRequiredParameterException, InternalServiceFault. The recorded 200 response returns the identifier of the detector just created — the same identifier a following DescribeAnomalyDetectors reports for it — in the recorded shape (asserted structurally, masked as '<shaped-not-asserted>').
Emulator: PutAnomalyDetector answers 200 with $.AnomalyDetectorId set to a random dashed UUIDv4, i.e. the same non-AWS shape as Cause 1 but produced on the create path.
Why: the create response is where a client first learns the detector's handle. Minting a fresh random id there means the value a client captures from PutAnomalyDetector is not AWS-shaped, and (because it is generated rather than derived) a second PutAnomalyDetector for the same metric/stat, which AWS treats as an update of the existing detector, can hand back a different handle than the first — so delete/describe flows built on the captured id break.
Fix: PutAnomalyDetector's handler and the anomaly-detector state it writes — mint the id once, derived from the detector's identity, and return that same stored id from both the create and the describe path (shared with Cause 1).
Traces: cwp-delete-anomaly-detector-describe-empty#task#1.

Cause 3 of 3: ListDashboards reports a DashboardEntry.Size that is not the byte length of the stored dashboard body.
AWS: Smithy: DashboardEntry$Size -> Size (long), documented "The size of the dashboard, in bytes"; ListDashboards errors InvalidParameterValueException, InternalServiceFault. So Size is the length in bytes of the dashboard's body exactly as it was supplied to PutDashboard and exactly as GetDashboard returns it — a value fully determined by the request that stored the dashboard, not a per-run quantity. In the recording the dashboard stored in that step reports Size 323.
Emulator: the same dashboard reports $.DashboardEntries[0].Size = 130 — roughly 40% of the correct length — while DashboardName, DashboardArn and LastModified match. Hypothesis: the emulator measures a re-serialized/compacted form of the body (insignificant JSON whitespace and indentation dropped) rather than the bytes it was given, which is exactly the kind of shortfall a minified re-encode produces.
Why: Size is how a client checks a dashboard against CloudWatch's dashboard-body size limit and how tooling reports/diffs dashboard growth. An under-reported size lets a client believe it has headroom it does not have on AWS, and any assertion that Size equals len(body) — the invariant AWS's own docs state — fails against the emulator.
Fix: the dashboard state for CloudWatch — record the byte length of the dashboard body as received by PutDashboard and have the ListDashboards handler/serializer project that stored length into DashboardEntry$Size, instead of measuring a re-encoded body.
Traces: monitoring-dashboard-tags-and-not-found-boundary#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (154 fixtures, 882 steps, 842 passed, score 95.5%, emulator_up=true, bootstrap_signal=false). The three clusters below are the only ones with an empty `stub_path` AND an empty `owned_by`; the other 12 are already owned.

Cause 1 — cluster service=monitoring|DescribeAnomalyDetectors|status=200->200|keys=$.AnomalyDetectors[0].AnomalyDetectorId, 2 steps affected:
  expected status 200, actual status 200
  $.AnomalyDetectors[0].AnomalyDetectorId: value_mismatch (expected '<shaped-not-asserted>', got 'be84779e-80bc-4d25-b72d-c2193e72c54d')
  affected: cwa-range-operator-threshold-metric-id#task#7, cwp-delete-anomaly-detector-describe-empty#task#2
  (the concrete UUID is this run's generated value and is not itself the requirement; the requirement is that the identifier be AWS-shaped and stable for the detector.)

Cause 2 — cluster service=monitoring|PutAnomalyDetector|status=200->200|keys=$.AnomalyDetectorId, 1 step affected:
  expected status 200, actual status 200
  $.AnomalyDetectorId: value_mismatch (expected '<shaped-not-asserted>', got 'be2cfc74-c309-449c-9ebf-c4c5fb0be3f5')
  affected: cwp-delete-anomaly-detector-describe-empty#task#1
  Note the two UUIDs above come from the same emulator run: nothing ties the create-path id to the describe-path id.

Cause 3 — cluster service=monitoring|ListDashboards|status=200->200|keys=$.DashboardEntries[0].Size, 1 step affected:
  expected status 200, actual status 200
  $.DashboardEntries[0].Size: value_mismatch (expected 323, got 130)
  affected: monitoring-dashboard-tags-and-not-found-boundary#task#2
  Expected = byte length of the dashboard body that step stored; 323 is that step's length, not a constant.

Model evidence (services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json): AnomalyDetector$AnomalyDetectorId and PutAnomalyDetectorOutput$AnomalyDetectorId both target AnomalyDetectorId with @length min 1 max 128 and @pattern ^[A-Za-z0-9_./:%()+-]+$ and document no concrete format; DescribeAnomalyDetectorsInput$AnomalyDetectorIds (@length max 50) filters on that same id, so it is an addressing handle. DashboardEntry$Size is a long documented as "The size of the dashboard, in bytes".

## Steps to Reproduce
Boot the emulator from this checkout and replay the corpus (replay_wire_corpus over trace set simparity-wire-aws-v1); all three steps below are 200 OK with a diverging field value.

Cause 1 — fixture cwa-range-operator-threshold-metric-id, step task#7:
  1. PutAnomalyDetector for a single-metric detector (namespace + metric name + stat).
  2. Call DescribeAnomalyDetectors scoped to that namespace/metric.
  3. Read $.AnomalyDetectors[0].AnomalyDetectorId: the emulator returns a random dashed UUIDv4 instead of an AWS-shaped detector id. Same on cwp-delete-anomaly-detector-describe-empty#task#2.

Cause 2 — fixture cwp-delete-anomaly-detector-describe-empty, step task#1:
  1. Call PutAnomalyDetector for a single-metric detector.
  2. Read $.AnomalyDetectorId in the 200 response: a random dashed UUIDv4. Repeat the same PutAnomalyDetector and compare: the handle returned on the create path is not derived from the detector, and does not agree with what DescribeAnomalyDetectors reports for it.

Cause 3 — fixture monitoring-dashboard-tags-and-not-found-boundary, step task#2:
  1. PutDashboard with a dashboard body as formatted in the request (whitespace included).
  2. Call ListDashboards.
  3. Compare $.DashboardEntries[0].Size with the byte length of the body sent in step 1 (and with what GetDashboard returns): the emulator reports a smaller number (130 against an expected 323 in this fixture), consistent with measuring a compacted re-encode of the body.
