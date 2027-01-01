Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-topk-with-a-by-clause-rejected logs.saved-query-parameter-without-default-left-unset-rejected logs.start-query-dollar-name-of-unsaved-query-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-topk-with-a-by-clause-rejected|run#20|AssertionError|assert (code, message) == ("MalformedQueryException", f"{_HINT}: topk ([{start},{end}])"), (
Issue-Key: logs.saved-query-parameter-without-default-left-unset-rejected|run#18|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Key: logs.start-query-dollar-name-of-unsaved-query-rejected|run#19|AssertionError|assert (code, message) == ("InvalidParameterException", expected), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 7265f4fcdff0f8a7a41c2c2fd3f5249b1eb8a956

# logs Insights StartQuery: 3 net-new causes — emulator-authored refusal messages for `topk ... by`, an unset saved-query parameter, and an undefined query definition

> _Note: this issue was identified against the code base at commit `7265f4fcdff0f8a7a41c2c2fd3f5249b1eb8a956`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Three distinct StartQuery refusal paths return the correct HTTP status (400) and the correct modelled error code, but carry an emulator-authored message instead of the text CloudWatch Logs serves. The error message is part of the contract — clients, SDK retry/branching logic and operator runbooks match on it — so each of these is its own defect in the message the refusal is built with. All three are in the CloudWatch Logs (`logs`) Insights query path, operation StartQuery.

Related open issues 20261229T170000Z-logs-insights-startquery-9-causes-six-malformed-queries.md and 20261229T170000Z-logs-reopens-pct-and-stddev-wrong-arity-startquery.md cover OTHER StartQuery refusal texts (six malformed queries accepted, wrong symbol/position, pct()/stddev() arity wording). Neither covers the three clauses below; they are net-new.

Cause 1 of 3: `stats topk(<k>, <field>) as <alias> by <group_field>` — wrong MalformedQueryException reason text.
  AWS:      Smithy: StartQuery errors include MalformedQueryException (client, httpError 400). `topk` cannot be grouped, and CloudWatch Logs refuses the query with MalformedQueryException whose reason is the fixed text `topk does not support group-by. Use: stats count(*) as cnt by <field>, <group_field> | sort cnt desc | head <k>`, followed by `: topk ([<start>,<end>])` where `<start>`/`<end>` are the 0-based character offsets of the offending `topk(...) as <alias>` clause in the submitted queryString (the span's width is therefore len(clause)-1, and it shifts with the clause's offset when a leading `filter ... |` is prepended). Reference: https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-Stats.html — recorded behavior for the exact wording.
  Emulator: refuses with the right code but the reason `Unsupported function with a by clause: topk ([<start>,<end>])` — a generic, emulator-authored phrase. The code (MalformedQueryException), the status and the `([start,end])` span are right; only the fixed reason text diverges. Fixed text that must be reproduced: `topk does not support group-by. Use: stats count(*) as cnt by <field>, <group_field> | sort cnt desc | head <k>`. Variable parts: the clause text (`topk`) and the span offsets, taken from the request's queryString.
  Why:      a client (or an interactive console/CLI user) that branches on, or surfaces, the refusal reason gets no remediation guidance and cannot distinguish 'topk cannot be grouped' from any other 'unsupported function' condition; a test or linter asserting AWS's documented reason text fails against the emulator.
  Fix:      the Insights query compiler's group-by validation for StartQuery — the diagnostic string it emits for a grouped `topk`.
  Traces:   logs.insights-topk-with-a-by-clause-rejected.

Cause 2 of 3: `$<SavedQueryName>()` leaving a declared parameter with no default unset — wrong InvalidParameterException message.
  AWS:      Smithy: StartQuery errors include InvalidParameterException (client, httpError 400). When a query definition declares a parameter with no default and the `$Name()` invocation supplies no value for it, StartQuery is refused with InvalidParameterException whose text is `Missing required argument(s) in parameterized query definition: <queryDefinitionName>` relayed inside the query backend's envelope ` (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <request id>; Proxy: null)`. Fixed text: `Missing required argument(s) in parameterized query definition:` and the envelope's literal wording; variable parts: the saved query definition's name (from the request) and the per-call request id (per-run, not part of the requirement).
  Emulator: refuses with the right code and envelope but the text `No value was provided for the query parameter '<parameterName>' and it has no default value` — it names the individual parameter rather than AWS's 'missing required argument(s) ... : <definition name>' form.
  Why:      a client that parses the refusal to recover which saved definition was invoked gets a parameter name where AWS puts the definition name, and any exact-match assertion on AWS's documented refusal breaks; the two messages are not interchangeable.
  Fix:      the StartQuery handler's saved-query (`$Name()`) parameter-binding validation — the message it builds for an unbound parameter.
  Traces:   logs.saved-query-parameter-without-default-left-unset-rejected.

