Issue-Source: trace-sweep-divergence
Issue-Trace: xray-create-group-tag-count-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: xray-create-group-tag-count-bounds xray-create-group-tag-key-length xray-delete-group-arn-length-bounds xray-get-group-name-length-bound xray-create-sampling-rule-host-length xray-create-sampling-rule-name-length-bounds xray-sampling-rule-record-timestamps-epoch-seconds xray-update-sampling-rule-attributes-count-bound xray-update-sampling-rule-name-length-bounds xray-get-sampling-targets-borrow-count-bounds xray-trace-graph-of-two-linked-services
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|CreateGroup|2xx->2xx|$.Group.GroupARN
Issue-Key: xray|GetGroup|2xx->2xx|$.Group.GroupARN
Issue-Key: xray|CreateSamplingRule|2xx->2xx|$.SamplingRuleRecord.CreatedAt
Issue-Key: xray|CreateSamplingRule|2xx->2xx|$.SamplingRuleRecord.ModifiedAt
Issue-Key: xray|DeleteSamplingRule|2xx->2xx|$.SamplingRuleRecord.CreatedAt
Issue-Key: xray|DeleteSamplingRule|2xx->2xx|$.SamplingRuleRecord.ModifiedAt
Issue-Key: xray|UpdateSamplingRule|2xx->2xx|$.SamplingRuleRecord.CreatedAt
Issue-Key: xray|UpdateSamplingRule|2xx->2xx|$.SamplingRuleRecord.ModifiedAt
Issue-Key: xray|GetSamplingRules|2xx->2xx|$.SamplingRuleRecords[*]
Issue-Key: xray|GetSamplingTargets|2xx->2xx|$.LastRuleModification
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.NextToken
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-025"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-026"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-027"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-028"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-029"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-030"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-031"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-032"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-033"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-034"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-035"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-036"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-037"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-038"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-039"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-040"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-041"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-042"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-043"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-044"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-045"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-046"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-047"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-048"]
Issue-Key: xray|ListTagsForResource|2xx->2xx|$.Tags[Key="team-049"]
Issue-Key: xray|GetTraceGraph|2xx->2xx|$.Services[*]
Issue-Related: 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md
Issue-Commit: d7ac3e4c8490310c3a783e922a3a987df411b0f7

# X-Ray success-response serialization drops and fabricates fields across groups, sampling records and trace graphs

