Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results
Issue-Shape-Id: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Key: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results|run#44|AssertionError|assert {"local_az_id", "remote_az_id", "impact_level"} <= set(names), f"columns {names!r}"
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Trace-Services: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 18ac3eb46a6eba46fa6b85a2ee6aab5408a01585

# GetQueryResultsPerformanceMonitor returns an empty `fields` column schema, so TOP_PATHS rows have no names or types

> _Note: this issue was identified against the code base at commit `18ac3eb46a6eba46fa6b85a2ee6aab5408a01585`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResultsPerformanceMonitor

## Description
One cause.

Cause 1 of 1: GetQueryResultsPerformanceMonitor answers 200 with an EMPTY `fields` list for a SUCCEEDED TOP_PATHS query, so the column schema of the result set is never emitted. Failing check: networkflowmonitor.performance-monitor-top-paths-query-runs-to-results.

  AWS: Smithy (services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json): GetQueryResultsPerformanceMonitor GET /performance-monitors/{monitorName}/queries/{queryId}/results, default http code 200; output members `fields` (QueryFields, REQUIRED) and `data` (QueryData, required), plus optional nextToken; paginated with items="data". QueryFields is documented as "Generic column-based result format. Column names are returned in 'fields', row data in 'data'. This allows different QueryTypes to return different schemas without needing separate API operations"; each QueryField is a structure with a REQUIRED `name` (String, "The name of the column") and a REQUIRED `type` (String, "The data type of the values in the column"). StartQueryPerformanceMonitor.queryType is the enum PerformanceMonitorQueryType with the single value TOP_PATHS, and StartQueryPerformanceMonitor.filterParameters carries FilterParameter.field, documented as "The name of the field that you want to filter on. The fields that you can specify depend on the type of query" — i.e. the filterable fields of a query type ARE columns of that query type's result set. The model does not enumerate the TOP_PATHS column list itself, so: recorded behavior only — the recorded TOP_PATHS schema is 14 columns, in order, local_az_id/varchar, local_region/varchar, remote_az_id/varchar, remote_region/varchar, remote_service_type/varchar, flow_type/varchar, bytes_in/bigint, bytes_out/bigint, traffic_volume/bigint, impact_score/double, impact_level/varchar, rtt_ms_avg/double, rtt_ms_p95/double, subnet_paths/json. The schema is a property of the query TYPE, not of the rows a particular monitor happened to produce: a monitor with no traffic still returns the full column list with an empty `data`.

  Emulator: the request sequence CreatePerformanceMonitor -> (monitor reaches ACTIVE) -> StartQueryPerformanceMonitor(queryType=TOP_PATHS, limit=10) -> GetQueryStatusPerformanceMonitor (reaches SUCCEEDED) -> GetQueryResultsPerformanceMonitor(maxResults=100) returns HTTP 200 whose `fields` member is present but EMPTY: the check's `[f["name"] for f in fields]` evaluates to `[]`, so the assertion that {local_az_id, remote_az_id, impact_level} are among the column names fails with `AssertionError: columns []`. No column is named or typed at all.

  Why: the response contract is explicitly column-based and positional — a row in `data` is a bare list of cells whose meaning comes only from the corresponding entry of `fields`. With `fields` empty a client cannot map any cell to a column, cannot type any value, and cannot validate that a row's cell count matches the schema; a client that filters a TOP_PATHS query on local_az_id / remote_az_id / impact_level has no way to discover those columns exist. SDKs that enforce the required member (and any consumer that indexes fields[i] for row[i]) see a well-formed but semantically empty result, which is worse than an error because the query reports SUCCEEDED.

  Fix: the GetQueryResultsPerformanceMonitor handler/serializer for networkflowmonitor — the column schema for the query's queryType must be emitted alongside `data`, derived from the query type (TOP_PATHS) recorded when the query was started, and emitted even when the query produced zero rows. It must stay consistent with the cells the handler puts in each `data` row (one cell per declared column).

  Traces: behavioral check networkflowmonitor.performance-monitor-top-paths-query-runs-to-results.

