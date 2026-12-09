Issue-Source: trace-sweep-divergence
Issue-Trace: aggregate-pack-compliance-summary-unknown-next-token
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aggregate-pack-compliance-summary-unknown-next-token config-compliance-by-config-rule-invalid-next-token config-pending-aggregation-request-delete-unsupported-region config-remediation-concurrency-percentage-range config-pending-aggregation-requests-paging-input-refusals config-conformance-pack-compliance-filter-insufficient-data-refused aggregate-pack-compliance-summary-input-validation config-compliance-summary-resource-type-names config-process-check-external-evaluation-and-result-deletion config-delivery-channel-put-status-and-delete
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|GetAggregateConformancePackComplianceSummary|4xx->2xx|$.__type
Issue-Key: config|GetAggregateConformancePackComplianceSummary|4xx->2xx|$.message
Issue-Key: config|GetAggregateConformancePackComplianceSummary|4xx->2xx|status
Issue-Key: config|DescribeComplianceByConfigRule|4xx->2xx|$.__type
Issue-Key: config|DescribeComplianceByConfigRule|4xx->2xx|$.message
Issue-Key: config|DescribeComplianceByConfigRule|4xx->2xx|status
Issue-Key: config|DeletePendingAggregationRequest|4xx->2xx|$
Issue-Key: config|DeletePendingAggregationRequest|4xx->2xx|status
Issue-Key: config|PutRemediationConfigurations|4xx->2xx|$.__type
Issue-Key: config|PutRemediationConfigurations|4xx->2xx|$.message
Issue-Key: config|PutRemediationConfigurations|4xx->2xx|status
Issue-Key: config|DescribePendingAggregationRequests|4xx->4xx|$.Message
Issue-Key: config|DescribePendingAggregationRequests|4xx->4xx|$.__type
Issue-Key: config|DescribeConformancePackCompliance|4xx->4xx|$.__type
Issue-Key: config|DescribeConformancePackCompliance|4xx->4xx|$.message
Issue-Key: config|GetAggregateConformancePackComplianceSummary|2xx->2xx|$.AggregateConformancePackComplianceSummaries[*]
Issue-Key: config|DescribeConformancePackCompliance|2xx->2xx|$.ConformancePackRuleComplianceList[*].Controls
Issue-Key: config|DescribeDeliveryChannels|2xx->2xx|$.DeliveryChannels[*].configSnapshotDeliveryProperties
Issue-Key: config|DescribeDeliveryChannels|2xx->2xx|$.DeliveryChannels[*].s3BucketName
Issue-Key: config|DescribeDeliveryChannels|2xx->2xx|$.DeliveryChannels[*].s3KeyPrefix
Issue-Related: 20261209T115207Z-config-9-causes-timestamp-members-are-serialized-with.md
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# config: 10 causes — refusals AWS raises are answered 200 or with the wrong error, and compliance/delivery-channel reads serve wrong content

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAggregateConformancePackComplianceSummary

## Description
Ten net-new causes. Causes 1-6: a request AWS Config refuses is either served 200 with a success body or refused under the wrong error identity, so the client never sees the failure AWS signals. Causes 7-10: a 200 read serves content AWS does not serve — an extra group, a missing requested entry, an omitted modelled list, or stale/overwritten delivery-channel fields.

Cause 1 of 10: GetAggregateConformancePackComplianceSummary accepts an invalid NextToken.
  AWS: the operation models InvalidNextTokenException (client error, HTTP 400); an opaque token the service never issued is refused with __type 'InvalidNextTokenException' and message 'The nextToken provided is invalid' (fixed text, no variable part).
  Emulator: answers HTTP 200 with a summary body and no __type/message at all.
  Why: a paginating client that replays a stale or corrupted token gets a plausible-looking first page instead of the refusal, so it silently re-reads page one forever rather than failing.
  Fix: NextToken validation in GetAggregateConformancePackComplianceSummary's handler (the token must be checked against the issued-token ledger before the summary is built).
  Traces: aggregate-pack-compliance-summary-unknown-next-token#task#3.

