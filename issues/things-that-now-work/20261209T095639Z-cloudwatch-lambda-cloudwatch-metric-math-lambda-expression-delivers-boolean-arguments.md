Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__lambda.lambda-expression-beyond-twenty-parameters-rejected-nineteen-arguments-delivered-typed
Issue-Key: cloudwatch__lambda.lambda-expression-beyond-twenty-parameters-rejected-nineteen-arguments-delivered-typed|run#14|AssertionError|assert got == served, f"19 arguments: expected {served!r}, got {got!r}"
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# CloudWatch metric-math LAMBDA expression delivers boolean arguments to the function as strings

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Cause 1 of 1: the typed arguments of a LAMBDA() metric-math expression lose their JSON types.

AWS: GetMetricData with a metric-math expression that calls a Lambda-backed connector passes the expression's arguments to the function as a JSON array preserving each literal's type: strings stay strings, numbers stay numbers and booleans are the JSON literals true/false. The function receives e.g. ["arg...",true,3.25,false,42.0,"p0",...]. Recorded behaviour only (the connector payload is not in the cloudwatch Smithy model); the recorded run shows the typed array.
Emulator: the booleans arrive quoted - ["arg...","true",3.25,"false",42.0,...] - while strings and numbers are passed correctly.
Why: a connector function that type-checks its arguments (or uses a boolean directly) misbehaves or errors on the emulator while working on AWS; the 19-argument typed-delivery contract is unobservable.
Fix: the metric-math LAMBDA() argument serializer that builds the function payload - keep each argument's JSON type instead of stringifying booleans.
Traces: the failing check below.

## Evidence
Check cloudwatch__lambda.lambda-expression-beyond-twenty-parameters-rejected-nineteen-arguments-delivered-typed:

AssertionError: 19 arguments: expected ([('["arg<id>",true,3.25,false,42.0,"p0",...,"p13"]', 'Complete', [...], [7.0, 7.0, 7.0])], None), got ([('["arg<id>","true",3.25,"false",42.0,"p0",...,"p13"]', 'Complete', [...], [7.0, 7.0, 7.0])], None)

The only difference is true -> "true" and false -> "false". The arg id and the timestamps are per-run values.

## Steps to Reproduce
1. Create a Lambda-backed CloudWatch metric connector function that echoes the argument array it receives.
2. Call GetMetricData with a metric-math expression invoking it with 19 arguments including boolean literals true and false.
3. Read the arguments the function received: the booleans are quoted strings.