Cause 3 of 3: `$<Name>()` naming a query definition that does not exist — wrong InvalidParameterException message.
  AWS:      Smithy: StartQuery errors include InvalidParameterException (client, httpError 400). A `$Name()` invocation naming no saved query definition is refused with InvalidParameterException whose text is `Undefined query definition(s): <name>` relayed inside the same backend envelope ` (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <request id>; Proxy: null)`. Fixed text: `Undefined query definition(s):` plus the envelope wording; variable part: the name taken from the request's queryString (and the per-run request id).
  Emulator: refuses with the right code and envelope but the text `Query definition '<name>' does not exist` — emulator-authored wording in a different form (singular, quoted name, 'does not exist').
  Why:      AWS's plural `Undefined query definition(s): a, b` form is what a client splits to learn every unresolved name; the emulator's singular 'does not exist' phrasing cannot carry or be parsed for that list, so callers that report or retry on unresolved saved queries misbehave.
  Fix:      the StartQuery handler's saved-query name resolution — the message it builds when the named definition is absent.
  Traces:   logs.start-query-dollar-name-of-unsaved-query-rejected.

Note on what is NOT diverging in these three: the HTTP status (400), the error codes (MalformedQueryException / InvalidParameterException), the `(Service: AWSLogs; ...; Proxy: null)` envelope, the `([start,end])` span arithmetic and the 'no query is started / DescribeQueries lists nothing' side of each check all held. Only the reason text diverges.

## Evidence
Cause 1 — logs.insights-topk-with-a-by-clause-rejected:
  Expected: ('MalformedQueryException', "topk does not support group-by. Use: stats count(*) as cnt by <field>, <group_field> | sort cnt desc | head <k>: topk ([<start>,<end>])")
  Actual:   ('MalformedQueryException', 'Unsupported function with a by clause: topk ([90,102])')
  (query submitted: 'stats topk(2, verb) as top by zone'; 90/102 are this run's offsets for the clause, the requirement is the span of the submitted clause, not those numbers.)

Cause 2 — logs.saved-query-parameter-without-default-left-unset-rejected:
  Saved definition: queryString 'fields marker | filter kind = {{kind}}', queryLanguage CWLI, parameters [{name: 'kind'}] (no defaultValue). StartQuery queryString '$<saved>()'.
  Expected: ('InvalidParameterException', 'Missing required argument(s) in parameterized query definition: <saved> (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <id>; Proxy: null)')
  Actual:   ('InvalidParameterException', "No value was provided for the query parameter 'kind' and it has no default value (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: 66e53bec-528e-4fe6-a290-7f5561a5b853; Proxy: null)")

Cause 3 — logs.start-query-dollar-name-of-unsaved-query-rejected:
  StartQuery queryString '$<unsaved>()' where no query definition of that name exists.
  Expected: ('InvalidParameterException', 'Undefined query definition(s): <unsaved> (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: <id>; Proxy: null)')
  Actual:   ('InvalidParameterException', "Query definition '<unsaved>' does not exist (Service: AWSLogs; Status Code: 400; Error Code: InvalidParameterException; Request ID: e8f091ff-e510-4d59-b7e6-2051a829fd6d; Proxy: null)")

In all three the status is 400 and the error code matches; the request ids above are per-run values and are not part of the requirement.

## Steps to Reproduce
Common setup for every cause: create a log group, create a log stream in it, PutLogEvents a couple of JSON events, and wait until `fields @message` / `stats count(*)` over the group returns them.

Cause 1:
  1. StartQuery(logGroupName=<group>, startTime=<t0>, endTime=<t1>, queryString='stats topk(2, verb) as top by zone').
  2. Observe the ClientError: code is MalformedQueryException (correct) but the message reads 'Unsupported function with a by clause: topk ([90,102])' instead of 'topk does not support group-by. Use: stats count(*) as cnt by <field>, <group_field> | sort cnt desc | head <k>: topk ([<start>,<end>])'.
  3. Repeat with 'filter ispresent(verb) | stats topk(2, verb) as top by zone' — same wrong reason text, span shifted.

Cause 2:
  1. PutQueryDefinition(name=<saved>, queryString='fields marker | filter kind = {{kind}}', queryLanguage='CWLI', parameters=[{name:'kind', description:'kind of record to keep'}]) — no defaultValue.
  2. StartQuery(logGroupNames=[<group>], startTime=<t0>, endTime=<t1>, queryString='$<saved>()').
  3. Observe InvalidParameterException whose text names the parameter ('No value was provided for the query parameter ...') instead of 'Missing required argument(s) in parameterized query definition: <saved>'.

Cause 3:
  1. PutQueryDefinition(name=<saved>, queryString='fields marker | filter kind = "b"', queryLanguage='CWLI').
  2. StartQuery(logGroupNames=[<group>], startTime=<t0>, endTime=<t1>, queryString='$<some_name_never_saved>()').
  3. Observe InvalidParameterException with "Query definition '<name>' does not exist" instead of 'Undefined query definition(s): <name>'.

Replay: run_behavioral_suite and re-run logs.insights-topk-with-a-by-clause-rejected, logs.saved-query-parameter-without-default-left-unset-rejected and logs.start-query-dollar-name-of-unsaved-query-rejected.