Cause 2 of 10: DescribeComplianceByConfigRule accepts an invalid NextToken.
  AWS: models InvalidNextTokenException (400); refuses with __type 'InvalidNextTokenException', message 'The nextToken provided is invalid'.
  Emulator: HTTP 200 with a body and no error members.
  Why: as cause 1, on the rule-compliance pagination path.
  Fix: NextToken validation in DescribeComplianceByConfigRule's handler.
  Traces: config-compliance-by-config-rule-invalid-next-token#task#1.

Cause 3 of 10: DeletePendingAggregationRequest accepts an unsupported region.
  AWS: Smithy DeletePendingAggregationRequest input RequesterAccountId (@required, pattern ^\\d{12}$) and RequesterAwsRegion (@required, @length 1..64); the only modelled error is InvalidParameterValueException (400). A region string that is not an aggregation-capable AWS region is refused with __type 'InvalidParameterValueException' and message "Your request contains unsupported region '<region>'. Specify a region where AWS Config aggregation is supported." — fixed text with the rejected region taken verbatim from the request's RequesterAwsRegion.
  Emulator: HTTP 200 with an empty body (`{}`), i.e. the delete is reported as done.
  Why: a caller cleaning up a mistyped region believes the pending request was deleted; the real one stays pending and no error surfaces.
  Fix: input validation in DeletePendingAggregationRequest's handler (region must be checked against the supported-region set before the state mutation).
  Traces: config-pending-aggregation-request-delete-unsupported-region#task#1.

Cause 4 of 10: PutRemediationConfigurations accepts a configuration for a nonexistent rule and with missing document parameters.
  AWS: refuses with HTTP 400, __type 'InvalidParameterValueException' and a message that concatenates both findings — 'RemediationConfiguration(s) for AWS Config Rule(s) <ruleNames> are missing required document parameters. Specify all required document parameters and try again. No AWS Config rule found with name <ruleName>. Specify an appropriate AWS Config rule for RemediationConfiguration and try again.' The two sentences are fixed text; the rule names come from the request's RemediationConfigurations[].ConfigRuleName.
  Emulator: HTTP 200 with no __type/message, i.e. the remediation configuration is stored against a rule that does not exist.
  Why: a client gets a remediation configuration that can never execute and no signal that its rule name or its SSM document parameters were wrong.
  Fix: PutRemediationConfigurations' validation (rule existence + required-document-parameter check) before the configuration is written to state.
  Traces: config-remediation-concurrency-percentage-range#task#1 (cluster also covers #task#3).

Cause 5 of 10: DescribePendingAggregationRequests refuses a non-numeric Limit under the wrong error identity.
  AWS: a request whose Limit JSON member carries a string where the model declares an integer fails protocol deserialization, not input validation: __type 'SerializationException' with Message 'STRING_VALUE can not be converted to an Integer' (fixed text; 'STRING_VALUE' is the rejected literal from the request).
  Emulator: HTTP 400 but __type 'ValidationException' and Message 'expected number, got string' — the emulator's own wording.
  Why: a client that branches on the error code (retry/no-retry, bug-report vs input-fix) classifies a wire-serialization fault as a constraint violation, and the message tells it nothing about which value failed.
  Fix: the awsJson1_1 request deserializer for this service — a type-coercion failure must raise SerializationException with AWS's text instead of falling through to the shape validator.
  Traces: config-pending-aggregation-requests-paging-input-refusals#task#3.

