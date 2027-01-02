Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__personalize.batch-segment-job-name-off-pattern-rejected
Issue-Key: iam__personalize.batch-segment-job-name-off-pattern-rejected|run#16|AssertionError|assert got == ("ValidationException", _PATTERN_REFUSAL), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: d90e5b8e97f072b83f198d3383427814e2fb06f9

# Personalize quotes a @pattern constraint without its leading ^ anchor, so the CreateBatchSegmentJob jobName ValidationException message diverges from AWS

> _Note: this issue was identified against the code base at commit `d90e5b8e97f072b83f198d3383427814e2fb06f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBatchSegmentJob

## Description
Cause 1 of 1: the Personalize control plane's constraint-refusal seam renders a member's `@pattern` expression with BOTH anchors stripped, while AWS strips only the `$` that closes it for this service's `Name` shape — so the advertised expression in the ValidationException message is missing its opening `^`.

AWS: Smithy (services/service-com-amazonaws-personalize-amazonpersonalize/smithy-model/com-amazonaws-personalize-amazonpersonalize.json) declares CreateBatchSegmentJob.jobName as target shape `Name`, @required, @length(min 1, max 63), @pattern("^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$"); the operation models InvalidInputException (400), LimitExceededException (409), ResourceAlreadyExistsException (403), ResourceInUseException (409), ResourceNotFoundException (404), TooManyTagsException (400). The model does not state how the expression is quoted inside a refusal, so the quoting is recorded behavior only: the recording shows HTTP 400, error code `ValidationException`, message

  1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9\-_]*

Fixed text of that message: the `N validation error(s) detected: ` envelope, `Value at '` … `' failed to satisfy constraint: `, and the literal `Member must satisfy regular expression pattern: `. Variable parts, taken from the request and the model: the violation count (`1`), the member path of the member the caller got wrong (`jobName`), and the expression itself read off that member's `@pattern` trait — for the `Name` shape quoted WITH the opening `^` and WITHOUT the closing `$`. No submitted value is echoed for this constraint class (that half is already correct here).

Emulator: answers the same status (400) and the same code (`ValidationException`), and correctly withholds the value, but quotes the expression with the opening anchor removed as well:

  1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\-_]*

The sole difference is the leading `^`. This is a global rule in this crate today, not per-shape: the `override_refusal` seam documents the quoting as "without the `^`/`$` pair a model writes around a whole-value match" and implements it by handing every member-level clause to the shared renderer, so EVERY pattern clause of EVERY Personalize control-plane operation advertises an expression unanchored at its start. The same check's other assertions pass — a legal jobName reaches the solution-version lookup and is answered `ResourceNotFoundException` / `The given solution does not exist: <solutionVersionArn>` exactly as recorded — so the refusal message text is the only divergence.

Note the direction: the separate OPEN issue 20261230T135734Z-personalize-runtime-pattern-constraint-clause-for-the-arn-shape-campaignarn.md covers the personalize-RUNTIME crate's `Arn` shape, where AWS quotes the expression with NEITHER anchor and that crate keeps the `^`. It does not cover this crate and does not cover the `Name` shape; both recordings are ground truth, so the rendering has to be decided per declaring shape rather than by one global drop. The other open Personalize refusal-wording issue 20261229T112424Z-personalize-2-net-new-causes-an-off-list.md is about the value echo (`Value '<submitted>' at …`) and the datasetType sentence, not the anchor, and its value-echo half is already absent from the message recorded here.

Why: a client that lifts the advertised expression out of the refusal to pre-validate input, to echo it to a user, or to compile it, is handed an expression AWS never advertises — an unanchored find where AWS advertises a match anchored at the start of the value, which accepts names (e.g. `-my-job`) that AWS's published expression rejects. Any conformance test or log-matching rule that compares the refusal byte-for-byte against AWS diverges on every Personalize request refused for a `Name`-shaped member.

Fix: the pattern-quoting half of this service's constraint-refusal seam — `override_refusal` in services/service-com-amazonaws-personalize-amazonpersonalize/src/service.rs (and the `service_common::validation_message` pattern clause it delegates to). It must quote a `Name`-shaped member's expression with its opening `^` retained and only the closing `$` dropped, keying the rendering on the declaring shape instead of applying one anchor-stripping rule to every member; the module doc at the top of that file and the inline note on `override_refusal`, which both state the current global "without the `^`/`$` pair" rule, must be re-stated alongside the change.

Traces: iam__personalize.batch-segment-job-name-off-pattern-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1. Failing check [mismatch] iam__personalize.batch-segment-job-name-off-pattern-rejected, assertion at check_iam__personalize_batch_segment_job_name_off_pattern_rejected.py:105 — `assert got == ("ValidationException", _PATTERN_REFUSAL)`.

Expected (recorded AWS behavior):
  Code:    ValidationException
  Status:  400
  Message: "1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9\\-_]*"

Actual (emulator):
  Code:    ValidationException   (correct)
  Status:  400                   (correct)
  Message: "1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_]*"

AssertionError reported by the suite: `a jobName starting with '-' was answered ('ValidationException', "1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_]*")`.

The check's positive control passed: a legal jobName got past validation to the solution-version lookup and was answered ResourceNotFoundException / "The given solution does not exist: <solutionVersionArn>", so neither the handler's ordering nor the IAM role setup is at fault.

Model fact (smithy_query, query=operation, operation=CreateBatchSegmentJob, model_path=services/service-com-amazonaws-personalize-amazonpersonalize/smithy-model/com-amazonaws-personalize-amazonpersonalize.json): jobName -> target `Name`, required, @length(1,63), @pattern("^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$").

Code that produces the divergence:
- services/service-com-amazonaws-personalize-amazonpersonalize/src/service.rs:183-217 — `override_refusal`, whose inline note states the rule as quoting the expression "without the `^`/`$` pair a model writes around a whole-value match", delegating every member-level clause to `service_common::validation_message::aws_validation_refusal_withholding_violations`.
- services/service-com-amazonaws-personalize-amazonpersonalize/src/service.rs:43-54 — the module doc stating the same global quoting rule.
- services/service-com-amazonaws-personalize-amazonpersonalize/src/service.rs:90-98 — `withholds_value`, which correctly drops the value half for `ViolationKind::Pattern` (that part matches AWS).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Create an IAM role trusting personalize.amazonaws.com (any role ARN the request can name).
3. Call Personalize CreateBatchSegmentJob (awsJson1_1, X-Amz-Target: AmazonPersonalize.CreateBatchSegmentJob) with a jobName that violates the member's @pattern by starting with '-', e.g. jobName="-my-job", plus a well-formed solutionVersionArn, jobInput.s3DataSource.path, jobOutput.s3DataDestination.path and the role's ARN, with client-side parameter validation disabled.
4. Observe HTTP 400, code ValidationException, message "1 validation error detected: Value at 'jobName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_]*".
5. Compare with AWS's recorded message, which quotes the same expression WITH its opening anchor: "... Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9\\-_]*". The sole difference is the leading '^'.
6. Repeat with a jobName carrying an inner '.' (e.g. "my.job") — same clause, same divergence — confirming it is the quoting and not the offending character.
7. Confirm the rule is global rather than per-shape by reading `override_refusal` at src/service.rs:183-217.
8. Re-replay iam__personalize.batch-segment-job-name-off-pattern-rejected; the pattern clause must then advertise the expression anchored at its start while still dropping the trailing '$'.
