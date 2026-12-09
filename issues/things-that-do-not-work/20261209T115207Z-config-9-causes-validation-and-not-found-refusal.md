Issue-Source: trace-sweep-divergence
Issue-Trace: config-aggregate-compliance-rule-name-filter-length-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-aggregate-compliance-rule-name-filter-length-bound config-compliance-by-evaluation-id-length-bound config-conformance-pack-evaluation-details-resource-ids-need-type config-conformance-pack-summary-name-count-bound config-process-check-external-evaluation-and-result-deletion config-put-evaluations-test-mode list-stored-queries-invalid-next-token stored-query-tag-count-bound
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeAggregateComplianceByConfigRules|4xx->4xx|$.message
Issue-Key: config|GetComplianceDetailsByResource|4xx->4xx|$.message
Issue-Key: config|GetConformancePackComplianceDetails|4xx->4xx|$.message
Issue-Key: config|GetConformancePackComplianceSummary|4xx->4xx|$.message
Issue-Key: config|PutExternalEvaluation|4xx->4xx|$.message
Issue-Key: config|DeleteEvaluationResults|4xx->4xx|$.Message
Issue-Key: config|PutEvaluations|4xx->4xx|$.message
Issue-Key: config|ListStoredQueries|4xx->4xx|$.message
Issue-Key: config|PutStoredQuery|4xx->4xx|$.message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# config: 9 causes — validation and not-found refusal messages are emulator-authored instead of AWS's wording

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAggregateComplianceByConfigRules

## Description
Nine net-new causes. Each one refuses with the right HTTP status but a message body whose text is the emulator's own, not AWS's. An error message is a requirement: its fixed text must match AWS's wording for that error class, and its variable parts (member paths, names, limits, rejected values) must be filled from the request and the emulator's state.

Cause 1 of 9: DescribeAggregateComplianceByConfigRules — the pattern quoted in the ValidationException message is the model's, not AWS's.
  AWS: an empty Filters.ConfigRuleName yields the standard two-error validation envelope: "2 validation errors detected: Value '' at 'filters.configRuleName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'filters.configRuleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9_-]+". Fixed text is the envelope and the two constraint sentences; the variable parts are the rejected value, the member path 'filters.configRuleName', the length bound and the pattern. The pattern AWS quotes is [A-Za-z0-9_-]+ — note the on-disk model's ConfigRuleComplianceFilters$ConfigRuleName carries @pattern "\\S" (@length 1..128), so quoting the model's pattern verbatim is exactly the defect; the recording is the requirement.
  Emulator: same envelope but the second sentence quotes '\\S'.
  Why: a client (or an operator) reading the refusal is told any non-whitespace name is acceptable, when AWS rejects everything outside [A-Za-z0-9_-]+ — so the retry it builds is refused again.
  Fix: the validation-message builder for this operation's filter members — the pattern cited must be the service's documented rule, not the model's placeholder.
  Traces: config-aggregate-compliance-rule-name-filter-length-bound#task#4.

Cause 2 of 9: GetComplianceDetailsByResource — an over-long/invalid ResourceEvaluationId gets a not-found message instead of AWS's invalid-id message.
  AWS: refuses with HTTP 400 and the fixed text 'The provided Resource Evaluation ID is not valid. Provide a valid request and try again.' — no variable part; the rejected id is NOT echoed.
  Emulator: 400 with 'Provided ResourceEvaluationId <id> not found.', echoing the full rejected id.
  Why: a malformed id is reported as a missing resource, so a client retries/polls for an evaluation that could never exist; it also leaks the submitted id into the message where AWS does not.
  Fix: the ResourceEvaluationId validation in GetComplianceDetailsByResource — a syntactically invalid id must take the invalid-id refusal ahead of the state lookup.
  Traces: config-compliance-by-evaluation-id-length-bound#task#1.

Cause 3 of 9: GetConformancePackComplianceDetails — resource-id-without-type refusal is reworded.
  AWS: Filters may carry ResourceIds only together with ResourceType; the refusal is HTTP 400 with the fixed text 'Resource type filter is mandatory to use resource ID filter' (no variable part).
  Emulator: 'If you specify a resource ID, you must also specify a type for ResourceType.'
  Why: text-matching clients and operators diagnosing the filter combination see wording AWS never emits.
  Fix: the filter-combination validation message in GetConformancePackComplianceDetails (the operation models InvalidParameterValueException 400 for this).
  Traces: config-conformance-pack-evaluation-details-resource-ids-need-type#task#2.

