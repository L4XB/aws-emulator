Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-ruleset-lifecycle-and-tags
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-ruleset-lifecycle-and-tags
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|DescribeRuleset|2xx->2xx|$.Rules[*].Threshold
Issue-Key: databrew|ListRulesets|4xx->2xx|$.Message
Issue-Key: databrew|ListRulesets|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: databrew|ListRulesets|4xx->2xx|status
Issue-Key: databrew|CreateRuleset|4xx->4xx|$.Message
Issue-Key: databrew|CreateRuleset|4xx->2xx|$.Message
Issue-Key: databrew|CreateRuleset|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: databrew|CreateRuleset|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 6c3502700ec9096b68f82f0f3b7b7132da9fca25

# databrew ruleset handlers: 4 net-new causes — Rule.Threshold dropped on read, and the ListRulesets/CreateRuleset refusals are missing or misworded

> _Note: this issue was identified against the code base at commit `6c3502700ec9096b68f82f0f3b7b7132da9fca25`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRuleset

## Description
Four independent defects in the emulator's AWS Glue DataBrew ruleset surface, all reached through the ordinary ruleset lifecycle (CreateRuleset -> DescribeRuleset -> ListRulesets). One ruleset member is lost on the way into or out of state, and three refusals the service makes are either absent or worded differently from DataBrew. Each cause must be closed separately; this bundle carries FOUR causes.

=== Cause 1 of 4: DescribeRuleset omits Rule.Threshold ===
AWS: Smithy model com.amazonaws.databrew — DescribeRuleset output member `Rules` targets `RuleList` of `Rule`, and `Rule` has member `Threshold` targeting the `Threshold` structure (members `Value` double @range min 0 required/default 0, `Type` enum ThresholdType, `Unit` enum ThresholdUnit). A threshold supplied on a rule at CreateRuleset time is part of that rule's definition, so DescribeRuleset must echo it back on the rule it belongs to, with all three members the request set.
Emulator: DescribeRuleset answers 200 with the ruleset and its rules, but `$.Rules[0].Threshold` is absent entirely (expected the object the create request supplied — type GREATER_THAN_OR_EQUAL, unit PERCENTAGE, value 100.0 in the recording — got null). The same omission recurs on a second read of the same ruleset later in the fixture, so this is persistent loss, not a one-read glitch.
Why: a client that creates a non-aggregate data-quality rule and then reads the ruleset back cannot see the threshold that decides whether the rule passes. Round-tripping a ruleset (describe, edit, update) silently strips every threshold, so a rule that was configured to tolerate e.g. a percentage of failing rows becomes an all-rows rule. Any config-drift or IaC reconciler comparing desired state to DescribeRuleset output sees a permanent diff it can never converge.
Fix: the ruleset state model plus the DescribeRuleset response serializer — the `Threshold` member of `Rule` is either not captured when CreateRuleset stores the rule list or not emitted when the rule is serialized back out. It must round-trip `Value`, `Type` and `Unit`.
Traces: databrew-ruleset-lifecycle-and-tags#task#6 (representative, also #task#8).

=== Cause 2 of 4: ListRulesets does not refuse an unknown targetArn ===
AWS: Smithy model — ListRulesets (GET /rulesets, input member `TargetArn` bound to httpQuery `targetArn`) models `ResourceNotFoundException` (httpError 404, member `Message`, doc "One or more resources can't be found."). When `targetArn` names a dataset that does not exist, DataBrew refuses the listing rather than returning an empty page. Recorded response: HTTP 404 with `Message` "Dataset <datasetName> was not found" and the error type carried in the `x-amzn-errortype` response header. Fixed text of that message is "Dataset " ... " was not found" with NO terminating period; the only variable part is the dataset name, taken from the `targetArn` query parameter of the request.
Emulator: answers HTTP 200 with a success-shaped ListRulesets body — no `Message`, no `x-amzn-errortype` header, no error at all.
Why: a client probing whether a dataset still has rulesets (or listing rulesets after the dataset was deleted) is told "this dataset exists and has no rulesets" instead of "this dataset is gone". Cleanup and reconciliation logic that distinguishes empty-but-present from absent takes the wrong branch, and an SDK caller that catches ResourceNotFoundException never sees it.
Fix: the ListRulesets handler's validation — resolve the `targetArn` dataset against state before listing and raise ResourceNotFoundException (404) when it is absent, with the message template above.
Traces: databrew-ruleset-lifecycle-and-tags#task#11.

=== Cause 3 of 4: CreateRuleset's duplicate-name ConflictException message has a trailing period AWS does not emit ===
AWS: Smithy model — CreateRuleset errors include `ConflictException` (httpError 409, member `Message`, doc "Updating or deleting a resource can cause an inconsistent state."). Recreating an existing ruleset name is refused with HTTP 409 and `Message` "Ruleset <name> already exists". The fixed text is "Ruleset " ... " already exists" and it ends WITHOUT punctuation; the only variable part is the ruleset name, taken from the request's `Name` member.
Emulator: returns the right status (409) and the right error class, but the message reads "Ruleset <name> already exists." — the same sentence with a terminating period appended.
Why: the message text is part of the contract. Callers, test fixtures and log-matching rules that assert on the exact DataBrew sentence fail against the emulator even though the status and error code are right, and the discrepancy is invisible in status-only testing. This is the same class of defect as the already-open StopJobRun and ListJobRuns message issues (20261206T160002Z-databrew-stopjobrun-s-missing-job-refusal-words-the.md, 20261206T123943Z-databrew-listjobruns-not-found-refusal-words-the-missing.md) — a shared habit of appending a period to DataBrew refusal sentences — but neither of those issues covers CreateRuleset, so it is filed here.
Fix: the CreateRuleset handler's conflict path message construction — drop the trailing period.
Traces: databrew-ruleset-lifecycle-and-tags#task#16.

