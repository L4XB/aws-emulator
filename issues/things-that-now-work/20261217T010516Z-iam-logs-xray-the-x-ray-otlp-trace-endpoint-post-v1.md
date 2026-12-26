Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__logs__xray.otlp-export-without-log-group-write-rejected iam__logs__xray.otlp-export-without-put-trace-segments-denied iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group
Issue-Key: iam__logs__xray.otlp-export-without-log-group-write-rejected|run#14|AssertionError|assert status == 200, f"control export answered {status} {kind!r}: {raw[:200]!r}"
Issue-Key: iam__logs__xray.otlp-export-without-put-trace-segments-denied|run#17|AssertionError|assert status == 200, f"control export answered {status} {kind!r}: {raw[:200]!r}"
Issue-Key: iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group|run#16|AssertionError|assert status == 200, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.xray#AWSXRay
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# The X-Ray OTLP trace endpoint POST /v1/traces is not implemented and answers 501 NotImplemented

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTraceSegments

## Description
Cause 1 of 1: the OTLP ingest endpoint `POST /v1/traces` is not served.
AWS: a SigV4-signed OTLP/HTTP export to the X-Ray OTLP endpoint `POST /v1/traces` is accepted with HTTP 200 for an authorized caller, and a caller missing xray:PutTraceSegments or the destination log group's write grant is refused with the corresponding HTTP 403 AccessDeniedException naming the missing action. Either way the endpoint exists and answers with an X-Ray/OTLP status. Recorded behavior only: this is an HTTP endpoint rather than a modeled Smithy operation, so the model states nothing about it.
Emulator: every export — the positive control as well as the denial legs — answers HTTP 501 with body `{"__type":"NotImplemented","message":"operation POST /v1/traces is not implemented in this emulator"}`. Because the control export fails, none of the authorization behavior on that endpoint can be exercised at all.
Why: any OpenTelemetry exporter pointed at the emulator's X-Ray OTLP endpoint fails outright with a 501 that no client retries or handles, and the log-group-destination header behavior (spans landing in the log group named by the request header) is unreachable.
Fix: the X-Ray OTLP ingest route — the handler for `POST /v1/traces` must be implemented, including its SigV4 authorization and the destination-log-group header handling.
Traces: iam__logs__xray.otlp-export-without-log-group-write-rejected, iam__logs__xray.otlp-export-without-put-trace-segments-denied, iam__logs__xray.otlp-signed-span-lands-in-header-named-log-group.

## Evidence
Expected (AWS): HTTP 200 for the authorized control export (and HTTP 403 AccessDeniedException for the un-granted legs).
Actual (emulator), all three checks: `AssertionError: control export answered 501 'NotImplemented': b'{"__type":"NotImplemented","message":"operation POST /v1/traces is not implemented in this emulator"}'` (and the same for the signed export).

## Steps to Reproduce
1. Build an OTLP/HTTP protobuf span payload.
2. SigV4-sign a `POST /v1/traces` request to the emulator's X-Ray endpoint with credentials that allow xray:PutTraceSegments and the destination log group's write actions.
3. Send it and observe HTTP 501 NotImplemented instead of HTTP 200.
