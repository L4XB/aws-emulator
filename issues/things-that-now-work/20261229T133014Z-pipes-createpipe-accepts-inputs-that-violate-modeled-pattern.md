Issue-Source: trace-sweep-divergence
Issue-Trace: pipes-create-pipe-description-line-terminator-grammar
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pipes-create-pipe-description-line-terminator-grammar pipes-create-pipe-event-bus-source-pattern-is-searched-unanchored pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes|CreatePipe|4xx->2xx|$.__type
Issue-Key: pipes|CreatePipe|4xx->2xx|$.message
Issue-Key: pipes|CreatePipe|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: pipes|CreatePipe|4xx->2xx|status
Issue-Key: pipes|DescribePipe|4xx->2xx|$.__type
Issue-Key: pipes|DescribePipe|4xx->2xx|$.message
Issue-Key: pipes|DescribePipe|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: e93b2fbe652c22db6c6861b1d10559dcccb68c97

# pipes: CreatePipe accepts inputs that violate modeled pattern and length constraints

> _Note: this issue was identified against the code base at commit `e93b2fbe652c22db6c6861b1d10559dcccb68c97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Two root causes, one shared fault: CreatePipe's input validation never applies the @pattern (and, for one member, @length) constraints the pipes model puts on its string members, so a request AWS refuses with HTTP 400 is accepted with HTTP 200 and a pipe is actually created — and because the pipe exists, the follow-up DescribePipe that AWS answers 404 for is answered 200. Both causes must be closed before this issue is submitted.

Cause 1 of 2: CreatePipe returns 200 instead of a 400 ValidationException for a value that fails its member's modeled regular expression or length bound.
AWS: Smithy com.amazonaws.pipes#CreatePipe models ValidationException (httpError 400, members message + fieldList) and every refusable string member carries a constraint — CreatePipe.Description targets PipeDescription (@length min 0 max 512, @pattern "^.*$", @sensitive); CreatePipe.Source targets ArnOrUrl (@length min 1 max 1600, @pattern "^smk://...|arn:(aws[a-zA-Z0-9-]*):...$"); the Kafka SASL/SCRAM credential members target SecretManagerArn (@length min 1 max 1600, @pattern "^(^arn:aws([a-z]|\\-)*:secretsmanager:...:secret:.+)$"). A value that does not satisfy its member's @pattern is refused with HTTP 400, __type ValidationException, the x-amzn-errortype header set to the same code, and the constraint-engine regex message `[ECMA 262 regex "<pattern>" does not match input string "<value>"]` — fixed text `[ECMA 262 regex "`, `" does not match input string "`, `"]`, where <pattern> is the member's modeled @pattern verbatim and <value> is the rejected value from the request. Note the ECMA-262 semantics the recorded corpus exercises: `.` does not match a line terminator, so a Description containing CR or LF fails `^.*$`; and the pattern is applied as an unanchored search, so a Source whose body merely CONTAINS a well-formed ARN is a distinct accept/reject case the recording also pins. The same path refuses a SecretManagerArn over its @length max.
Emulator: returns HTTP 200 with a normal CreatePipeResponse and persists the pipe. The 400 body is absent entirely — status 200, $.__type missing, $.message missing, and the x-amzn-errortype response header missing.
Why: a client relying on AWS to reject malformed input gets a pipe it never should have been able to create. Nothing surfaces the bad Description, Source or secret ARN at create time, so the failure moves to the pipe's runtime where it is unattributable, and negative-path test suites that assert a 400 pass vacuously against the emulator.
Fix: CreatePipe's input validation — the @pattern and @length constraints on Description, Source/ArnOrUrl and the SourceParameters SASL/SCRAM SecretManagerArn members must be graded before the pipe is admitted to state, with the regex compiled under ECMA-262 semantics (no DOTALL, unanchored search) and the refusal serialized as a 400 ValidationException carrying both the __type body member and the x-amzn-errortype header. The open issue 20261218T201616Z-pipes-validation-refusals-carry-generic-constraint-engine-text.md covers the WORDING of refusals that the emulator does produce; it does not cover these members, which the emulator does not refuse at all, and it does not carry this fixture step's replay key.
Traces: pipes-create-pipe-description-line-terminator-grammar#task#5 and #task#7, pipes-create-pipe-event-bus-source-pattern-is-searched-unanchored#task#1 and #task#2, pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar#task#3 and #task#5, pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#3 and #task#5.

Cause 2 of 2: DescribePipe returns 200 for a pipe name that does not exist instead of a 404 NotFoundException.
AWS: Smithy com.amazonaws.pipes#DescribePipe models NotFoundException (httpError 404, member message, documented as "An entity that you specified does not exist."). Describing a name with no pipe behind it is answered HTTP 404 with __type NotFoundException and the message `Pipe <name> does not exist.` — fixed text `Pipe ` and ` does not exist.`, with <name> the Name path label from the request (the recorded run's `sim2real-probe-pdcr-c9828251` is one request's value filling that template, not part of it).
Emulator: answers HTTP 200 with a full DescribePipe payload; $.__type and $.message are both missing. In the recorded scenarios the pipe exists only because the preceding CreatePipe was wrongly accepted (Cause 1), so fixing Cause 1 is necessary but not sufficient — the not-found branch itself is what the recording pins, and it must answer 404 for any absent name.
Why: a client that probes for a pipe before creating it, or that treats NotFoundException as "safe to create", is told the pipe exists; delete-then-verify and create-if-absent flows both take the wrong branch, and no client-side error handling for the modeled 404 is ever reachable.
Fix: the DescribePipe handler's state lookup — a miss in the pipe store must raise the modeled NotFoundException (404, __type NotFoundException, the `Pipe <name> does not exist.` message) rather than falling through to a success response.
Traces: pipes-create-pipe-description-line-terminator-grammar#task#6 and #task#8, pipes-create-pipe-event-bus-source-pattern-is-searched-unanchored#task#5 and #task#6, pipes-create-pipe-kafka-sasl-scram-256-secret-arn-grammar#task#4 and #task#6, pipes-create-pipe-kafka-sasl-scram-512-secret-arn-length-bound#task#4 and #task#6.

## Evidence
Cause 1 — CreatePipe with Description containing a carriage return (fixture pipes-create-pipe-description-line-terminator-grammar, step task#5): expected status 400 with $.__type 'ValidationException', $.message '[ECMA 262 regex "^.*$" does not match input string "nightly relay\rretry lane"]' and a shaped x-amzn-errortype header; got status 200, $.__type missing, $.message missing, x-amzn-errortype missing. Cluster divergence_key service=pipes|CreatePipe|status=400->200|keys=$.__type,$.message,$headers.x-amzn-errortype,status covers 8 steps across 4 fixtures (Description line terminators, unanchored Source ARN search, SASL/SCRAM-256 secret ARN grammar, SASL/SCRAM-512 secret ARN length).

Cause 2 — DescribePipe on the name whose CreatePipe AWS refused (fixture pipes-create-pipe-description-line-terminator-grammar, step task#6): expected status 404 with $.__type 'NotFoundException' and $.message 'Pipe <name> does not exist.'; got status 200 with a populated pipe description and no error members. Cluster divergence_key service=pipes|DescribePipe|status=404->200|keys=$.__type,$.message,status covers 8 steps across the same 4 fixtures.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: call CreatePipe with a Description containing a CR or LF (e.g. "nightly relay\rretry lane"); expect HTTP 400 ValidationException with the ECMA-262 regex message, observe HTTP 200 and a created pipe. Repeat with a Source whose value only contains an ARN substring, and with a Kafka SourceParameters SASL/SCRAM secret ARN that violates SecretManagerArn's @pattern and then its @length max 1600.
3. Cause 2: call DescribePipe with a Name that was never created; expect HTTP 404 NotFoundException with message 'Pipe <name> does not exist.', observe HTTP 200 with a pipe payload.
4. Re-replay fixture pipes-create-pipe-description-line-terminator-grammar step task#5 plus every fixture#step listed in trace_ids.