> _Note: this issue was identified against the code base at commit `d7ac3e4c8490310c3a783e922a3a987df411b0f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
FIVE distinct root causes in the 2xx response serialization of services/service-com-amazonaws-xray-awsxray, from wire fixture replay of simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false). Every status matches (200 vs 200); the bodies diverge. None of the nine clusters bundled here carries a stub_path or an owned_by in the replay report. The open issue 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md owns the `$.Group.InsightsConfiguration` omission (its Cause 1) and the *Default* group's ARN form (its Cause 2); the InsightsConfiguration diff that rides along in the Cause 1 steps below is that issue's, while the user-group ARN id format here is NOT covered by it. A fixer must close all FIVE causes below before submitting.

Cause 1 of 5: a user-created group's ARN id segment has the wrong form.
AWS: a group ARN is arn:aws:xray:<region>:<account>:group/<GroupName>/<id>, where the trailing id is a 52-character upper-case alphanumeric (base32-style) token — the recordings show e.g. a 52-char id for both CreateGroup and the GetGroup read-back of the same group. The id VALUE is generated per group and is not a requirement; its FORM (length and character class) is, because callers store, compare and pattern-match these ARNs. Smithy: Group.GroupARN -> String, documented as "the ARN of the group generated based on the GroupName"; GroupARN @length 1..400. The id form is recorded behavior.
Emulator: emits a 12-character lower-case hex id instead (e.g. '.../3d36c2fd843e', '.../d59550572958'), on CreateGroup and on the GetGroup that reads the same group back.
Why: anything validating or round-tripping a group ARN against AWS's shape — IAM resource patterns, ARN parsers with length checks, fixtures asserting the id's charset — rejects the emulator's ARN, and the ARN is the identifier TagResource/GetGroup take.
Fix: the group-ARN construction in the X-Ray group state (the id generator shared by CreateGroup/GetGroup/GetGroups serialization) must produce AWS's 52-char upper-case alphanumeric id.
Traces: xray-create-group-tag-count-bounds#task#1 (CreateGroup; cluster also covers xray-create-group-tag-key-length#task#1 and xray-delete-group-arn-length-bounds#setup#1), xray-get-group-name-length-bound#task#2 (GetGroup).

Cause 2 of 5: SamplingRuleRecord timestamps are emitted with sub-second precision instead of whole epoch seconds.
AWS: CreatedAt/ModifiedAt of a SamplingRuleRecord are epoch-second timestamps — whole seconds, no fractional component — on every operation that returns a record. Smithy: SamplingRuleRecord.CreatedAt/ModifiedAt -> Timestamp (awsJson1_1 epoch-seconds default); the corpus asserts the SHAPE of these values, not a recorded instant.
Emulator: emits a float with sub-second precision (e.g. 1796833077.9684832) and so fails the shape assertion on CreateSamplingRule, DeleteSamplingRule, UpdateSamplingRule and GetSamplingRules alike. On GetSamplingRules the whole SamplingRuleRecords[0] entry is reported as mismatched for this reason — the nested SamplingRule members all match.
Why: clients and SDK deserializers that treat the field as an integer epoch (or that compare/serialize it back) see a value AWS never produces, and any consumer round-tripping the record changes its timestamps.
Fix: the SamplingRuleRecord serializer (the timestamp conversion shared by the sampling-rule handlers) must truncate to whole epoch seconds.
Traces: xray-create-sampling-rule-host-length#task#1 (CreateSamplingRule; cluster also covers xray-create-sampling-rule-name-length-bounds#task#1, xray-sampling-rule-record-timestamps-epoch-seconds#task#1), xray-create-sampling-rule-host-length#task#4 (DeleteSamplingRule; cluster also covers xray-create-sampling-rule-name-length-bounds#task#4, xray-sampling-rule-record-timestamps-epoch-seconds#task#5), xray-sampling-rule-record-timestamps-epoch-seconds#task#3 (UpdateSamplingRule; cluster also covers xray-update-sampling-rule-attributes-count-bound#task#2 and #task#4, xray-update-sampling-rule-name-length-bounds#task#2 and #task#5), xray-sampling-rule-record-timestamps-epoch-seconds#task#2 (GetSamplingRules; cluster also covers #task#4).

Cause 3 of 5: GetSamplingTargets reports the current wall clock as LastRuleModification where AWS reports the epoch origin.
AWS: for this call the recording returns LastRuleModification 0 (the epoch origin, a whole-second value), not the time of the request. Smithy: GetSamplingTargets output LastRuleModification -> Timestamp; the value is recorded behavior only. Hypothesis: AWS reports the last modification time of the rule set the submitted statistics resolve against, and reports 0 when none resolves (the same call's statistics documents went unprocessed).
Emulator: returns the request-time wall clock with sub-second precision (e.g. 1796833038.149549) — both a different rule and the fractional-second defect of Cause 2.
Why: the X-Ray SDK's sampling poller compares LastRuleModification against the time it last fetched rules to decide whether to re-fetch; an always-"now" value makes it believe the rule set changed on every poll and re-fetch continuously, and a fractional epoch is a value AWS never sends.
Fix: the GetSamplingTargets handler — derive LastRuleModification from the sampling-rule state's last-modified bookkeeping (epoch 0 when there is nothing to report) instead of the current time.
Traces: xray-get-sampling-targets-borrow-count-bounds#task#2.

Cause 4 of 5: ListTagsForResource paginates at 25 tags and truncates the tag set.
AWS: the tags of a resource are returned in ONE page for a resource at the 50-user-tag ceiling — all 50 Tag entries with NextToken absent/null. Smithy: ListTagsForResource -> {Tags: TagList @length 0..200, NextToken}, @paginated(inputToken: NextToken, outputToken: NextToken, items: Tags).
Emulator: returns only the first 25 tags and sets NextToken to a tag key ('team-025'), so entries team-025..team-049 are missing from the response and a continuation token is invented where AWS signals end-of-list.
Why: a caller that does not page (correctly, because AWS returns none) silently sees half the tags — tag-driven authorization, cost allocation and reconciliation logic then act on an incomplete set; a caller that does page gets a token whose format is a tag key rather than an opaque continuation.
Fix: the ListTagsForResource handler's page-size/pagination logic — serve the resource's whole tag set up to the modeled bound and omit NextToken when the listing is complete.
Traces: xray-create-group-tag-count-bounds#task#2.

Cause 5 of 5: GetTraceGraph's Service/Edge entries omit ResponseTimeHistogram and fabricate Root/StartTime/EndTime.
AWS: each Service in a trace graph carries ResponseTimeHistogram alongside DurationHistogram, and each Edge carries its own ResponseTimeHistogram plus Aliases; Root is true only on the root service and is left unset (null) on non-root services; StartTime/EndTime are not populated for a trace graph (the recording has them null on every Service), as are AccountId, Type, Region, HostedIn and KeyAttributes. Smithy: Service -> {ReferenceId, Name, Names, Root (NullableBoolean), AccountId, Type, State, StartTime, EndTime, Edges, SummaryStatistics, DurationHistogram, ResponseTimeHistogram}; Edge -> {ReferenceId, StartTime, EndTime, SummaryStatistics, ResponseTimeHistogram, Aliases, EdgeType, ReceivedEventAgeHistogram}; which members GetTraceGraph populates is recorded behavior.
Emulator: each Service omits ResponseTimeHistogram entirely, sets Root to false instead of leaving it unset on a non-root service, and fills StartTime/EndTime with segment epoch seconds; each Edge likewise omits ResponseTimeHistogram and Aliases. SummaryStatistics, DurationHistogram, ReferenceId, Name/Names and State match.
Why: service-map and latency tooling reads ResponseTimeHistogram to render per-service and per-edge latency distributions — absent, the graph has no latency data at all; and `Root: false` vs unset flips "not the root" into an asserted negative, which breaks root-detection that tests for the member's presence.
Fix: the GetTraceGraph serializer (its Service/Edge projection over the trace store) — populate the response-time histograms, emit Root only for the root service, and stop populating the trace-graph Service start/end times.
Traces: xray-trace-graph-of-two-linked-services#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (score 78.7%, 207/263 passed, 52 mismatched; emulator_up true, bootstrap_signal false). All nine clusters are status 200 vs 200.
Cause 1 — xray-create-group-tag-count-bounds#task#1 CreateGroup: `$.Group.GroupARN: value_mismatch (expected 'arn:aws:xray:us-west-2:000000000000:group/<name>/UV4P2ORP4YDEUVOIC4M2DVM6CNABZ652TWAALZMCSMWVF7I6VXEA' (52 upper-case alphanumerics), got 'arn:aws:xray:us-west-2:000000000000:group/<name>/3d36c2fd843e' (12 lower-case hex))`; same diff on xray-get-group-name-length-bound#task#2 GetGroup (expected a 52-char id, got 'd59550572958'). (The `$.Group.InsightsConfiguration: missing` line in the same detail belongs to open issue 20261022T142349Z.)
Cause 2 — xray-create-sampling-rule-host-length#task#1 CreateSamplingRule: `$.SamplingRuleRecord.CreatedAt: value_mismatch (expected <shaped-not-asserted>, got 1796833077.9684832)`; `$.SamplingRuleRecord.ModifiedAt: same`. Identical diff on DeleteSamplingRule (xray-create-sampling-rule-host-length#task#4), UpdateSamplingRule (xray-sampling-rule-record-timestamps-epoch-seconds#task#3, got CreatedAt 1796833040.526915 / ModifiedAt 1796833040.548984) and GetSamplingRules (xray-sampling-rule-record-timestamps-epoch-seconds#task#2, `$.SamplingRuleRecords[0]` reported missing because of CreatedAt/ModifiedAt 1796833040.526915 while the nested SamplingRule matched).
Cause 3 — xray-get-sampling-targets-borrow-count-bounds#task#2 GetSamplingTargets: `$.LastRuleModification: value_mismatch (expected 0.0, got 1796833038.149549)`.
Cause 4 — xray-create-group-tag-count-bounds#task#2 ListTagsForResource: `$.NextToken: type_mismatch (expected None, got 'team-025')` plus `$.Tags[Key="team-025"] ... $.Tags[Key="team-049"]: missing` — 25 of the 50 expected Tag entries absent.
Cause 5 — xray-trace-graph-of-two-linked-services#task#2 GetTraceGraph: `$.Services[0]: missing` — expected ResponseTimeHistogram [{Count:1, Value:2.0}], Root None, StartTime None, EndTime None (plus AccountId/Type/Region/HostedIn/KeyAttributes None); got no ResponseTimeHistogram, Root false, StartTime 1796833006, EndTime 1796833008. `$.Services[1]`/`$.Services[2]` diverge the same way, and Services[1].Edges[0] expected ResponseTimeHistogram [{Count:1, Value:2.0}] and Aliases [] which the emulator omits.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus() against simparity-wire-aws-v1 (emulator_up true, bootstrap_signal false).
2. Cause 1: CreateGroup(GroupName=<n>, FilterExpression=...) and then GetGroup for the same group; inspect the id segment after the group name in Group.GroupARN — expect a 52-char upper-case alphanumeric id, observe a 12-char lower-case hex id. Fixtures xray-create-group-tag-count-bounds#task#1 and xray-get-group-name-length-bound#task#2.
3. Cause 2: CreateSamplingRule, then GetSamplingRules, UpdateSamplingRule and DeleteSamplingRule for that rule; inspect SamplingRuleRecord.CreatedAt/ModifiedAt — expect whole epoch seconds, observe sub-second floats. Fixtures xray-create-sampling-rule-host-length#task#1 and #task#4, xray-sampling-rule-record-timestamps-epoch-seconds#task#2 and #task#3.
4. Cause 3: GetSamplingTargets(SamplingStatisticsDocuments=[...]) and read LastRuleModification — expect 0 when nothing resolves, observe the request-time wall clock with fractional seconds. Fixture xray-get-sampling-targets-borrow-count-bounds#task#2.
5. Cause 4: CreateGroup with 50 tags, then ListTagsForResource(ResourceARN=<that group>) with no NextToken — expect all 50 Tags and no NextToken, observe 25 Tags and NextToken 'team-025'. Fixture xray-create-group-tag-count-bounds#task#2.
6. Cause 5: PutTraceSegments for a two-service trace, then GetTraceGraph(TraceIds=[that trace]) — expect ResponseTimeHistogram on each Service and Edge, Root unset on non-root services and no Service StartTime/EndTime; observe the histograms absent, Root false and the times populated. Fixture xray-trace-graph-of-two-linked-services#task#2.
7. Re-replay the fixture/step in Issue-Trace/Issue-Step plus every fixture#step in Issue-Trace-Ids to confirm all five causes are closed.
