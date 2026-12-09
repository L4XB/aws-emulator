Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.default-api-key-source-reads-header-and-refuses-query-string-key apigateway.usage-plan-key-association-admits-the-key-and-removal-withdraws-it apigateway.api-key-second-usage-plan-on-same-stage-rejected apigateway.api-key-in-a-second-usage-plan-for-the-same-stage-rejected apigateway.import-api-keys-row-naming-two-plans-on-one-stage-rejected apigateway.update-usage-plan-add-stage-already-reached-by-its-key-rejected apigateway.api-key-value-past-128-characters-rejected-while-128-authorizes apigateway.create-api-key-name-over-1024-characters-rejected apigateway.usage-plan-method-throttle-applies-to-its-method-only
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.default-api-key-source-reads-header-and-refuses-query-string-key|run#20|AssertionError|assert _SIX.fullmatch(plan_id), f"CreateUsagePlan minted an id of length {len(plan_id)}"
Issue-Key: apigateway.usage-plan-key-association-admits-the-key-and-removal-withdraws-it|run#16|AssertionError|assert _PLAN_ID.fullmatch(plan_id), f"CreateUsagePlan minted an id of length {len(plan_id)}"
Issue-Key: apigateway.api-key-second-usage-plan-on-same-stage-rejected|_plan#14|AssertionError|assert _SHORT_ID.fullmatch(plan_id), f"usage plan id has an unexpected shape ({len(plan_id)} chars)"
Issue-Key: apigateway.api-key-in-a-second-usage-plan-for-the-same-stage-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigateway.import-api-keys-row-naming-two-plans-on-one-stage-rejected|_refused#17|AssertionError|raise AssertionError(f"expected the import to be refused, but it returned {out!r}")
Issue-Key: apigateway.update-usage-plan-add-stage-already-reached-by-its-key-rejected|_rejection#17|AssertionError|raise AssertionError(f"expected the update to be refused, but it returned {got!r}")
Issue-Key: apigateway.api-key-value-past-128-characters-rejected-while-128-authorizes|_key_refusal#25|AssertionError|raise AssertionError(
Issue-Key: api-gateway|CreateApiKey|BadRequestException
Issue-Key: apigateway.usage-plan-method-throttle-applies-to-its-method-only|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway usage plans and API keys: 5 causes — 10-character usage plan ids, a key admitted to two plans on one stage, no value/name length bounds, and a throttle on a method the stage does not have

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUsagePlan

## Description
FIVE net-new causes on the usage-plan / API-key control plane. All five must be closed before this issue is submitted; each names its own failing checks.

Cause 1 of 5: CreateUsagePlan mints a 10-character id where AWS mints a 6-character one.
AWS: Smithy CreateUsagePlan — POST /usageplans, success 201, output UsagePlan.id: String. Recorded behaviour: a usage plan id matches [a-z0-9]{6} (6 characters), unlike REST API ids and API key ids, which are 10 characters; three independent checks assert the 6-character form.
Emulator: answers an id of length 10 for CreateUsagePlan, so every plan id is mis-shaped.
Why: plan ids are embedded in ARNs, policies and client fixtures; a client that validates or builds the documented shape (or that length-checks before putting the id into an ARN pattern like arn:aws:apigateway:<region>::/usageplans/<id>) rejects or mis-builds every plan the emulator mints.
Fix: the id minting used by the CreateUsagePlan handler/state — mint usage plan ids in the 6-character [a-z0-9] form (API keys and REST APIs keep their 10-character form).
Traces: apigateway.default-api-key-source-reads-header-and-refuses-query-string-key, apigateway.usage-plan-key-association-admits-the-key-and-removal-withdraws-it, apigateway.api-key-second-usage-plan-on-same-stage-rejected.

Cause 2 of 5: an API key is allowed to reach one API stage through two usage plans — CreateUsagePlanKey, ImportApiKeys and UpdateUsagePlan all accept the overlap AWS refuses.
AWS: an API key may be associated with at most one usage plan per API stage. Each of the three write paths refuses the overlap with a 4xx ClientError (CreateUsagePlanKey/UpdateUsagePlan: ConflictException/BadRequestException are modeled on both; ImportApiKeys reports the offending row), and state is left unchanged.
Emulator: all three succeed — CreateUsagePlanKey answers 201 with the key, ImportApiKeys answers 201 with ids and no warnings, and UpdateUsagePlan answers 200 with the second apiStages entry added, so a key ends up metered by two plans on one stage.
Why: this is the invariant that makes metering deterministic. With two plans on one stage the quota/throttle a request is counted against is undefined; a client built on the emulator ships a configuration AWS refuses outright, and negative tests invert.
Fix: a shared check in the usage-plan-key association path — on CreateUsagePlanKey, ImportApiKeys row handling and UpdateUsagePlan's apiStages add, reject when the key already reaches any (apiId, stage) pair of the target plan through another plan, and commit nothing.
Traces: apigateway.api-key-in-a-second-usage-plan-for-the-same-stage-rejected, apigateway.import-api-keys-row-naming-two-plans-on-one-stage-rejected, apigateway.update-usage-plan-add-stage-already-reached-by-its-key-rejected.

Cause 3 of 5: CreateApiKey stores a key whose value is longer than 128 characters.
AWS: Smithy CreateApiKey — POST /apikeys, success 201, input value: String, error BadRequestException 400. An explicit value is bounded at 128 characters; a longer value is refused 400 and no key is created, while a 128-character value is accepted and authorizes at the stage.
Emulator: accepts the over-long value and stores a key with it (the check reports the call stored a key instead of refusing).
Why: the bound is what keeps a caller-supplied key usable as an x-api-key header value; accepting a longer one produces a key that real AWS would never have issued, and the negative test that protects against over-long values passes wrongly.
Fix: CreateApiKey's value validation — enforce the 128-character maximum with BadRequestException 400 before the key is written.
Traces: apigateway.api-key-value-past-128-characters-rejected-while-128-authorizes.

