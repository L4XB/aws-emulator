Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-web-web-function-timestamps-are-rfc3339-strings
Issue-Shape-Id: com.amazonaws.lambdaweb#LambdaWeb
Issue-Key: lambda-web|GetWebFunction|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.lambdaweb#LambdaWeb
Issue-Trace-Services: com.amazonaws.lambdaweb#LambdaWeb
Issue-Commit: 5cb8800e9c4b72885be934f70f6a1ffbea5c50a6

# lambda-web GetWebFunction 404 ResourceNotFoundException message names the bare function name instead of the function ARN

> _Note: this issue was identified against the code base at commit `5cb8800e9c4b72885be934f70f6a1ffbea5c50a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWebFunction

## Description
One cause.

Cause 1 of 1 — the ResourceNotFoundException message for a missing web function identifies the resource by bare name rather than by its ARN.
AWS: Smithy: GetWebFunction declares error com.amazonaws.lambdaweb#ResourceNotFoundException (@error client, HTTP 404, @required message) — "The specified web function, revision, endpoint, or resource-based policy doesn't exist." The model does not fix the message text, so the message template is recorded behavior only: the recorded 404 body reads "The function <functionArn> does not exist.", where "The function " and " does not exist." are the fixed text and the single variable part is the function's full ARN, arn:aws:lambda:<region>:<account-id>:web-function/<functionName>, rendered even though the request addressed the function by its bare name in the {functionName} URI label. (The recording's own region, account and function name fill that template; they are not part of it.)
Emulator: the same 404 is served with message "The function <functionName> does not exist." — the bare name substituted where AWS substitutes the ARN. Status (404) and error code match; only the message's variable part diverges, and it is not a per-run value: the emulator holds the region, account id and name needed to render the ARN.
Why: the message is part of the error contract. A client that logs, matches or re-resolves the identifier out of the message gets a bare name where AWS gives an ARN, so correlation against real AWS transcripts and any message-based identification of which resource was missing breaks. The optional resourceId/resourceType members do not compensate, since the recording's signal is the message itself.
Fix: the GetWebFunction handler's not-found path (the place where the ResourceNotFoundException message is formatted) — render the function's ARN, built from the configured region, the account id and the requested functionName, rather than the requested name alone.
Traces: lambda-web-web-function-timestamps-are-rfc3339-strings#task#10.

Not covered by any open issue: replay reported owned_by empty and no stub for this cluster; the open issue 20261109T065107Z-lambda-web-deleteresourcepolicy-stale-revision-conflictexception-serves-putresourcepolicy concerns a ConflictException on DeleteResourcePolicy, not GetWebFunction's 404 message.

## Evidence
Fixture lambda-web-web-function-timestamps-are-rfc3339-strings, step task#10, operation GetWebFunction, verdict mismatch, expected status 404 / actual status 404.
  $.message: value_mismatch
    expected: 'The function arn:aws:lambda:us-west-2:000000000000:web-function/sim2real-probe-lwts-fn-b6fbcdb4 does not exist.'
    actual:   'The function sim2real-probe-lwts-fn-b6fbcdb4 does not exist.'
Fixed text: 'The function ' ... ' does not exist.'. Variable part: the function ARN arn:aws:lambda:<region>:<account-id>:web-function/<functionName>, taken from the emulator's configured region/account and the requested name. The us-west-2 / 000000000000 / sim2real-probe-lwts-fn-b6fbcdb4 values are this recording's instance of that template.
Model: GetWebFunction errors include ResourceNotFoundException (client, httpError 404) with @required message.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. replay_wire_corpus().
3. In fixture lambda-web-web-function-timestamps-are-rfc3339-strings, run step task#10: GET /2025-03-07/web-functions/{functionName} for the web function deleted earlier in the fixture.
4. The response is 404 ResourceNotFoundException as expected, but its message names the bare function name; the recorded AWS message names the function's full ARN.
