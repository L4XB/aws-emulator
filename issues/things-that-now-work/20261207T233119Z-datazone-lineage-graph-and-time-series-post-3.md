Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.query-graph-max-path-length-extends-traversal datazone.query-graph-pages-upstream-jobs-after-write datazone.query-graph-unissued-next-token-rejected datazone.lineage-abort-run-event-moves-job-run-to-abort datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted datazone.post-time-series-client-token-reuse-with-different-forms-rejected
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.query-graph-max-path-length-extends-traversal|run#10|AssertionError|assert one_hop == {job}, f"the default walk upstream of dst found {sorted(one_hop)!r}"
Issue-Key: datazone.query-graph-pages-upstream-jobs-after-write|run#10|Timeout|page = dz.query_graph(domainIdentifier=domain_id, match=match, maxResults=1, **kwargs)
Issue-Key: datazone.query-graph-unissued-next-token-rejected|run#10|Timeout|for i in dz.query_graph(domainIdentifier=domain_id, match=match)["items"]}
Issue-Key: datazone.lineage-abort-run-event-moves-job-run-to-abort|_until#9|Timeout|value = read()
Issue-Key: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted|run#20|AssertionError|assert [(n["typeName"], n["name"]) for n in out_nodes] == [
Issue-Key: datazone.post-time-series-client-token-reuse-with-different-forms-rejected|run#11|AssertionError|assert [json.loads(f["content"]) for f in replay] == [{"note": "calibrated"}], (
Issue-Commit: a6b9e3561b003b1253b8c2299f4ce57963439038

# datazone lineage graph and time-series post: 3 net-new causes — job/job-run node sourceIdentifiers use '/' instead of '.', lineage node typeNames omit "Lineage", and PostTimeSeriesDataPoints replies with summary-projected content

> _Note: this issue was identified against the code base at commit `a6b9e3561b003b1253b8c2299f4ce57963439038`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
QueryGraph

## Description
Three net-new root causes in the DataZone emulator's data-lineage graph and time-series post, all grounded in failing behavioral checks of the `datazone` service. No open issue covers them: the only open datazone issue is `20261127T125208Z-datazone-getlineagenode-stub.md` (GetLineageNode is an unimplemented stub, which the suite marks separately as ALREADY FILED) and `20261109T135938Z-cloudformation-datazone-createstack-refuses-every-aws-datazone-resource.md` (a cloudformation issue). The causes below are value/behavior divergences of operations that DO answer, and are reached before any GetLineageNode call, so they are not instances of that stub issue. This is also not a regression of the fixed stub issue `20261202T221456Z-datazone-listlineagenodehistory-stub.md`: ListLineageNodeHistory answers normally for dataset nodes in this same suite — it only 404s for the job-run identifier the emulator never creates (Cause 1).

=== Cause 1 of 3: the sourceIdentifier of a JOB node and of a JOB RUN node joins the OpenLineage namespace and job name with '/' instead of '.' ===
Failing checks: datazone.query-graph-max-path-length-extends-traversal, datazone.query-graph-pages-upstream-jobs-after-write, datazone.query-graph-unissued-next-token-rejected, datazone.lineage-abort-run-event-moves-job-run-to-abort
AWS: recorded behavior only — the Smithy model documents `LineageNodeSummary.sourceIdentifier` / `GetLineageNodeOutput.sourceIdentifier` only as "The alternate ID of the data lineage node" and states no format. The recordings show the service builds the alternate ID differently per node kind after processing one OpenLineage RUN event: a DATASET node is `<dataset namespace>/<dataset name>` (a QueryGraph match on `entityPattern.identifier = "<namespace>/dst"` resolves, and the input dataset reads back as `<src namespace>/<src name>`), a JOB node is `<job namespace>.<job name>` (dot), and a JOB RUN node is `<job namespace>.<job name>/<runId>` — i.e. the job's dotted identifier, then '/' then the runId. The JobRunForm on the run node likewise reports `jobRunSourceIdentifier = "<job namespace>.<job name>/<runId>"` and `job = {"id": "<job namespace>.<job name>"}`.
Emulator: every part is joined with '/'. The upstream walk of the output dataset returns a job node whose `sourceIdentifier` is `<namespace>/<job name>` — the replay shows `'sim2real-qgpath-f0fe7ef59011/transform'` where AWS gives `sim2real-qgpath-f0fe7ef59011.transform`. Consequently the job-run node is stored as `<namespace>/<job name>/<runId>`, so ListLineageNodeHistory addressed by the AWS identifier `<namespace>.<job name>/<runId>` finds nothing (404 ResourceNotFoundException / empty nodes) and the three polling checks never converge, timing out at the harness's 60 s budget.
Why: a client that correlates its own OpenLineage job identity with the graph cannot find its nodes. Any read that addresses a job or job-run node by the identifier AWS publishes (GetLineageNode, ListLineageNodeHistory, QueryGraph `entityPattern.identifier`) misses, and any client that parses the returned identifier back into namespace+job name splits it wrongly (a job namespace that itself contains '/', as OpenLineage namespaces normally do, becomes unparseable).
Fix: the lineage-node source-identifier construction in the DataZone store's lineage-node module — the job node and the job-run node must use a '.' between namespace and job name, while the dataset node keeps '/'. One shared separator constant cannot serve all three kinds.

