Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results|run#36|AssertionError|assert isinstance(query_id, str) and _QUERY_ID.fullmatch(query_id), (
Issue-Key: networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected|run#18|AssertionError|assert isinstance(accepted, str) and _TOKEN.fullmatch(accepted), (
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 793260b3253d4d973c9b969245b75f111366d087

# StartQueryPerformanceMonitor mints a 36-char UUID queryId instead of the opaque long URL-safe base64 query token AWS returns

> _Note: this issue was identified against the code base at commit `793260b3253d4d973c9b969245b75f111366d087`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryPerformanceMonitor

## Description
Cause 1 of 1: StartQueryPerformanceMonitor returns a queryId whose form is a plain 36-character UUID rather than the opaque, long, unpadded URL-safe base64 token the real service issues for a performance-monitor query handle.

AWS: Smithy (com.amazonaws.networkflowmonitor, restJson1): StartQueryPerformanceMonitor POST /performance-monitors/{monitorName}/queries, code 200; output member queryId targets String and is required, with no length or pattern constraint in the model — so recorded behavior only. The recordings show the performance-monitor queryId as an opaque token drawn from the URL-safe base64 alphabet [A-Za-z0-9_-], unpadded, and long: on the order of several hundred characters (the behavioral checks grade it against [A-Za-z0-9_-]{200,2048}). It is a server-side encoded query handle (it carries the query's own state), not a bare identifier. The same token is then passed back as the queryId path label of GetQueryStatusPerformanceMonitor, GetQueryResultsPerformanceMonitor and StopQueryPerformanceMonitor.

Emulator: returns a 36-character value — the canonical hyphenated UUID form (8-4-4-12) — as queryId. Both failing checks stop at the same assertion: 'StartQueryPerformanceMonitor queryId is not a URL-safe base64 token: 36 chars' and 'limit=500 returned a queryId that is not a URL-safe base64 token: 36 chars'.

Why: the queryId is the only handle a client has on a started query. A client (or test, or SDK wrapper) that validates or sizes the handle as the opaque encoded token AWS documents by example rejects the emulator's value, and any client that round-trips the emulator's short UUID builds handles real AWS will not accept. Because the real token is a self-describing encoded handle while a UUID is only a key into server state, code written against AWS's form — e.g. anything that treats the token as opaque-but-self-contained, or that checks it is URL-safe-base64 before putting it in a path — diverges here. Downstream, the limit=501 ValidationException assertion in start-query-performance-monitor-limit-above-500-rejected is never reached because the run aborts on this token, so the limit rejection path is left unverified in both checks.

Fix: the queryId minting in the StartQueryPerformanceMonitor handler of the networkflowmonitor service (and the query-handle representation in its performance-monitor query state): the handle must be generated as an opaque unpadded URL-safe base64 token of AWS's length class, and the query-lookup path used by GetQueryStatusPerformanceMonitor / GetQueryResultsPerformanceMonitor / StopQueryPerformanceMonitor must accept and resolve that same token.

Note: open issue 20261217T020416Z-networkflowmonitor-performance-monitor-lifecycle-responses-diverge-wrong-arn-resource.md covers five other performance-monitor lifecycle divergences (ARN resource type, create status, timestamp format, missing query `fields`, not-found message) but says nothing about the queryId form, so this is not covered by it.

## Evidence
Behavioral replay of simparity-behavioral-aws-v1 against the emulator (44/46 passed; both failures are networkflowmonitor and share this cause).

1) networkflowmonitor.performance-monitor-top-paths-query-runs-to-results — mismatch:
   AssertionError: StartQueryPerformanceMonitor queryId is not a URL-safe base64 token: 36 chars
   The check creates a VPC-target performance monitor, waits for ACTIVE, then calls start_query_performance_monitor(monitorName=<name>, limit=10, queryType='TOP_PATHS', startTime=<now-1h>, endTime=<now>) and grades the returned queryId against re.compile(r"[A-Za-z0-9_-]{200,2048}"). Expected: a match (opaque unpadded URL-safe base64 token, hundreds of chars). Actual: a 36-character value (UUID form).

2) networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected — mismatch:
   AssertionError: limit=500 returned a queryId that is not a URL-safe base64 token: 36 chars
   Same operation with limit=500 on the same TOP_PATHS window; same 36-char queryId against the same [A-Za-z0-9_-]{200,2048} grading.

The concrete token value differs per run and is not the finding; the finding is its FORM and length class (36-char UUID vs opaque long URL-safe base64 handle). The limit=501 ValidationException expectation ('1 validation error detected: Value \'501\' at \'limit\' failed to satisfy constraint: Member must have value less than or equal to 500') in check 2 is never exercised because the run aborts earlier at this assertion.

Model citation: smithy_query operation=StartQueryPerformanceMonitor on services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json — input limit targets QueryLimit range min 1 / max 500; output queryId targets String, required, unconstrained.

## Steps to Reproduce
1. Clone the repo and build/boot the emulator from this checkout.
2. Create a VPC and a performance monitor on it: POST /performance-monitors with monitorName=<name> and targets=[{type:'AWS::EC2::VPC', identifier:<vpc arn>}]; poll GET /performance-monitors/{monitorName} until monitorStatus is ACTIVE.
3. Start a query: POST /performance-monitors/{monitorName}/queries with queryType='TOP_PATHS', startTime=<now-1h>, endTime=<now>, limit=10 (and again with limit=500).
4. Inspect the returned queryId. Observed: a 36-character hyphenated UUID. Expected: an opaque unpadded URL-safe base64 token matching [A-Za-z0-9_-]{200,2048}.
5. Confirm the token still resolves on GET /performance-monitors/{monitorName}/queries/{queryId}/status, .../results and DELETE/stop, so the longer handle is accepted everywhere the short one was.
6. Re-replay behavioral checks networkflowmonitor.performance-monitor-top-paths-query-runs-to-results and networkflowmonitor.start-query-performance-monitor-limit-above-500-rejected.