Cause 4 of 9: GetConformancePackComplianceSummary — NoSuchConformancePack message lists every requested pack instead of only the missing ones.
  AWS: Smithy GetConformancePackComplianceSummary input ConformancePackNames @required @length 1..5; error NoSuchConformancePackException (400). The message is 'No such conformance pack exists. Conformance Pack(s): <names>' where the fixed text is the two sentences and the variable part is the subset of requested names that do NOT exist — the recording shows one name even though five were requested.
  Emulator: enumerates all five requested names, including the four that exist.
  Why: the caller cannot tell which pack is actually missing, so it recreates packs that are already there.
  Fix: the message construction for the NoSuchConformancePack refusal — populate the name list from the lookup misses, not from the request.
  Traces: config-conformance-pack-summary-name-count-bound#task#1 (cluster also covers #task#3).

Cause 5 of 9: PutExternalEvaluation — ComplianceResourceType refusal is reworded as a generic enum complaint.
  AWS: Smithy ExternalEvaluation$ComplianceResourceType is @required StringWithCharLimit256, doc 'Config accepts AWS::::Account resource type'; a different type is refused 400 with the fixed text 'The compliance resource type provided in the external evaluation does not match with the AWS Account type' (no variable part).
  Emulator: "'AWS::S3::Bucket' is not a valid value for ExternalEvaluation.ComplianceResourceType; the valid values are AWS::::Account." — emulator-authored enum-style wording over a non-enum member.
  Why: a text-matching client misses the error, and the wording implies a modelled enum constraint where AWS reports a semantic account-type mismatch.
  Fix: the ExternalEvaluation validation message in PutExternalEvaluation's handler (modelled error InvalidParameterValueException 400).
  Traces: config-process-check-external-evaluation-and-result-deletion#task#10.

Cause 6 of 9: DeleteEvaluationResults — the service-owned-rule refusal names the owning service principal where AWS names the rule.
  AWS: Smithy DeleteEvaluationResults input ConfigRuleName @required (StringWithCharLimit64, @length 1..64); error ResourceInUseException 400. The message is 'An AWS service owns <configRuleName>. You do not have permissions to take action on this rule.' — fixed text with the rule name from the request as its only variable part.
  Emulator: substitutes the owning service principal ('config-conforms.amazonaws.com') for the rule name.
  Why: the caller is told a principal name where it passed a rule name, so it cannot correlate the refusal with the rule it asked about.
  Fix: the ResourceInUse message in DeleteEvaluationResults' handler — interpolate the request's ConfigRuleName, not the rule's owner principal.
  Traces: config-process-check-external-evaluation-and-result-deletion#task#12.

Cause 7 of 9: PutEvaluations — disallowed Evaluation.ComplianceType refusal is reworded.
  AWS: Smithy ComplianceType enum = COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE, INSUFFICIENT_DATA, but PutEvaluations accepts only the first three; the refusal is 400 InvalidParameterValueException with the fixed text 'The provided compliance type is not allowed. The valid values allowed are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type.' — the allowed-value list is fixed text in that order, and the rejected value is not echoed.
  Emulator: "'INSUFFICIENT_DATA' is not a valid value for Evaluation.ComplianceType; the valid values are COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE." — its own wording, its own ordering, and it echoes the rejected value.
  Why: a Lambda rule implementation that matches on AWS's text to distinguish 'compliance type not allowed here' from a shape error does not match.
  Fix: the Evaluation.ComplianceType check in PutEvaluations' validation — this is an operation-level allow-list, not a model enum violation, and must use AWS's sentence.
  Traces: config-put-evaluations-test-mode#task#2.

Cause 8 of 9: ListStoredQueries — the validation message names the wire member in the wrong case.
  AWS: Smithy ListStoredQueries input member MaxResults -> Limit, @range 0..100. Exceeding it yields "1 validation error detected: Value '<value>' at 'MaxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the member path is the modelled member name 'MaxResults' and the variable parts are the rejected value and the ceiling.
  Emulator: same sentence but with the path lower-camelled to 'maxResults'.
  Why: a client mapping the refusal back to the field it sent (and SDK tests asserting the path) cannot match 'maxResults' to the MaxResults it serialized.
  Fix: the validation-message path renderer for this service — use the modelled member name as-is instead of lower-camelling it.
  Traces: list-stored-queries-invalid-next-token#task#2.

Cause 9 of 9: PutStoredQuery — the rejected Tags value is rendered as internal shape identifiers instead of AWS's Tag(key=..., value=...) list.
  AWS: Smithy PutStoredQuery input Tags -> TagsList @length 0..50 (error ValidationException 400). The refusal is "1 validation error detected: Value '[Tag(key=<k>, value=<v>), ...]' at 'Tags' failed to satisfy constraint: Member must have length less than or equal to 50" — fixed text plus, as variable parts, the submitted tags rendered one per element as Tag(key=K, value=V) and the limit 50.
  Emulator: renders the value as fully-qualified internal shape identifiers (the message begins "1 validation error detected: Value '[com.ama..."), so the rejected collection is unreadable and does not echo the submitted keys/values.
  Why: the caller cannot see which tags it sent from the refusal, and any client matching the AWS rendering fails.
  Fix: the value renderer used by the validation-message builder for list-of-structure members (render the element structures, not their shape ids).
  Traces: stored-query-tag-count-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 89.5%; 55 mismatched steps). All nine causes return the correct status (400) with a diverging message body. Expected vs actual:
