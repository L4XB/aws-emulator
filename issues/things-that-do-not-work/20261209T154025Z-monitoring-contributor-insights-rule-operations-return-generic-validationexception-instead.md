Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-enable-insight-rules-rule-names-omitted
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-enable-insight-rules-rule-names-omitted cloudwatch-put-managed-insight-rules-member-omitted cw-delete-insight-rules-name-128-deleted-129-failures-entry cw-describe-insight-rules-max-results-500-accepted-501-refused cw-list-managed-insight-rules-arn-1025-accepted-max-results-501-refused cw-insight-rule-report-name-129-order-by-33-refused cw-insight-rule-report-newline-name-and-order-by-refused cw-put-insight-rule-name-and-state-tab-refused
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|EnableInsightRules|4xx->4xx|$.message
Issue-Key: monitoring|PutManagedInsightRules|4xx->4xx|$.__type
Issue-Key: monitoring|PutManagedInsightRules|4xx->4xx|$.message
Issue-Key: monitoring|PutManagedInsightRules|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutManagedInsightRules|2xx->4xx|$.Failures
Issue-Key: monitoring|PutManagedInsightRules|2xx->4xx|status
Issue-Key: monitoring|DeleteInsightRules|2xx->2xx|$.Failures[*].FailureDescription
Issue-Key: monitoring|DescribeInsightRules|4xx->4xx|$.__type
Issue-Key: monitoring|DescribeInsightRules|4xx->4xx|$.message
Issue-Key: monitoring|DescribeInsightRules|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|ListManagedInsightRules|4xx->4xx|$.__type
Issue-Key: monitoring|ListManagedInsightRules|4xx->4xx|$.message
Issue-Key: monitoring|ListManagedInsightRules|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|ListManagedInsightRules|2xx->4xx|$.ManagedRules
Issue-Key: monitoring|ListManagedInsightRules|2xx->4xx|status
Issue-Key: monitoring|GetInsightRuleReport|4xx->4xx|$.__type
Issue-Key: monitoring|GetInsightRuleReport|4xx->4xx|$.message
Issue-Key: monitoring|GetInsightRuleReport|4xx->4xx|$headers.x-amzn-query-error
Issue-Key: monitoring|PutInsightRule|4xx->4xx|$.__type
Issue-Key: monitoring|PutInsightRule|4xx->4xx|$.message
Issue-Key: monitoring|PutInsightRule|4xx->4xx|$headers.x-amzn-query-error
Issue-Commit: ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd

# Contributor Insights rule operations return generic ValidationException instead of code-prefixed InvalidParameterValue refusals