Cause 6 of 10: DescribeConformancePackCompliance judges the conformance-pack existence before the unsupported filter value.
  AWS: Smithy ConformancePackComplianceFilters$ComplianceType doc — 'The allowed values are COMPLIANT and NON_COMPLIANT. INSUFFICIENT_DATA is not supported.' The operation models both InvalidParameterValueException and NoSuchConformancePackException (both 400), and the recording shows the filter check runs FIRST: __type 'InvalidParameterValueException', message 'InsufficientData is not a supported ComplianceType in the filters' (fixed text; the rejected value name is from the request's Filters.ComplianceType).
  Emulator: HTTP 400 but __type 'NoSuchConformancePackException' and message 'No such conformance pack exists. Conformance Pack(s): <name>'.
  Why: the client is told the pack is missing when the pack name was fine and the filter was wrong, so it retries creating the pack instead of fixing the filter.
  Fix: error precedence in DescribeConformancePackCompliance's validation — filter-value validation must precede resource lookup.
  Traces: config-conformance-pack-compliance-filter-insufficient-data-refused#task#2.

Cause 7 of 10: GetAggregateConformancePackComplianceSummary returns a group summary where AWS returns none.
  AWS: with no conformance packs matching, AggregateConformancePackComplianceSummaries is served empty — the recording asserts no element at index 0.
  Emulator: serves one extra element, a GroupName equal to the account id with zero Compliant/NonCompliantConformancePackCount.
  Why: a client aggregating per-group counts sees a phantom group with zero packs and reports an account as 'in scope, zero packs' when AWS reports it as not in scope at all.
  Fix: the grouping/filtering step of GetAggregateConformancePackComplianceSummary's handler (a group with no matching packs must not be synthesized).
  Traces: aggregate-pack-compliance-summary-input-validation#task#2.

Cause 8 of 10: GetComplianceSummaryByResourceType drops a requested resource type that has no resources.
  AWS: for every type named in the request's ResourceTypes, a ComplianceSummariesByResourceType entry is returned, with zero-valued CompliantResourceCount/NonCompliantResourceCount capped counts when nothing of that type is tracked — the recording shows an entry for an unused type.
  Emulator: omits the entry entirely (index 1 missing), returning only types it holds state for.
  Why: a client that asked about N types and indexes the answer by position or expects N entries silently loses a type, and cannot distinguish 'zero resources' from 'not reported'.
  Fix: the summary assembly in GetComplianceSummaryByResourceType — emit a zero-count summary for each requested type.
  Traces: config-compliance-summary-resource-type-names#task#2 (this cluster also carries the microsecond-timestamp fault filed in the timestamp-serialization bundle).

Cause 9 of 10: DescribeConformancePackCompliance omits the modelled Controls list.
  AWS: Smithy ConformancePackRuleCompliance$Controls -> ControlsList, @length min 0 max 20; AWS serves it as an empty list `[]` when the rule maps to no controls.
  Emulator: the member is absent from the entry (null).
  Why: a client that iterates response.ConformancePackRuleComplianceList[i].Controls without a null guard faults, where against AWS it iterates zero times — an empty list and an absent member are not the same value.
  Fix: the serializer for ConformancePackRuleCompliance (emit the empty list rather than omitting the member).
  Traces: config-process-check-external-evaluation-and-result-deletion#task#5.

Cause 10 of 10: DescribeDeliveryChannels serves the rejected channel instead of the stored one.
  AWS: PutDeliveryChannel for a nonexistent bucket is refused (NoSuchBucketException), so the previously stored channel survives and DescribeDeliveryChannels still returns it with its s3BucketName, its s3KeyPrefix and its configSnapshotDeliveryProperties.deliveryFrequency intact.
  Emulator: returns the channel from the refused put — s3BucketName is the absent-bucket name, and s3KeyPrefix and configSnapshotDeliveryProperties are missing (null) — so an invalid put destroyed valid state.
  Why: a failed configuration change silently replaces a working delivery channel, and the snapshot delivery frequency and key prefix a caller relies on vanish.
  Fix: PutDeliveryChannel must validate before mutating state (the related open issue 20261022T170950Z-config-error-paths-unenforced-delivery-channel-validation-and.md owns the missing refusal on the put step itself; this cause is the read-path state corruption it leaves behind and must be confirmed separately on DescribeDeliveryChannels).
  Traces: config-delivery-channel-put-status-and-delete#task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.5%; 55 mismatched steps). Expected vs actual per cause:
1. GetAggregateConformancePackComplianceSummary: status expected 400 got 200; $.__type expected 'InvalidNextTokenException' got None; $.message expected 'The nextToken provided is invalid' got None.
2. DescribeComplianceByConfigRule: status expected 400 got 200; $.__type expected 'InvalidNextTokenException' got None; $.message expected 'The nextToken provided is invalid' got None.
3. DeletePendingAggregationRequest: status expected 400 got 200; body expected {'__type':'InvalidParameterValueException','message':"Your request contains unsupported region 'nowhere'. Specify a region where AWS Config aggregation is supported."}, got {}.
4. PutRemediationConfigurations: status expected 400 got 200; expected __type 'InvalidParameterValueException' and message 'RemediationConfiguration(s) for AWS Config Rule(s) <rule> are missing required document parameters. Specify all required document parameters and try again. No AWS Config rule found with name <rule>. Specify an appropriate AWS Config rule for RemediationConfiguration and try again.'; got neither (2 steps affected).
5. DescribePendingAggregationRequests 400->400: $.__type expected 'SerializationException' got 'ValidationException'; $.Message expected 'STRING_VALUE can not be converted to an Integer' got 'expected number, got string'.
6. DescribeConformancePackCompliance 400->400: $.__type expected 'InvalidParameterValueException' got 'NoSuchConformancePackException'; $.message expected 'InsufficientData is not a supported ComplianceType in the filters' got 'No such conformance pack exists. Conformance Pack(s): <packName>'.
7. GetAggregateConformancePackComplianceSummary 200->200: $.AggregateConformancePackComplianceSummaries[0] extra — expected None, got {'ComplianceSummary':{'CompliantConformancePackCount':0,'NonCompliantConformancePackCount':0},'GroupName':'<accountId>'}.
8. GetComplianceSummaryByResourceType 200->200: $.ComplianceSummariesByResourceType[1] expected {'ResourceType':'AWS::Example::Widget','ComplianceSummary':{...zero counts...}}, got None.
9. DescribeConformancePackCompliance 200->200: $.ConformancePackRuleComplianceList[0].Controls expected [], got None.
10. DescribeDeliveryChannels 200->200: $.DeliveryChannels[0].s3BucketName expected the stored bucket, got the absent-bucket name from the refused put; .s3KeyPrefix expected 'snapshots' got None; .configSnapshotDeliveryProperties expected {'deliveryFrequency':'TwentyFour_Hours'} got None.

Model evidence (smithy_query): ListStoredQueries/GetConformancePackComplianceSummary/DescribeConformancePackCompliance model InvalidNextTokenException 400; DeletePendingAggregationRequest models only InvalidParameterValueException 400 with RequesterAwsRegion @required @length 1..64; ConformancePackComplianceFilters$ComplianceType doc 'The allowed values are COMPLIANT and NON_COMPLIANT. INSUFFICIENT_DATA is not supported.'; ConformancePackRuleCompliance$Controls -> ControlsList @length 0..20.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GetAggregateConformancePackComplianceSummary with a NextToken the service never issued (aggregate-pack-compliance-summary-unknown-next-token#task#3) — expect 400 InvalidNextTokenException.
3. Cause 2: same with DescribeComplianceByConfigRule (config-compliance-by-config-rule-invalid-next-token#task#1).
4. Cause 3: DeletePendingAggregationRequest with RequesterAwsRegion='nowhere' (config-pending-aggregation-request-delete-unsupported-region#task#1).
5. Cause 4: PutRemediationConfigurations naming a rule that does not exist and omitting required document parameters (config-remediation-concurrency-percentage-range#task#1).
6. Cause 5: DescribePendingAggregationRequests with Limit sent as a JSON string (config-pending-aggregation-requests-paging-input-refusals#task#3).
7. Cause 6: DescribeConformancePackCompliance with Filters.ComplianceType=INSUFFICIENT_DATA on an absent pack (config-conformance-pack-compliance-filter-insufficient-data-refused#task#2) — expect the filter refusal, not the pack refusal.
8. Cause 7: GetAggregateConformancePackComplianceSummary with no matching packs (aggregate-pack-compliance-summary-input-validation#task#2).
9. Cause 8: GetComplianceSummaryByResourceType with ResourceTypes naming an unused type (config-compliance-summary-resource-type-names#task#2).
10. Cause 9: DescribeConformancePackCompliance on a pack whose rule maps to no controls (config-process-check-external-evaluation-and-result-deletion#task#5).
11. Cause 10: PutDeliveryChannel a valid channel, then PutDeliveryChannel naming an absent bucket, then DescribeDeliveryChannels (config-delivery-channel-put-status-and-delete#task#10).
