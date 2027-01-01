Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.timeout-bounds-rejected-and-accepted lambda.durable-config-defaults-and-partial-update lambda.image-settings-at-documented-16kb-quota-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.timeout-bounds-rejected-and-accepted|_error#25|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {str(result)[:400]}")
Issue-Key: lambda.durable-config-defaults-and-partial-update|run#8|AssertionError|assert created["Timeout"] == 900, (
Issue-Key: lambda.image-settings-at-documented-16kb-quota-rejected|run#8|AssertionError|assert re.fullmatch(uri_form, repo_uri), f"CreateRepository returned URI {repo_uri!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 7b569a558dfe221c74e6dae1391b217231c81993

# lambda: 3 net-new causes — CreateFunction accepts Timeout one second over the 900 s ceiling, a DurableConfig function's Timeout defaults to 1800, and ECR CreateRepository publishes repositoryUri as a bare host:port

> _Note: this issue was identified against the code base at commit `7b569a558dfe221c74e6dae1391b217231c81993`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunction

## Description
Three independent root causes found by the behavioral replay under the `lambda` service heading. They are NOT one defect: cause 1 is an unenforced upper bound on CreateFunction/UpdateFunctionConfiguration input validation, cause 2 is a wrong default applied when DurableConfig is supplied, cause 3 is the ECR repository serializer that the image-packaging check depends on. All three must be closed before this issue is submitted.

=== Cause 1 of 3: CreateFunction accepts Timeout=901 instead of refusing it ===
Failing check: lambda.timeout-bounds-rejected-and-accepted
AWS: Smithy com.amazonaws.lambda#Timeout is an integer with range {min: 1, max: 5400} — that is the model's outer bound, not the per-function ceiling. Recorded behavior only for the ceiling itself: for an ordinary (non-durable) function the service enforces the documented 900 s (15 minute) maximum and refuses one second past it. The refusal is HTTP 400, error code `ValidationException`, message:
  `Value '<timeout>' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900`
Fixed text = everything but `<timeout>`; the only variable part is the out-of-range value copied from the request, and `900` is the rule (the ceiling), not a recorded sample. Note the asymmetry AWS actually exhibits and which this check pins: the UPPER-bound message carries NO `N validation error(s) detected:` prefix, while the LOWER-bound refusal does —
  `1 validation error detected: Value '<timeout>' at 'timeout' failed to satisfy constraint: Member must have value greater than or equal to 1`.
A refused create must also leave nothing behind: a following GetFunctionConfiguration on that name must answer `ResourceNotFoundException`. The same two values must be refused by UpdateFunctionConfiguration on a live function, with the same codes and messages, and must leave the stored Timeout unchanged.
Emulator: CreateFunction with Timeout=901 is ACCEPTED — the replay records HTTPStatusCode 201 with a full CreateFunction response body (FunctionName/FunctionArn present), so the function is created. The floor refusal (Timeout=0) passed, so only the ceiling is unenforced; the emulator appears to be validating against the model's 5400 outer bound rather than the 900 s service ceiling. Because the call succeeded the check aborted, so the UpdateFunctionConfiguration legs were never reached and are unverified.
Why: a client that relies on Lambda rejecting an out-of-range timeout gets a function real AWS would never create, and code that catches ValidationException to surface a configuration error to its user sees a success instead. Any tooling that round-trips this function against real AWS later fails at deploy time rather than at validation time.
Fix: the Timeout range validation in the CreateFunction and UpdateFunctionConfiguration handlers' input validation for the lambda service — the 900 s ceiling and the two distinct message forms (prefixed for the floor, unprefixed for the ceiling), plus the guarantee that a refused create persists nothing.

=== Cause 2 of 3: a function created with DurableConfig reports Timeout 1800 instead of the 900 s default ===
Failing check: lambda.durable-config-defaults-and-partial-update
AWS: recorded behavior only — CreateFunction with `DurableConfig={"ExecutionTimeout": N}` and no explicit `Timeout` reports `Timeout` = 900, the per-invocation cap. Smithy context: DurableConfig.ExecutionTimeout range {min: 1, max: 31622400} (the whole execution) is a different quantity from the function's own Timeout range {min: 1, max: 5400}; DurableConfig.RetentionPeriodInDays range {min: 1, max: 90} and defaults to 14 when omitted.
Emulator: `AssertionError: a durable function's own Timeout should default to the 900s (15 minute) cap, got 1800` — CreateFunction echoes Timeout 1800. The ExecutionTimeout echo and the RetentionPeriodInDays=14 default assertions ahead of it passed; everything after (the partial DurableConfig update that must keep unsupplied members, the GetFunctionConfiguration read-back, and the rule that a function created with no DurableConfig reports DurableConfig as absent rather than {}) was never reached and is unverified.
Why: a caller reading back the per-invocation timeout of a durable function is told each step may run 30 minutes when the service caps it at 15, so retry/deadline budgets computed from the response are wrong by 2x.
Fix: the DurableConfig defaulting path in the CreateFunction handler / function-configuration state for the lambda service — default the function's own Timeout to 900 when DurableConfig is supplied and Timeout is omitted.