=== Cause 2 of 3: lineage node typeNames omit "Lineage" (amazon.datazone.DatasetNodeType instead of amazon.datazone.DatasetLineageNodeType, and likewise for job and job-run) ===
Failing checks: datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted
AWS: recorded behavior only — the model declares `LineageNodeSummary.typeName` as "The name of the type of the data lineage node" and carries no catalog of the service-defined type names. The recordings show the service-defined lineage node types are `amazon.datazone.DatasetLineageNodeType` for a dataset node, `amazon.datazone.JobLineageNodeType` for a job node and `amazon.datazone.JobRunLineageNodeType` for a job-run node (the dataset node's `name` is the OpenLineage dataset name, which the emulator already gets right).
Emulator: ListLineageNodeHistory reports the output dataset node as `typeName: 'amazon.datazone.DatasetNodeType'`; the store's hand-written catalog also defines the job type as `amazon.datazone.JobNodeType` and the run type as `amazon.datazone.JobRunNodeType`. The replay shows the history entry `{'name': 'orders_out', ..., 'typeName': 'amazon.datazone.DatasetNodeType', 'typeRevision': '1', 'sourceIdentifier': 'sim2real-curated/orders_out'}` where AWS gives `amazon.datazone.DatasetLineageNodeType`.
Why: a client that branches on the node type (rendering datasets differently from jobs, or filtering a graph walk by type) matches nothing against the type names AWS publishes, and a client that looks the type up as a form/lineage type name addresses a type that does not exist.
Fix: the lineage node type-name catalog in the DataZone store's lineage-node module; all three constants must carry the `Lineage` infix, and every node the event-processing pass materialises must be stamped with them.

=== Cause 3 of 3: PostTimeSeriesDataPoints answers with the content projected onto the form type's summarised members, losing the document that was posted ===
Failing checks: datazone.post-time-series-client-token-reuse-with-different-forms-rejected
AWS: recorded behavior only — the model declares `TimeSeriesDataPointFormOutput.content` as "The content of the time series data points form" with no projection rule, and marks `clientToken` `@idempotencyToken`. The recording shows that replaying the same `clientToken` with identical forms succeeds (no second point stored) and answers with the forms the first post stored, each carrying the `content` document that was posted — `{"note": "calibrated"}` in the trace, where `note` is the member the request's form content carried and `calibrated` its value.
Emulator: the replay succeeds but returns `content: '{}'` — the stored document re-rendered as the form type's SUMMARY (only the members the form type marks as summarised, which is none for a plain form type), so every posted member is dropped. The rest of the form (`formName`, `typeIdentifier`, `typeRevision`, `timestamp`, `id`) is right.
Why: a client that reads back the forms a post (or an idempotent retry of a post) returns to confirm what it stored sees an empty document and concludes the write lost its payload; a retry-on-timeout client cannot distinguish a successful replay from a point stored empty.
Fix: PostTimeSeriesDataPoints' response building — both the fresh-import path and the `clientToken` replay path — must serve the stored content document, not the summary projection; the summary projection belongs only where AWS models a `contentSummary`.

Traces / citations: Cause 1 — services/service-com-amazonaws-datazone-datazone/src/state/lineage_nodes.rs:66 (`SOURCE_IDENTIFIER_SEPARATOR: char = '/'`), :297 `dataset_source_identifier` (used for the job node too), :309 `job_run_source_identifier`. Cause 2 — same file, :43-:47 (`LINEAGE_NODE_TYPE_DATASET` / `_JOB` / `_JOB_RUN`). Cause 3 — services/service-com-amazonaws-datazone-datazone/src/ops/post_time_series_data_points.rs:290-301 (replay path) and :425 (`posted_form_output`), with the projection in services/service-com-amazonaws-datazone-datazone/src/state/time_series.rs:407 `summary_content_of`.

## Evidence
Cause 1 — datazone.query-graph-max-path-length-extends-traversal:
  assert one_hop == {job}  # job = f"{namespace}.transform"
  AssertionError: the default walk upstream of dst found ['sim2real-qgpath-f0fe7ef59011/transform']
  Expected: {'sim2real-qgpath-f0fe7ef59011.transform'} (namespace '.' job name)
Cause 1 — datazone.query-graph-pages-upstream-jobs-after-write and datazone.query-graph-unissued-next-token-rejected: both poll QueryGraph until the upstream job sourceIdentifiers equal f"{namespace}.{job}"; the emulator only ever serves f"{namespace}/{job}", so the poll never converges -> "Check timed out after 60.0s".
Cause 1 — datazone.lineage-abort-run-event-moves-job-run-to-abort: polls ListLineageNodeHistory(identifier="sim2real-batch.hourly-rollup/<runId>"); the emulator stored that node as "sim2real-batch/hourly-rollup/<runId>", so the read never returns a node -> "Check timed out after 60.0s".

Cause 2 — datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted:
  assert [(n["typeName"], n["name"]) for n in out_nodes] == [("amazon.datazone.DatasetLineageNodeType", dst_name)]
  AssertionError: output dataset history is [{'domainId': 'dzd_...', 'name': 'orders_out', 'id': '...', 'typeName': 'amazon.datazone.DatasetNodeType', 'typeRevision': '1', 'sourceIdentifier': 'sim2real-curated/orders_out', ...}]
  Expected typeName: 'amazon.datazone.DatasetLineageNodeType'; got 'amazon.datazone.DatasetNodeType'.

Cause 3 — datazone.post-time-series-client-token-reuse-with-different-forms-rejected:
  assert [json.loads(f["content"]) for f in replay] == [{"note": "calibrated"}]
  AssertionError: an identical replay of the token must succeed with the same forms, got [{'formName': 'Readings', 'typeIdentifier': 'Sim2realReading...', 'typeRevision': '1', 'timestamp': ..., 'content': '{}', 'id': '...'}]
  Expected content: the posted document (member `note` with the posted value); got '{}'.

## Steps to Reproduce
Cause 1 and 2 (lineage graph):
1. CreateDomain and wait for AVAILABLE.
2. PostLineageEvent with an OpenLineage COMPLETE run event: job = {namespace: NS, name: "transform"}, run = {runId: R}, inputs = [{namespace: NS, name: "src"}], outputs = [{namespace: NS, name: "dst"}]. Poll GetLineageEvent until processingStatus == SUCCESS.
3. QueryGraph(domainIdentifier, match=[{entityPattern:{entityType:"LINEAGE_NODE", identifier:"NS/dst"}}, {relationPattern:{relationType:"LINEAGE", relationDirection:"IN"}}]). Observe items[].lineageNode.sourceIdentifier == "NS/transform"; AWS serves "NS.transform". Observe typeName == "amazon.datazone.JobNodeType"; AWS serves "amazon.datazone.JobLineageNodeType".
4. ListLineageNodeHistory(domainIdentifier, identifier="NS/dst"). Observe nodes[0].typeName == "amazon.datazone.DatasetNodeType"; AWS serves "amazon.datazone.DatasetLineageNodeType".
5. ListLineageNodeHistory(domainIdentifier, identifier="NS.transform/R") — the job-run identifier AWS publishes. Observe no node (404/empty); the emulator filed it under "NS/transform/R".

Cause 3 (time series):
1. CreateDomain, CreateProject, create a form type with one member and an asset that uses it.
2. PostTimeSeriesDataPoints(domainIdentifier, entityIdentifier=<assetId>, entityType="ASSET", clientToken=T, forms=[{formName:"Readings", typeIdentifier:<formType>, timestamp:<t>, content:'{"note":"calibrated"}'}]).
3. Repeat the exact same call with the SAME clientToken T. Observe the returned forms[0].content == '{}' instead of '{"note":"calibrated"}'.