> _Note: this issue was identified against the code base at commit `ba4bfcbb4d5f6e55c973c195e2c243d4cc4bafdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableInsightRules

## Description
The Contributor Insights family (PutInsightRule / DeleteInsightRules / DescribeInsightRules / GetInsightRuleReport / EnableInsightRules / PutManagedInsightRules / ListManagedInsightRules) does not use CloudWatch's hand-written, CODE-prefixed InvalidParameterValueException refusals. The emulator routes these through its generic Smithy-constraint validator, which picks the wrong exception type, the wrong x-amzn-query-error header and the wrong message text, and in two cases the wrong HTTP status. 9 distinct causes are bundled here; all 9 must be closed.

Cause 1 of 9 - EnableInsightRules validates the wrong required parameter first.
AWS: recorded behavior only (the model marks both RuleNames and RuleStates as inputs; it does not state an ordering). With both omitted the recording shows AWS refusing on RuleStates: 400, message 'MISSING_RULE_STATES: The RuleStates parameter must be present.' - that whole string is fixed text, there is no variable part.
Emulator: 400 with 'MISSING_RULE_NAMES: The RuleNames parameter must be present.'
Why: a client that omits only RuleStates (a very common mistake, since RuleNames is the obvious argument) is told to supply RuleNames, which it already supplied, so it cannot repair the call from the message.
Fix: the EnableInsightRules handler's input validation - required-member check order.
Traces: cloudwatch-enable-insight-rules-rule-names-omitted#task#1

Cause 2 of 9 - PutManagedInsightRules treats an empty ManagedRules array as an absent parameter.
AWS: Smithy: PutManagedInsightRules.ManagedRules is @required (target list ManagedRules); modeled errors InvalidParameterValueException (awsQueryError InvalidParameterValue, 400) and MissingRequiredParameterException (awsQueryError MissingParameter, 400). An empty array is PRESENT but invalid, so AWS raises the former: __type 'com.amazon.coral.service#InvalidParameterValueException', header x-amzn-query-error 'InvalidParameterValue;Sender', message 'EMPTY_MANAGED_RULES: ManagedRules cannot be an empty array.' (entirely fixed text).
Emulator: __type 'com.amazon.coral.service#MissingRequiredParameterException', header 'MissingParameter;Sender', message 'MISSING_MANAGED_RULES: The ManagedRules parameter must be present.'
Why: SDK error-type dispatch keys off __type, so a client catching InvalidParameterValueException falls through to its generic handler; and retry/repair logic is told to add a parameter it already sent as [].
Fix: PutManagedInsightRules validation - distinguish absent from present-but-empty.
Traces: cloudwatch-put-managed-insight-rules-member-omitted#task#1

Cause 3 of 9 - PutManagedInsightRules reports a per-member defect as a request-level 400 instead of a 200 with a Failures entry.
AWS: Smithy: PutManagedInsightRulesOutput.Failures targets BatchFailures - this is a batch operation that reports per-member outcomes in the body. Recorded: a ManagedRules member missing TemplateName yields HTTP 200 with Failures = [{ExceptionType: 'InvalidRequestException', FailureCode: 'MISSING_TEMPLATE_NAME', FailureDescription: 'The TemplateName parameter must be present.'}]. The FailureCode and FailureDescription are fixed text for this failure class; ExceptionType is fixed.
Emulator: HTTP 400 and no Failures member at all.
Why: the batch contract is inverted - a caller submitting a mixed batch loses the successful members and gets no per-member diagnosis, and any client that only inspects Failures on a 2xx sees nothing wrong while nothing was created.
Fix: the PutManagedInsightRules handler - per-member validation must accumulate into the output Failures list rather than aborting the request.
Traces: cloudwatch-put-managed-insight-rules-member-omitted#task#2

Cause 4 of 9 - DeleteInsightRules Failures[].FailureDescription states the wrong rule.
AWS: recorded behavior only. For a rule name that violates the name rule, AWS's FailureDescription is: RuleName "<ruleName>" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9] . Fixed text: 'RuleName "', '" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]'. Variable part: the rule name taken from the request. Note AWS always attributes the refusal to the pattern, not to a length bound.
Emulator: 'RuleName cannot be longer than 128 characters.'
Why: the caller is told the wrong rule, so a name that is short but still illegal (leading/trailing punctuation, disallowed character) gets an unrelated explanation; the status is 200 either way, so the body text is the only signal.
Fix: DeleteInsightRules' per-member failure description builder.
Traces: cw-delete-insight-rules-name-128-deleted-129-failures-entry#task#2

Cause 5 of 9 - DescribeInsightRules MaxResults above the bound raises ValidationException instead of InvalidParameterValue.
AWS: Smithy: DescribeInsightRules.MaxResults targets InsightRuleMaxResults with @range min 1 max 500. Recorded refusal: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message 'INVALID_MAX_RESULTS: MaxResults must be less than or equal to 500.' (fixed text; the bound 500 is the modeled maximum, not a per-run value).
Emulator: __type 'com.amazon.coral.validate#ValidationException', header 'ValidationError;Sender', message of the generic form "1 validation error detected: Value '<n>' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500".
Why: clients that branch on InvalidParameterValueException to clamp their page size never see it.
Fix: DescribeInsightRules validation - use the service's own MaxResults check rather than the generic range validator.
Traces: cw-describe-insight-rules-max-results-500-accepted-501-refused#task#3

Cause 6 of 9 - ListManagedInsightRules MaxResults above the bound, same substitution.
AWS: recorded: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message 'INVALID_MAX_RESULTS: MaxResults must be less than or equal to 500.'
Emulator: 'com.amazon.coral.validate#ValidationException' / 'ValidationError;Sender' / the generic "1 validation error detected: Value '<n>' at 'maxResults' ..." form.
Why: as cause 5, on the managed-rules listing path.
Fix: ListManagedInsightRules validation.
Traces: cw-list-managed-insight-rules-arn-1025-accepted-max-results-501-refused#task#3

Cause 7 of 9 - ListManagedInsightRules refuses a long ResourceARN that AWS accepts.
AWS: recorded: a ResourceARN longer than 1024 characters is accepted and answered with HTTP 200 and an empty result set, ManagedRules = [].
Emulator: HTTP 400 and no ManagedRules member.
Why: a caller enumerating managed rules for a long ARN gets an error instead of the correct 'no managed rules' answer, which reads as a transient failure and is typically retried forever.
Fix: ListManagedInsightRules input validation - drop the length rejection on ResourceARN; the lookup must simply miss.
Traces: cw-list-managed-insight-rules-arn-1025-accepted-max-results-501-refused#task#2

Cause 8 of 9 - GetInsightRuleReport RuleName refusal uses the wrong class and rule.
AWS: recorded: 400, __type 'com.amazon.coral.service#InvalidParameterValueException', header 'InvalidParameterValue;Sender', message: INVALID_RULE_NAME: RuleName "<ruleName>" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9] . Fixed text: 'INVALID_RULE_NAME: RuleName "' and '" does not match the pattern: ...'; variable part: the rule name from the request.
Emulator: 'com.amazon.coral.validate#ValidationException' / 'ValidationError;Sender' / the generic "1 validation error detected: Value '<name>' at 'ruleName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: wrong error type for dispatch, and the message names a length bound where AWS names the character pattern.
Fix: GetInsightRuleReport validation - share the single INVALID_RULE_NAME check.
Traces: cw-insight-rule-report-name-129-order-by-33-refused#task#3

Cause 9 of 9 - PutInsightRule rejects a non-printable rule name by citing the model pattern rather than CloudWatch's name rule.
AWS: Smithy: PutInsightRule.RuleName @required, @length 1..128, @pattern ^[\x20-\x7E]+$; modeled error InvalidParameterValueException (InvalidParameterValue, 400). The recording shows AWS enforcing a STRICTER rule than the model's printable-ASCII pattern and reporting it as InvalidParameterValue: message INVALID_RULE_NAME: RuleName "<ruleName>" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9] , header 'InvalidParameterValue;Sender'.
Emulator: 'com.amazon.coral.validate#ValidationException' / 'ValidationError;Sender' / "1 validation error detected: Value '<name>' at 'ruleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x20-\x7E]+".
Why: the emulator advertises a looser pattern than the service enforces, so a client that validates locally against the emulator's reported pattern will build names real CloudWatch rejects.
Fix: PutInsightRule validation - one shared rule-name predicate emitting InvalidParameterValueException with the INVALID_RULE_NAME text.
Traces: cw-put-insight-rule-name-and-state-tab-refused#task#2

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 90.5%, 115 mismatched steps).

Cause 1 - cloudwatch-enable-insight-rules-rule-names-omitted#task#1, EnableInsightRules, 400 -> 400, $.message: expected 'MISSING_RULE_STATES: The RuleStates parameter must be present.', got 'MISSING_RULE_NAMES: The RuleNames parameter must be present.'

Cause 2 - cloudwatch-put-managed-insight-rules-member-omitted#task#1, PutManagedInsightRules, 400 -> 400. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.service#MissingRequiredParameterException'. $.message: expected 'EMPTY_MANAGED_RULES: ManagedRules cannot be an empty array.', got 'MISSING_MANAGED_RULES: The ManagedRules parameter must be present.'. $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'MissingParameter;Sender'.

Cause 3 - cloudwatch-put-managed-insight-rules-member-omitted#task#2 (cluster also covers #task#3), PutManagedInsightRules. status: expected 200, got 400. $.Failures: expected [{'ExceptionType': 'InvalidRequestException', 'FailureCode': 'MISSING_TEMPLATE_NAME', 'FailureDescription': 'The TemplateName parameter must be present.'}], got None.

Cause 4 - cw-delete-insight-rules-name-128-deleted-129-failures-entry#task#2, DeleteInsightRules, 200 -> 200. $.Failures[0].FailureDescription: expected 'RuleName "<name>" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]', got 'RuleName cannot be longer than 128 characters.'

Cause 5 - cw-describe-insight-rules-max-results-500-accepted-501-refused#task#3, DescribeInsightRules, 400 -> 400. $.__type: expected 'com.amazon.coral.service#InvalidParameterValueException', got 'com.amazon.coral.validate#ValidationException'. $.message: expected 'INVALID_MAX_RESULTS: MaxResults must be less than or equal to 500.', got "1 validation error detected: Value '501' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 500". $headers.x-amzn-query-error: expected 'InvalidParameterValue;Sender', got 'ValidationError;Sender'.

Cause 6 - cw-list-managed-insight-rules-arn-1025-accepted-max-results-501-refused#task#3, ListManagedInsightRules: identical three-way divergence to cause 5.

Cause 7 - cw-list-managed-insight-rules-arn-1025-accepted-max-results-501-refused#task#2, ListManagedInsightRules. status: expected 200, got 400. $.ManagedRules: expected [], got None.

Cause 8 - cw-insight-rule-report-name-129-order-by-33-refused#task#3, GetInsightRuleReport, 400 -> 400 (cluster also covers #task#4 and both steps of cw-insight-rule-report-newline-name-and-order-by-refused). $.__type expected InvalidParameterValueException got ValidationException; $.message expected 'INVALID_RULE_NAME: RuleName "contribrrrr...rrrr" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]', got "1 validation error detected: Value 'contribrrrr...rrrr' at 'ruleName' failed to satisfy constraint: Member must have length less than or equal to 128"; header expected 'InvalidParameterValue;Sender', got 'ValidationError;Sender'.

Cause 9 - cw-put-insight-rule-name-and-state-tab-refused#task#2 (cluster also covers #task#3), PutInsightRule, 400 -> 400. $.message: expected 'INVALID_RULE_NAME: RuleName "contrib\trule" does not match the pattern: [A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]', got "1 validation error detected: Value 'contrib\trule' at 'ruleName' failed to satisfy constraint: Member must satisfy regular expression pattern: [\x20-\x7E]+"; __type and x-amzn-query-error diverge as in cause 8.

Model citations: smithy_query operation=DescribeInsightRules (MaxResults @range 1..500), PutInsightRule (RuleName @required @length 1..128 @pattern ^[\x20-\x7E]+$, errors InvalidParameterValueException/MissingRequiredParameterException), PutManagedInsightRules (ManagedRules @required, output Failures -> BatchFailures) on services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect the monitoring clusters for the nine fixture#step bindings listed under Traces/Evidence, e.g.:
   - EnableInsightRules with neither RuleNames nor RuleStates -> expect 'MISSING_RULE_STATES: ...'.
   - PutManagedInsightRules with ManagedRules=[] -> expect 400 InvalidParameterValueException 'EMPTY_MANAGED_RULES: ManagedRules cannot be an empty array.'
   - PutManagedInsightRules with a member lacking TemplateName -> expect 200 with a Failures entry.
   - DescribeInsightRules / ListManagedInsightRules with MaxResults=501 -> expect 400 InvalidParameterValueException 'INVALID_MAX_RESULTS: MaxResults must be less than or equal to 500.'
   - ListManagedInsightRules with a 1025-char ResourceARN -> expect 200 ManagedRules=[].
   - GetInsightRuleReport / PutInsightRule with a 129-char or tab-containing RuleName -> expect 400 InvalidParameterValueException 'INVALID_RULE_NAME: ...'
   - DeleteInsightRules with an illegal rule name -> expect 200 with the pattern-worded FailureDescription.
