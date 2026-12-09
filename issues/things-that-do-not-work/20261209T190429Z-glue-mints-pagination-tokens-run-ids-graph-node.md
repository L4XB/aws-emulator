Issue-Source: trace-sweep-divergence
Issue-Trace: glue-cflog-get-tables-paginated-and-filtered
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-cflog-get-tables-paginated-and-filtered glue-tsd-next-token-reused-across-databases glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-spark-connect-session-dashboard-url glue-workflow-trigger-lifecycle
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|StartDataQualityRulesetEvaluationRun|2xx->2xx|$.RunId
Issue-Key: glue|GetDashboardUrl|2xx->2xx|$.Url
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].DestinationId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].SourceId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Nodes[*].UniqueId
Issue-Related: 20261209T190429Z-glue-table-reads-and-updatetable-mishandle-tableinput-targeting.md
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue mints pagination tokens, run ids, graph node ids and URLs in non-AWS shapes

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTables

## Description
Four causes, one shared fault: every identifier and URL the emulator mints for these responses is a bare 32-hex digest (or a hard-coded console URL), which does not match the shape AWS issues for that member. The fixtures assert the SHAPE of these values, not a literal, and all four fail it.

AWS (general): each of these members has a characteristic issued form — a GetTables NextToken is Glue's opaque pagination token (not a raw digest), a data-quality ruleset-evaluation RunId is Glue's run identifier form, a workflow graph node's UniqueId and the edge SourceId/DestinationId that reference it are Glue's node identifiers, and GetDashboardUrl returns the URL of the session's actual dashboard endpoint. Recorded behavior only: the Smithy model types these as plain strings and states no pattern, so the recording is the statement of the shape AWS issues.

Emulator (general): all four are generated as 32-character lowercase hex digests (or, for the dashboard, a fixed console URL template built from a region literal), which the recorded shape rejects.

Why: clients and tools that validate or parse these identifiers (token round-trip checks, run-id prefix routing, workflow-graph node resolution, dashboard-link handling) reject or mis-handle values AWS would never issue; a pagination token in particular is the one value a paging client must carry opaquely between calls, so a non-AWS-shaped token breaks any client that validates it. Note: the specific digest, run id and host:port in each recording are per-run values and are NOT requirements — only the issued form is.

Fix: the identifier/URL minting used by these serializers — the GetTables pagination-token encoder, the data-quality run-id allocator, the workflow graph node/edge id allocator, and the GetDashboardUrl handler (which must address the session's dashboard rather than emit a fixed console template).

Cause 1 of 4: GetTables returns a NextToken that fails the recorded token shape (a bare 32-hex digest). Trace: glue-cflog-get-tables-paginated-and-filtered#task#6.
Cause 2 of 4: StartDataQualityRulesetEvaluationRun returns a RunId that fails the recorded run-id shape (dqrun- plus a 32-hex digest). Trace: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9.
Cause 3 of 4: GetDashboardUrl returns a Url that fails the recorded shape — a fixed Glue-Studio console URL template rather than the session's dashboard endpoint. Trace: glue-spark-connect-session-dashboard-url#task#5.
Cause 4 of 4: GetWorkflow returns Graph.Nodes[].UniqueId and the Graph.Edges[].SourceId/DestinationId referencing them as 32-hex digests, failing the recorded node-id shape. Trace: glue-workflow-trigger-lifecycle#task#7.

## Evidence
Cause 1: $.NextToken value_mismatch against the recorded shape assertion (got a 32-hex digest).
Cause 2: $.RunId value_mismatch against the recorded shape assertion (got 'dqrun-' + 32 hex).
Cause 3: $.Url value_mismatch against the recorded shape assertion (got a us-west-2 Glue-Studio console URL template).
Cause 4: $.Workflow.Graph.Nodes[0].UniqueId, .Nodes[1].UniqueId, .Edges[0].SourceId and .Edges[0].DestinationId all value_mismatch against the recorded shape assertion (each a 32-hex digest).

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-cflog-get-tables-paginated-and-filtered#task#6; glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9; glue-spark-connect-session-dashboard-url#task#5; glue-workflow-trigger-lifecycle#task#7. Each step asserts the issued form of the identifier/URL, not a literal value.
