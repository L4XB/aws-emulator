Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateHarnessEndpoint|2xx->4xx|$.endpoint
Issue-Key: bedrock-agentcore-control|CreateHarnessEndpoint|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->4xx|$.harness
Issue-Key: bedrock-agentcore-control|GetHarness|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|CreateHarnessEndpoint|4xx->4xx|$.message
Issue-Key: bedrock-agentcore-control|CreateHarnessEndpoint|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore-control|CreateHarnessEndpoint|4xx->4xx|status
Issue-Key: bedrock-agentcore-control|GetHarnessEndpoint|2xx->4xx|$
Issue-Key: bedrock-agentcore-control|GetHarnessEndpoint|2xx->4xx|$.endpoint
Issue-Key: bedrock-agentcore-control|GetHarnessEndpoint|2xx->4xx|$.endpoint.status
Issue-Key: bedrock-agentcore-control|GetHarnessEndpoint|2xx->4xx|status
Issue-Key: bedrock-agentcore-control|DeleteHarnessEndpoint|2xx->4xx|$.endpoint
Issue-Key: bedrock-agentcore-control|DeleteHarnessEndpoint|2xx->4xx|status
Issue-Commit: 457cf64e1bf9bb740504a580680eecf9f9caff1d

# Harness endpoints cannot be created or read and versioned harness reads answer 404

> _Note: this issue was identified against the code base at commit `457cf64e1bf9bb740504a580680eecf9f9caff1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHarnessEndpoint

## Description
5 causes. The harness endpoint sub-resource is unreachable and the harness version query parameter is not honoured: every step of the version/endpoint lifecycle answers 404 ResourceNotFoundException for a harness that exists. The shared fault is that the harness state keys resources by harness id only — it holds no endpoint collection and no per-version snapshots — so each handler falls through to not-found.

Cause 1 of 5: CreateHarnessEndpoint on an existing harness answers 404.
AWS: Smithy: CreateHarnessEndpoint is POST /harnesses/{harnessId}/endpoints with http code 201 and output endpoint: HarnessEndpoint (required). The recording shows 201 with an endpoint whose arn is `arn:aws:bedrock-agentcore:<region>:<account>:harness/<harnessId>/harness-endpoint/<endpointName>`, status CREATING, targetVersion as supplied, and harnessId/harnessName/endpointName/description echoed.
Emulator: 404 with x-amzn-errortype ResourceNotFoundException and no $.endpoint, for the harness it had just created and returned READY.
Why: a client cannot create a stable named endpoint, so there is no invocation target that survives a harness version bump — the whole endpoint-based invocation model is unavailable.
Fix: the CreateHarnessEndpoint handler and the harness state (an endpoint collection keyed under the harness).
Traces: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#9.

Cause 2 of 5: GetHarness with harnessVersion answers 404 instead of the pinned version.
AWS: Smithy: GetHarness accepts harnessVersion as an @httpQuery parameter (HarnessVersion, pattern ^([1-9][0-9]{0,4})$) and returns 200 with the harness at that version.
Emulator: 404 with no $.harness for a version that exists (the harness itself reads 200 without the parameter).
Why: a client cannot read a prior harness version, so it cannot diff or roll back.
Fix: the GetHarness handler (honour harnessVersion) and per-version harness state.
Traces: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#7.

Cause 3 of 5: CreateHarnessEndpoint with an unknown targetVersion answers the wrong error.
AWS: the recording shows 400 with the message "Version 9 not found for harness <harnessId>." — fixed text "Version ", the requested version number, " not found for harness ", the harness id from the request path, and a terminating period. CreateHarnessEndpoint models both ValidationException (400) and ResourceNotFoundException (404); AWS classifies an unknown targetVersion as the former because the harness itself exists.
Emulator: 404 ResourceNotFoundException with "Agent with name <harnessId> not found." — it reports the harness as absent and names it an "Agent".
Why: a client branching on 400-vs-404 retries endpoint creation against a harness it believes was deleted, instead of correcting the version it asked for.
Fix: the CreateHarnessEndpoint handler's validation of targetVersion against the harness's known versions.
Traces: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#8.

Cause 4 of 5: GetHarnessEndpoint answers 404 and never reaches READY.
AWS: Smithy: GetHarnessEndpoint returns 200 with HarnessEndpoint; the recording shows the endpoint settling at status READY with liveVersion set to the pinned version.
Emulator: 404 ResourceNotFoundException ("Endpoint <endpointName> not found for harness <harnessId>.") for 37 poll attempts until the 180s poll cap, so $.endpoint.status never becomes READY.
Why: a client that waits for the endpoint to become READY before invoking blocks until its own timeout.
Fix: the GetHarnessEndpoint handler and the endpoint state/lifecycle (CREATING -> READY).
Traces: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#10.

Cause 5 of 5: DeleteHarnessEndpoint answers 404.
AWS: the recording shows 200 returning the endpoint with status DELETING.
Emulator: 404 with no $.endpoint.
Why: a client cannot tear down an endpoint, and cleanup scripts fail.
Fix: the DeleteHarnessEndpoint handler and the endpoint state.
Traces: bedrock-agentcore-control-harness-version-and-endpoint-lifecycle#task#12.

## Evidence
Replay of simparity-wire-aws-v1, fixture bedrock-agentcore-control-harness-version-and-endpoint-lifecycle. task#9 CreateHarnessEndpoint: `status: expected 201, got 404` and `$.endpoint: missing (expected {... 'status': 'CREATING', 'targetVersion': '1' ...}, got None)`. task#7 GetHarness?harnessVersion=...: `status: expected 200, got 404`, `$.harness: missing`. task#8 CreateHarnessEndpoint: `status: expected 400, got 404`; `$.message: value_mismatch (expected 'Version 9 not found for harness <harnessId>.', got 'Agent with name <harnessId> not found.')`; `x-amzn-errortype` ResourceNotFoundException. task#10 GetHarnessEndpoint: `status: expected 200, got 404`, `$.endpoint.status: poll: not in ['READY'] after 37 attempt(s)`, body `{'__type': 'ResourceNotFoundException', 'message': 'Endpoint <endpointName> not found for harness <harnessId>.'}`. task#12 DeleteHarnessEndpoint: `status: expected 200, got 404`, `$.endpoint: missing (expected {... 'status': 'DELETING' ...})`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay bedrock-agentcore-control-harness-version-and-endpoint-lifecycle through task#6 so a READY harness exists.
3. Step task#7: GET /harnesses/{harnessId}?harnessVersion=1 answers 404.
4. Step task#8: POST /harnesses/{harnessId}/endpoints with targetVersion 9 answers 404 ResourceNotFoundException instead of 400 ValidationException.
5. Step task#9: POST /harnesses/{harnessId}/endpoints with a valid version answers 404 instead of 201.
6. Steps task#10 and task#12: GetHarnessEndpoint and DeleteHarnessEndpoint answer 404.