=== Cause 3 of 3: ECR CreateRepository publishes Repository.repositoryUri as the emulator's bare host:port ===
Failing check: lambda.image-settings-at-documented-16kb-quota-rejected (listed under the `lambda` heading; the diverging call is ECR CreateRepository, which this Lambda image-packaging check makes first)
AWS: recorded behavior only (the Smithy doc for Repository.repositoryUri says only "The URI for the repository. You can use this URI for container image push and pull operations."). The URI AWS returns is always `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>` — the registry authority is derived from the account id and the region; only the DNS suffix varies by partition. The check asserts exactly that shape: `<account>\.dkr\.ecr\.<region>\.[^/]+/<repositoryName>`.
Emulator: `AssertionError: CreateRepository returned URI '127.0.0.1:39821/sim2real-behav-imgcfg-<id>'` — a bare host:port with no `<accountId>.dkr.ecr.<region>.` registry authority at all. The host and port themselves are per-environment and are NOT the requirement; the missing account/region registry authority is. Because the assertion is the check's first step, nothing it exists to verify (CreateFunction refusing a 16 KB ImageConfig with `The size of Image Config cannot exceed 4k bytes`, and a 1 KB ImageConfig being stored verbatim) was exercised.
Why: every image URI a client composes from repositoryUri (`<uri>@<digest>`) then names no registry, so PackageType=Image functions cannot be created from a repository this emulator minted, and any consumer parsing the account id or region out of the URI fails.
Related open issues describing the same emulator behavior under other replay keys — none of them owns this check, so this cause is filed here and should be closed together with them: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md, 20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md, 20270101T084947Z-ecr-ecs-logs-createrepository-serves-repository-repositoryuri-as.md, 20261230T032802Z-cloudformation-ecr-lambda-sqs-a-stack-published-repositoryuri.md.
Fix: the repositoryUri serializer for ECR's CreateRepository/DescribeRepositories responses — compose the registry authority from the caller's account id and region rather than echoing the listener's host:port.

## Evidence
Cause 1 — lambda.timeout-bounds-rejected-and-accepted:
  Expected: HTTP 400 ValidationException, message `Value '901' at 'timeout' failed to satisfy constraint: Member must have value less than or equal to 900`, and a following GetFunctionConfiguration answering ResourceNotFoundException.
  Actual: `AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 201 ...}, 'FunctionName': 'sim2real-behav-timeout-high-<id>', 'FunctionArn': 'arn:aws:lambda:us-west-2: ...` (check_lambda_timeout_bounds_rejected_and_accepted.py line 80, via _error() line 132). The Timeout=0 floor refusal immediately above it passed.

Cause 2 — lambda.durable-config-defaults-and-partial-update:
  Expected: CreateFunction(DurableConfig={'ExecutionTimeout': 3600}) echoes Timeout 900.
  Actual: `AssertionError: a durable function's own Timeout should default to the 900s (15 minute) cap, got 1800` (check_lambda_durable_config_defaults_and_partial_update.py line 108). DurableConfig.ExecutionTimeout==3600 and DurableConfig.RetentionPeriodInDays==14 both read back correctly.

Cause 3 — lambda.image-settings-at-documented-16kb-quota-rejected:
  Expected: Repository.repositoryUri fullmatching `<account>.dkr.ecr.<region>.<suffix>/<repositoryName>`.
  Actual: `AssertionError: CreateRepository returned URI '127.0.0.1:39821/sim2real-behav-imgcfg-bc2d9d8dba0b'` (check_lambda_image_settings_at_documented_16kb_quota_rejected.py line 181). Host/port are per-run; the absent `<accountId>.dkr.ecr.<region>.` authority is the divergence.

## Steps to Reproduce
Cause 1: create an execution role, then call lambda CreateFunction with Runtime=python3.13, a valid ZipFile and Timeout=901 (disable botocore client-side parameter validation so the value reaches the service). Expect HTTP 400 ValidationException with the unprefixed `less than or equal to 900` message and no function created; the emulator answers 201 and creates it. Repeat with Timeout=0 to see the correctly-refused floor, and with UpdateFunctionConfiguration(Timeout=0 / 901) on a live function to confirm both update legs.

Cause 2: call lambda CreateFunction with MemorySize=256, no Timeout, and DurableConfig={'ExecutionTimeout': 3600}. Read Timeout from the response: AWS reports 900, the emulator reports 1800. Then call UpdateFunctionConfiguration with DurableConfig={'RetentionPeriodInDays': 7} and confirm ExecutionTimeout stays 3600, and that a function created with no DurableConfig reports DurableConfig absent (not {}).

Cause 3: call ecr CreateRepository(repositoryName=<lowercase name>) and read repository.repositoryUri. AWS returns `<accountId>.dkr.ecr.<region>.amazonaws.com/<name>`; the emulator returns `<host>:<port>/<name>`. Then try to build `<repositoryUri>@<digest>` and create a PackageType=Image function from it.