1. DescribeAggregateComplianceByConfigRules 400->400: $.message expected "...Member must satisfy regular expression pattern: [A-Za-z0-9_-]+", got "...Member must satisfy regular expression pattern: \\S".
2. GetComplianceDetailsByResource 400->400: $.message expected 'The provided Resource Evaluation ID is not valid. Provide a valid request and try again.', got 'Provided ResourceEvaluationId eeee...eeee not found.'
3. GetConformancePackComplianceDetails 400->400: $.message expected 'Resource type filter is mandatory to use resource ID filter', got 'If you specify a resource ID, you must also specify a type for ResourceType.'
4. GetConformancePackComplianceSummary 400->400: $.message expected 'No such conformance pack exists. Conformance Pack(s): <pack1>', got the same sentence listing all five requested packs (2 steps affected).
5. PutExternalEvaluation 400->400: $.message expected 'The compliance resource type provided in the external evaluation does not match with the AWS Account type', got "'AWS::S3::Bucket' is not a valid value for ExternalEvaluation.ComplianceResourceType; the valid values are AWS::::Account."
6. DeleteEvaluationResults 400->400: $.Message expected 'An AWS service owns <configRuleName>. You do not have permissions to take action on this rule.', got 'An AWS service owns config-conforms.amazonaws.com. You do not have permissions to take action on this rule.'
7. PutEvaluations 400->400: $.message expected 'The provided compliance type is not allowed. The valid values allowed are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type.', got "'INSUFFICIENT_DATA' is not a valid value for Evaluation.ComplianceType; the valid values are COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE."
8. ListStoredQueries 400->400: $.message expected "...at 'MaxResults' failed to satisfy constraint: Member must have value less than or equal to 100", got "...at 'maxResults' ...".
9. PutStoredQuery 400->400: $.message expected "1 validation error detected: Value '[Tag(key=label-01, value=value-01), ... 51 tags ...]' at 'Tags' failed to satisfy constraint: Member must have length less than or equal to 50", got a message whose value renders as "[com.ama..." internal shape identifiers.

Model evidence (smithy_query): ConfigRuleComplianceFilters$ConfigRuleName @length 1..128 @pattern "\\S" (model disagrees with AWS's quoted pattern); GetConformancePackComplianceSummary.ConformancePackNames @required @length 1..5, errors include NoSuchConformancePackException 400; ExternalEvaluation$ComplianceResourceType @required StringWithCharLimit256 doc 'Config accepts AWS::::Account resource type'; DeleteEvaluationResults.ConfigRuleName @required @length 1..64, errors NoSuchConfigRuleException/ResourceInUseException 400; ComplianceType enum values COMPLIANT, NON_COMPLIANT, NOT_APPLICABLE, INSUFFICIENT_DATA; ListStoredQueries input member MaxResults -> Limit @range 0..100; PutStoredQuery input Tags -> TagsList @length 0..50 with ValidationException 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: DescribeAggregateComplianceByConfigRules with Filters.ConfigRuleName='' (config-aggregate-compliance-rule-name-filter-length-bound#task#4) and compare the quoted pattern.
3. Cause 2: GetComplianceDetailsByResource with an over-long ResourceEvaluationId (config-compliance-by-evaluation-id-length-bound#task#1).
4. Cause 3: GetConformancePackComplianceDetails with Filters.ResourceIds set and no ResourceType (config-conformance-pack-evaluation-details-resource-ids-need-type#task#2).
5. Cause 4: create four packs, then GetConformancePackComplianceSummary with five names of which one is absent (config-conformance-pack-summary-name-count-bound#task#1).
6. Cause 5: PutExternalEvaluation with ExternalEvaluation.ComplianceResourceType='AWS::S3::Bucket' (config-process-check-external-evaluation-and-result-deletion#task#10).
7. Cause 6: DeleteEvaluationResults on a service-linked rule (config-process-check-external-evaluation-and-result-deletion#task#12).
8. Cause 7: PutEvaluations with Evaluations[0].ComplianceType='INSUFFICIENT_DATA' (config-put-evaluations-test-mode#task#2).
9. Cause 8: ListStoredQueries with MaxResults=101 (list-stored-queries-invalid-next-token#task#2).
10. Cause 9: PutStoredQuery with 51 tags (stored-query-tag-count-bound#task#1).