Cause 4 of 5: CreateApiKey refuses a name AWS accepts — the emulator's name limit is 512 characters instead of 1024.
AWS: CreateApiKey input name: String; a 1024-character name is accepted (the limit this check probes is above 1024, which is what is refused). Recorded behaviour: the 1024-character name creates the key.
Emulator: answers 400 BadRequestException 'name may be at most 512 characters, got 1024' — an invented sentence and the wrong bound, so a legitimate create is refused.
Why: a refusal where AWS succeeds breaks any caller that uses long descriptive key names; worse, the emulator's own message states a limit AWS does not have, so a developer 'fixes' their client to a wrong bound.
Fix: CreateApiKey's name validation — raise the bound to AWS's (names up to 1024 characters accepted) and only refuse beyond it, with AWS's wording for that refusal rather than the emulator-composed sentence.
Traces: apigateway.create-api-key-name-over-1024-characters-rejected.

Cause 5 of 5: CreateUsagePlan accepts a method-level throttle keyed on a method the plan's API stage does not have.
AWS: CreateUsagePlan input apiStages[].throttle is a map keyed '<resource-path>/<HTTP method>'; a key naming a method that does not exist on the referenced API is refused with a 4xx BadRequestException and no plan is created.
Emulator: answers 201 and stores the plan with throttle {'/missing/GET': {burstLimit, rateLimit}}.
Why: the per-method throttle silently never applies, so a caller believes a method is rate-limited when nothing is. The refusal is the only signal that the key was mistyped.
Fix: CreateUsagePlan's (and UpdateUsagePlan's patch path's) apiStages throttle validation — resolve each '<path>/<method>' key against the API's methods and refuse unknown keys with BadRequestException 400 before committing.
Traces: apigateway.usage-plan-method-throttle-applies-to-its-method-only.

Related but NOT covering: open issue 20261130T050522Z-apigateway-accepts-control-plane-requests-aws-refuses-so.md bundles six other missing control-plane validations (import failOnWarnings, mapping-expression sources, stage-variable key length, REQUEST-authorizer TTL, securityPolicy, DeleteRestApi 404); none of the five causes here appear in it, and none of these checks is reported as owned.

## Evidence
Behavioral suite, all checks listed under '### apigateway', none 'ALREADY FILED' or 'OWNED by'.

Cause 1: [mismatch] apigateway.default-api-key-source-reads-header-and-refuses-query-string-key — assert _SIX.fullmatch(plan_id) -> 'CreateUsagePlan minted an id of length 10'; [mismatch] apigateway.usage-plan-key-association-admits-the-key-and-removal-withdraws-it — same assertion, same length 10; [mismatch] apigateway.api-key-second-usage-plan-on-same-stage-rejected — 'usage plan id has an unexpected shape (10 chars)'. The same checks accept 10-character REST API and API-key ids, so only the usage plan id shape is at stake.

Cause 2: [mismatch] apigateway.api-key-in-a-second-usage-plan-for-the-same-stage-rejected — CreateUsagePlanKey 'expected a refusal, but the call succeeded: {HTTPStatusCode 201, id <key-id>, type API_KEY, value <value>, name <name>}'; [mismatch] apigateway.import-api-keys-row-naming-two-plans-on-one-stage-rejected — 'expected the import to be refused, but it returned {HTTPStatusCode 201, ids [<id>], warnings []}'; [mismatch] apigateway.update-usage-plan-add-stage-already-reached-by-its-key-rejected — 'expected the update to be refused, but it returned {HTTPStatusCode 200, apiStages [{apiId <id>, stage blue}, {apiId <id>, stage red}]}'. Ids/values are per-run.

Cause 3: [mismatch] apigateway.api-key-value-past-128-characters-rejected-while-128-authorizes — 'CreateApiKey was expected to be refused but stored a key with a 128-character value' (the over-128 value was accepted).

Cause 4: [error] apigateway.create-api-key-name-over-1024-characters-rejected — botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateApiKey operation: name may be at most 512 characters, got 1024.

Cause 5: [mismatch] apigateway.usage-plan-method-throttle-applies-to-its-method-only — 'expected a refusal, the call succeeded: {HTTPStatusCode 201, apiStages [{apiId <id>, stage metered, throttle {'/missing/GET': {burstLimit 1, rateLimit 1.0}}}]}'.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: CreateUsagePlan(name, apiStages=[{apiId, stage}]). Expect id matching [a-z0-9]{6}; actual a 10-character id.
3. Cause 2: create one API key and two usage plans that both include the same apiId+stage. CreateUsagePlanKey the key into both (expect the second refused); ImportApiKeys with a CSV row naming both plans for one stage (expect refused); UpdateUsagePlan adding a stage already reached by the key through its other plan (expect refused). All three are accepted.
4. Cause 3: CreateApiKey(value=<129+ characters>, enabled=True). Expect 400 BadRequestException and no key; actual the key is stored.
5. Cause 4: CreateApiKey(name=<1024 characters>). Expect success; actual 400 'name may be at most 512 characters, got 1024'.
6. Cause 5: CreateUsagePlan with apiStages[0].throttle={'/missing/GET': {...}} on an API that has no /missing resource. Expect 400; actual 201 with the throttle stored.