Related open issue, which does NOT cover this check: 20261217T020416Z-networkflowmonitor-performance-monitor-lifecycle-responses-diverge-wrong-arn-resource.md (its Cause 4 of 5 is the same family of defect, observed on the WIRE fixture networkflowmonitor-performance-monitor-target-swap-lifecycle#task#15 where the 14 `fields` entries were reported ABSENT). That issue carries wire replay keys only; this behavioral check (`fields` present but empty, reached through a live create/ACTIVE/start/poll/read sequence) is not in its replay list, so it is filed here and should be closed together with that cause. The other open networkflowmonitor issues are unrelated: 20261208T030747Z (CreateMonitor region validation), 20261214T134429Z and 20261215T010056Z (listing cursors).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 45/46 passed; the single failure is networkflowmonitor.performance-monitor-top-paths-query-runs-to-results.

Replay output (verdict: mismatch):
  File "check_networkflowmonitor_performance_monitor_top_paths_query_runs_to_results.py", line 235, in run
    assert {"local_az_id", "remote_az_id", "impact_level"} <= set(names), f"columns {names!r}"
  AssertionError: columns []

where `names = [f["name"] for f in results["fields"]]` and `results = nfm.get_query_results_performance_monitor(monitorName=<name>, queryId=<id>, maxResults=100)`.

Everything before this point in the check passed: the performance monitor was created, reached ACTIVE, listed, StartQueryPerformanceMonitor returned a well-shaped queryId, and GetQueryStatusPerformanceMonitor reached SUCCEEDED. Only the result schema is wrong.

Expected (AWS, TOP_PATHS): `fields` is a non-empty list of {name, type} pairs covering the TOP_PATHS columns — local_az_id/varchar, local_region/varchar, remote_az_id/varchar, remote_region/varchar, remote_service_type/varchar, flow_type/varchar, bytes_in/bigint, bytes_out/bigint, traffic_volume/bigint, impact_score/double, impact_level/varchar, rtt_ms_avg/double, rtt_ms_p95/double, subnet_paths/json — with each name unique, each name and type a non-empty string, and every row of `data` carrying exactly len(fields) string cells. (The monitor name, query id and row values are per-run; the column list and its types are the requirement.)
Actual (emulator): HTTP 200 with `fields` = [] — zero columns, so no name or type for any cell.

Model citations (smithy_query on services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/smithy-model/com-amazonaws-networkflowmonitor-networkflowmonitor.json): operation GetQueryResultsPerformanceMonitor (output fields: QueryFields required; data: QueryData required; http GET /performance-monitors/{monitorName}/queries/{queryId}/results, code 200; paginated items=data); shapes QueryFields (list of QueryField, column-based-result doc), QueryField (name required, type required), QueryData (list of sparse QueryRow), PerformanceMonitorQueryType (values: TOP_PATHS), FilterParameter.field ("The fields that you can specify depend on the type of query").

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 and observe check networkflowmonitor.performance-monitor-top-paths-query-runs-to-results fail with `AssertionError: columns []`.
3. Or reproduce by hand against the booted emulator:
   a. ec2 CreateVpc, then networkflowmonitor CreatePerformanceMonitor with that VPC's ARN as the single target, and poll GetPerformanceMonitor until monitorStatus is ACTIVE.
   b. StartQueryPerformanceMonitor(monitorName=<name>, queryType="TOP_PATHS", startTime=now-1h, endTime=now, limit=10) and keep the returned queryId.
   c. Poll GetQueryStatusPerformanceMonitor(monitorName, queryId) until status == SUCCEEDED.
   d. GET /performance-monitors/<monitorName>/queries/<queryId>/results?maxResults=100 and inspect the body's `fields` member.
4. Expected: `fields` is the TOP_PATHS column schema — a non-empty list of {name, type} entries with unique names, including at least the filterable columns local_az_id, remote_az_id and impact_level, each row of `data` having exactly one string cell per column. Actual: `fields` is an empty list, so no column is named or typed even though the query SUCCEEDED.
