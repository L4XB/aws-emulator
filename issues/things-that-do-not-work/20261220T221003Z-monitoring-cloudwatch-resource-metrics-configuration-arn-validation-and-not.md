Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatch-resource-metrics-configuration-absent-replication-group-not-found
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatch-resource-metrics-configuration-absent-replication-group-not-found cloudwatch-resource-metrics-configuration-validation-errors
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->2xx|$.Message
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->2xx|$.__type
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->2xx|status
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->2xx|$.Message
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->2xx|$.__type
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->2xx|$headers.x-amzn-query-error
Issue-Key: monitoring|GetResourceMetricsConfiguration|4xx->2xx|status
Issue-Key: monitoring|CreateResourceMetricsConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 8c4ce921061854bb1ed914c21fedc8bbfeded239

# CloudWatch resource metrics configuration ARN validation and not-found handling diverge

> _Note: this issue was identified against the code base at commit `8c4ce921061854bb1ed914c21fedc8bbfeded239`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResourceMetricsConfiguration

## Description
The emulator's ResourceMetricsConfiguration surface (CloudWatch, service token `monitoring`) does not check the target resource referenced by `ResourceArn`: it accepts configurations for resources that do not exist, reads back configurations that were never created, and misclassifies a structurally incomplete ARN. 3 distinct causes, all on the `monitoring` service, bundled here.

Cause 1 of 3: CreateResourceMetricsConfiguration succeeds for a resource that does not exist.
- AWS: Smithy (com-amazonaws-cloudwatch-graniteserviceversion20100801): CreateResourceMetricsConfiguration has input member `ResourceArn` (@required, @length min 20 max 2048, @pattern ^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$) and models the error `ResourceNotFoundException` with httpError 404 and awsQueryError code `ResourceNotFoundException`. When the ARN is well formed but names a resource that does not exist in the account/region, AWS refuses the create with HTTP 404, `__type` `com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException`, header `x-amzn-query-error: ResourceNotFoundException;Sender`, and message `Resource does not exist` (recorded response; the whole message is fixed text, with no variable part for this error class).
- Emulator: returns HTTP 200 with a success body; no `__type`, no `Message`, and no `x-amzn-query-error` header.
- Why: a client that creates a configuration against a mistyped or already-deleted resource gets a success it must not get. It then believes metrics collection is configured for a resource that has none, and never runs its error path, so the misconfiguration surfaces later as silently missing metrics instead of an immediate 404.
- Fix: the CreateResourceMetricsConfiguration handler must resolve `ResourceArn` against emulator state for the referenced resource before writing, and raise the modeled ResourceNotFoundException (404) when it does not resolve.
- Traces: cloudwatch-resource-metrics-configuration-absent-replication-group-not-found#task#1.

Cause 2 of 3: GetResourceMetricsConfiguration returns 200 for a resource with no configuration.
- AWS: Smithy: GetResourceMetricsConfiguration takes the same @required `ResourceArn` and models only one error, `ResourceNotFoundException` (httpError 404, awsQueryError code `ResourceNotFoundException`). Reading a configuration for a resource that does not exist yields HTTP 404 with `__type` `com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException`, header `x-amzn-query-error: ResourceNotFoundException;Sender`, and message of the form `Resource with ARN '<ResourceArn>' not found` — the fixed text is `Resource with ARN '` ... `' not found` and the quoted ARN is the value echoed from the request's `ResourceArn` member (the recorded run happens to carry an ElastiCache replication-group ARN; that value is not part of the requirement).
- Emulator: returns HTTP 200 with none of `__type`, `Message`, or `x-amzn-query-error`.
- Why: a client cannot distinguish "no configuration for this resource" from "configuration present", so polling/reconciliation loops treat an unconfigured resource as configured and skip the create.
- Fix: the GetResourceMetricsConfiguration handler's lookup path must raise the modeled ResourceNotFoundException (404) with the ARN-echoing message when no configuration exists for the requested ARN, instead of serving an empty success.
- Traces: cloudwatch-resource-metrics-configuration-absent-replication-group-not-found#task#2.

Cause 3 of 3: an ARN with no resource-type segment is reported as an unsupported resource type.
- AWS: Smithy: `ResourceArn` carries @pattern ^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$. For an ARN that satisfies the overall shape but whose resource section omits the resource type, AWS refuses with HTTP 400 and the message `ARN is missing resource type` (recorded response; entirely fixed text, no variable part). That is a distinct diagnosis from an ARN that does name a type CloudWatch does not support.
- Emulator: HTTP 400 with the same error type, but message `Unsupported resource type`.
- Why: the two conditions require different client remedies — supply the missing resource type versus pick a supported resource — so the wrong message sends callers and operators debugging the wrong half of the ARN.
- Fix: the CreateResourceMetricsConfiguration input validation must separate "ARN has no resource-type segment" from "resource type is not supported" and emit `ARN is missing resource type` for the former.
- Traces: cloudwatch-resource-metrics-configuration-validation-errors#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 (224 fixtures, 1331 steps, score 93.5%), service `monitoring`:

Cause 1 — fixture cloudwatch-resource-metrics-configuration-absent-replication-group-not-found, step task#1, CreateResourceMetricsConfiguration:
  expected status 404, got 200
  $.__type: missing (expected 'com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException', got None)
  $.Message: missing (expected 'Resource does not exist', got None)
  $headers.x-amzn-query-error: missing (expected 'ResourceNotFoundException;Sender', got None)

Cause 2 — fixture cloudwatch-resource-metrics-configuration-absent-replication-group-not-found, step task#2, GetResourceMetricsConfiguration:
  expected status 404, got 200
  $.__type: missing (expected 'com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException', got None)
  $.Message: missing (expected "Resource with ARN '<ResourceArn from request>' not found", got None)
  $headers.x-amzn-query-error: missing (expected 'ResourceNotFoundException;Sender', got None)

Cause 3 — fixture cloudwatch-resource-metrics-configuration-validation-errors, step task#2, CreateResourceMetricsConfiguration (status 400 on both sides):
  $.message: value_mismatch (expected 'ARN is missing resource type', got 'Unsupported resource type')

Model evidence: Smithy CreateResourceMetricsConfiguration errors = [ConflictException(409), ResourceNotFoundException(404, awsQueryError ResourceNotFoundException)]; GetResourceMetricsConfiguration errors = [ResourceNotFoundException(404)]; input member ResourceArn @required @length(20,2048) @pattern ^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$.

No open issue covers these clusters (the replay reports no owner for any of the three); a keyword search of open issues for "resource-metrics" returns nothing.

## Steps to Reproduce
1. git_clone, then replay the simparity-wire-aws-v1 wire corpus against the emulator.
2. Cause 1: replay fixture cloudwatch-resource-metrics-configuration-absent-replication-group-not-found step task#1 — CreateResourceMetricsConfiguration with a well-formed ResourceArn naming a resource that was never created. Observe HTTP 200 instead of 404 ResourceNotFoundException 'Resource does not exist'.
3. Cause 2: replay the same fixture step task#2 — GetResourceMetricsConfiguration for that same ARN. Observe HTTP 200 instead of 404 ResourceNotFoundException "Resource with ARN '<arn>' not found".
4. Cause 3: replay fixture cloudwatch-resource-metrics-configuration-validation-errors step task#2 — CreateResourceMetricsConfiguration with an ARN whose resource section omits the resource type. Observe message 'Unsupported resource type' instead of 'ARN is missing resource type'.
5. Re-replay all three fixture/steps after the fix; all must pass.
