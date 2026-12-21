Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-session-resume-then-terminate-on-own-node
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-session-resume-then-terminate-on-own-node
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b

# ssm Session Manager StreamUrl announces an unreachable authority and a non-session data-channel path (2 causes)

> _Note: this issue was identified against the code base at commit `a2498ad83e7e296b1b2bd956eddf10c0ddb7eb0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
StartSession and ResumeSession both build StreamUrl from a hard-wired loopback authority and a synthetic channel name, so the URL neither points at the endpoint the caller reached nor names the session it belongs to. Both causes are one fault in how the response's StreamUrl is composed.

Cause 1 of 2 — StartSession (fixture ssm-session-resume-then-terminate-on-own-node, step task#15).
AWS: Smithy: StartSession output members SessionId (@length 1..96), TokenValue (@length 0..300) and StreamUrl; the member is documented as the URL back to SSM Agent on the managed node that the Session Manager client uses to send commands and receive output. The recorded value itself is masked in the corpus ('<shaped-not-asserted>'), so the literal URL is recorded behavior only and is NOT a requirement — what IS required is its shape: the authority must be an endpoint the caller can actually reach (on AWS, the regional ssmmessages endpoint; for an emulator, the host:port the request arrived on and the data listener serves), and the data-channel path segment must be the SessionId this same response returns, with the role/stream query AWS attaches. Per-run values (host, port, generated session id) fill that template; they are not part of it.
Emulator: HTTP 200 with StreamUrl 'wss://127.0.0.1:46653/v1/data-channel/emulator-79d55914-5d2b-41e0-b9d9-949c4a4066b6?stream=input'. Three things are wrong independently of the run-specific numbers: (a) the announced authority is a fixed loopback host and a port that is not the one the emulator is reached on — this run's data listener accepts on :43427 while the URL advertises :46653; (b) the path segment is an invented 'emulator-<uuid>' rather than the SessionId returned beside it; (c) the query is 'stream=input' rather than the role/stream-id query a Session Manager data channel carries.
Why: session-manager-plugin takes StreamUrl verbatim and opens the websocket to it. An authority the client cannot reach means no session can ever be established against the emulator, and a channel path that is not the session id makes the stream impossible to correlate with the session that ResumeSession/TerminateSession address.
Fix: the StartSession handler/serializer that composes StreamUrl — derive the authority from the endpoint the request arrived on (the same listener that accepts data-channel connections) and the path from the SessionId the response returns.
Traces: ssm-session-resume-then-terminate-on-own-node#task#15.

Cause 2 of 2 — ResumeSession (fixture ssm-session-resume-then-terminate-on-own-node, step task#16).
AWS: Smithy: ResumeSession takes SessionId (required, @length 1..96) and returns SessionId, TokenValue and StreamUrl; modeled errors DoesNotExistException (400) and InternalServerError (500). A resume reopens the data channel of the session it names, so its StreamUrl carries that session's id and a reachable authority. Recorded value masked ('<shaped-not-asserted>') — shape only, as above.
Emulator: the identical string 'wss://127.0.0.1:46653/v1/data-channel/emulator-79d55914-5d2b-41e0-b9d9-949c4a4066b6?stream=input' — the same unreachable authority and the same 'emulator-<uuid>' channel name, unrelated to the SessionId the resume was asked about.
Why: a client that resumes a session is handed a URL that neither reaches the emulator nor identifies the resumed session, so the resume cannot reconnect the stream.
Fix: the ResumeSession handler must build StreamUrl from the resumed session's own id and the reachable endpoint, through the same composition StartSession uses.
Traces: ssm-session-resume-then-terminate-on-own-node#task#16.

This is the emulator's own announcement of an address other than the one it is reached on, not a runner/network artifact. Open issue '20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md' mentions StartSession port validation; the replay reports these two clusters as owned by no open issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Summary line reports emulator_detail '/__admin/health answered 200 and the :43427 data listener accepts'.

1. fixture ssm-session-resume-then-terminate-on-own-node step task#15 — StartSession: expected_status 200, actual_status 200, verdict mismatch. detail: "$.StreamUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:46653/v1/data-channel/emulator-79d55914-5d2b-41e0-b9d9-949c4a4066b6?stream=input')".
2. fixture ssm-session-resume-then-terminate-on-own-node step task#16 — ResumeSession: expected_status 200, actual_status 200, verdict mismatch. detail: "$.StreamUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:46653/v1/data-channel/emulator-79d55914-5d2b-41e0-b9d9-949c4a4066b6?stream=input')".

Expected vs actual, as requirements rather than literals:
- expected authority: the host:port the request reached and the data channel is served on (this run: the :43427 data listener). actual: fixed 127.0.0.1:46653.
- expected path: /v1/data-channel/<SessionId returned by this same response>. actual: /v1/data-channel/emulator-<generated uuid>, unrelated to the response's SessionId.
- expected query: the role/stream-id query a Session Manager data channel carries. actual: '?stream=input'.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Observe fixture ssm-session-resume-then-terminate-on-own-node steps task#15 (StartSession) and task#16 (ResumeSession) both report a StreamUrl mismatch.
4. Equivalently: call StartSession on a registered managed node against the emulator's data endpoint, then ResumeSession with the returned SessionId, and compare each response's StreamUrl authority with the endpoint the call was made to, and its /v1/data-channel/<segment> with the SessionId in the same response.
5. Re-replay both steps after the fix; StreamUrl must name the reachable endpoint and the response's own SessionId.