=== Cause 4 of 4: CreateRuleset accepts a rule whose CheckExpression has unbound substitution variables ===
AWS: Smithy model — `Rule.CheckExpression` (@length 4..1024, @pattern ^[<>0-9A-Za-z_.,:)(!= ]+$) is documented as an expression whose column and value references "are substitution variables that should start with the ':' symbol. ... These values are defined in the SubstitutionMap". Every variable a check expression references must therefore be bound by that rule's `SubstitutionMap`; CreateRuleset models `ValidationException` (httpError 400, member `Message`, doc "The input parameters for this request failed validation.") and uses it when it is not. Recorded response: HTTP 400, error type in `x-amzn-errortype`, and `Message` "Rule <ruleName> is invalid. Values for the following keys weren't provided: :val2." Fixed text: "Rule " ... " is invalid. Values for the following keys weren't provided: " ... "." — the variable parts are the offending rule's `Name` and the list of unbound ':'-prefixed variable names drawn from that rule's CheckExpression minus its SubstitutionMap keys (the recording's "unbound" and ":val2" are that request's values, not part of the template).
Emulator: answers HTTP 200 and creates the ruleset — no `Message`, no `x-amzn-errortype`, no validation at all of the expression against the substitution map.
Why: a malformed data-quality rule is accepted and persisted. The client believes it has a validated ruleset; the error that AWS surfaces synchronously at create time is instead deferred to never (or to an unrunnable profile job), so authoring tools and IaC providers lose their only feedback on a broken check expression and ship invalid rules.
Fix: CreateRuleset's input validation — parse each rule's CheckExpression for ':'-prefixed substitution variables, diff them against that rule's SubstitutionMap keys, and raise ValidationException (400) listing the unbound ones in the message template above.
Traces: databrew-ruleset-lifecycle-and-tags#task#17.

## Evidence
Replay of trace set simparity-wire-aws-v1 (fixture databrew-ruleset-lifecycle-and-tags, service databrew). 160 steps, 145 passed, 15 mismatched; emulator up (/__admin/health 200, :33133 accepting).

Cause 1 — DescribeRuleset, step task#6 (cluster also covers task#8):
  expected status 200, actual 200
  $.Rules[0].Threshold: missing — expected {'Type': 'GREATER_THAN_OR_EQUAL', 'Unit': 'PERCENTAGE', 'Value': 100.0}, got None

Cause 2 — ListRulesets, step task#11:
  status: expected 404, got 200
  $.Message: missing — expected 'Dataset <datasetName> was not found' (recording: 'Dataset sim2real-probe-databrew-rsgone-77f912d9 was not found'), got None
  $headers.x-amzn-errortype: missing (expected the ResourceNotFoundException shape header), got None

Cause 3 — CreateRuleset, step task#16:
  expected status 409, actual 409
  $.Message: value_mismatch — expected 'Ruleset <name> already exists' (recording: 'Ruleset sim2real-probe-databrew-rs-ea002e52 already exists'), got the same sentence with a trailing period: 'Ruleset sim2real-probe-databrew-rs-ea002e52 already exists.'

Cause 4 — CreateRuleset, step task#17:
  status: expected 400, got 200
  $.Message: missing — expected "Rule <ruleName> is invalid. Values for the following keys weren't provided: <unboundKeys>." (recording: "Rule unbound is invalid. Values for the following keys weren't provided: :val2."), got None
  $headers.x-amzn-errortype: missing (expected the ValidationException shape header), got None

Model grounding (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json):
  Rule.Threshold -> Threshold{Value: double @range min 0 required, Type: ThresholdType enum, Unit: ThresholdUnit enum}
  DescribeRuleset: GET /rulesets/{Name}, output Rules: RuleList; errors ResourceNotFoundException(404), ValidationException(400)
  ListRulesets: GET /rulesets, TargetArn httpQuery 'targetArn'; errors ResourceNotFoundException(404), ValidationException(400)
  CreateRuleset: POST /rulesets; errors ConflictException(409), ServiceQuotaExceededException(402), ValidationException(400)
  Rule.CheckExpression doc: substitution variables start with ':' and "are defined in the SubstitutionMap"

## Steps to Reproduce
Replay fixture databrew-ruleset-lifecycle-and-tags from trace set simparity-wire-aws-v1 against the emulator; all four causes are steps of that one fixture.

Cause 1 (step task#6, also task#8): CreateRuleset with a rule carrying a Threshold (Type GREATER_THAN_OR_EQUAL, Unit PERCENTAGE, Value 100.0), then GET /rulesets/{Name} (DescribeRuleset). Observe $.Rules[0].Threshold is absent from the 200 body; repeat the describe later and it is still absent.

Cause 2 (step task#11): GET /rulesets?targetArn=<arn of a dataset that does not exist / was deleted> (ListRulesets). Observe 200 with a success body instead of 404 ResourceNotFoundException carrying Message 'Dataset <datasetName> was not found' and the x-amzn-errortype header.

Cause 3 (step task#16): POST /rulesets (CreateRuleset) with the Name of an already-existing ruleset. Observe 409 whose Message is 'Ruleset <name> already exists.' — compare byte-for-byte with AWS's 'Ruleset <name> already exists' (no trailing period).

Cause 4 (step task#17): POST /rulesets (CreateRuleset) with a rule whose CheckExpression references a substitution variable (e.g. an 'is_between :val1 and :val2' style expression) that the rule's SubstitutionMap does not bind. Observe 200 and a created ruleset instead of 400 ValidationException with Message "Rule <ruleName> is invalid. Values for the following keys weren't provided: <unboundKeys>."
