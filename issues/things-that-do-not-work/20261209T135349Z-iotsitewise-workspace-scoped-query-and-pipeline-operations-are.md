Issue-Source: trace-sweep-divergence
Issue-Trace: iotsitewise-cancel-query-workspace-feature-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotsitewise-cancel-query-workspace-feature-refused iotsitewise-describe-query-workspace-feature-refused iotsitewise-describe-pipeline-execution-workspace-feature-refused iotsitewise-list-pipeline-executions-workspace-feature-refused iotsitewise-start-pipeline-execution-workspace-feature-refused iotsitewise-list-workspaces-feature-not-supported iotsitewise-describe-logging-options-account-and-unknown-workspace
Issue-Shape-Id: com.amazonaws.iotsitewise#AWSIoTSiteWise
Issue-Key: iotsitewise|CancelQuery|4xx->4xx|$.message
Issue-Key: iotsitewise|CancelQuery|4xx->4xx|$headers.content-type
Issue-Key: iotsitewise|DescribeQuery|4xx->4xx|$.message
Issue-Key: iotsitewise|DescribeQuery|4xx->4xx|$headers.content-type
Issue-Key: iotsitewise|DescribePipelineExecution|4xx->4xx|$.message
Issue-Key: iotsitewise|DescribePipelineExecution|4xx->4xx|$headers.content-type
Issue-Key: iotsitewise|ListPipelineExecutions|4xx->4xx|$.message
Issue-Key: iotsitewise|ListPipelineExecutions|4xx->4xx|$headers.content-type
Issue-Key: iotsitewise|StartPipelineExecution|4xx->4xx|$.message
Issue-Key: iotsitewise|StartPipelineExecution|4xx->4xx|$headers.content-type
Issue-Key: iotsitewise|ListWorkspaces|4xx->2xx|$.message
Issue-Key: iotsitewise|ListWorkspaces|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotsitewise|ListWorkspaces|4xx->2xx|status
Issue-Key: iotsitewise|DescribeLoggingOptions|2xx->4xx|$.loggingOptions
Issue-Key: iotsitewise|DescribeLoggingOptions|2xx->4xx|status
Issue-Commit: 8ed3386dcf9d7de720509f71daaead22573dd44f

# iotsitewise workspace-scoped query and pipeline operations are served instead of refused as unsupported

> _Note: this issue was identified against the code base at commit `8ed3386dcf9d7de720509f71daaead22573dd44f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CancelQuery

## Description
Three distinct root causes in the iotsitewise emulator around the workspace feature surface, found by replaying the wire fixture corpus (7 diverging clusters). Each must be closed before this issue is submitted.

Cause 1 of 3: the five workspace-scoped query/pipeline operations are implemented against emulator workspace state instead of answering the service's unknown-operation refusal.
AWS: Smithy models CancelQuery (POST /workspaces/{workspaceName}/queries/{queryId}/cancel), DescribeQuery, DescribePipelineExecution, ListPipelineExecutions and StartPipelineExecution, all bound to the "data." host prefix. Recorded behavior only (the model states no such error): the live endpoint answers these requests HTTP 404 with body {"message": "Unknown Operation"} and response header content-type: application/json; charset=utf-8. The message is fixed text in full — "Unknown Operation" — with no variable parts, and no x-amzn-errortype naming a modeled exception.
Emulator: also 404, but with its own resource message 'Workspace with ID <workspaceName> not found' (the workspace name interpolated from the request path) and content-type: application/json with no charset parameter.
Why: a client probing which features a region serves cannot distinguish "this operation is not deployed here" from "that workspace does not exist", so it retries or creates a workspace that will never make the call work; branch/classification rules keyed on the fixed text "Unknown Operation" never fire, and a strict body parser keying on the charset parameter sees a different content type.
Fix: the request router for these five operations must answer the unknown-operation response (404, {"message":"Unknown Operation"}, content-type application/json; charset=utf-8) before any workspace resolution; the handlers' workspace-existence paths are never reached on real AWS.
Traces: iotsitewise-cancel-query-workspace-feature-refused#task#1, iotsitewise-describe-query-workspace-feature-refused#task#1, iotsitewise-describe-pipeline-execution-workspace-feature-refused#task#1, iotsitewise-list-pipeline-executions-workspace-feature-refused#task#1, iotsitewise-start-pipeline-execution-workspace-feature-refused#task#1.

Cause 2 of 3: ListWorkspaces answers a successful page where AWS refuses the feature.
AWS: Smithy — ListWorkspaces GET /workspaces, output workspaceSummaries required, errors include InvalidRequestException (HTTP 400). Recorded behavior: the call is refused 400 with the message, fixed text in full, 'This feature is not supported yet' (no variable parts) and an x-amzn-errortype header naming the modeled error.
Emulator: HTTP 200 with a workspaceSummaries list and no message/x-amzn-errortype.
Why: a client reads the (empty) list as "this account has no workspaces" rather than "workspaces are unavailable", and then provisions workspace-scoped datasets, pipelines and queries that can never be served.
Fix: the ListWorkspaces handler must refuse with InvalidRequestException carrying that fixed message instead of projecting workspace state.
Traces: iotsitewise-list-workspaces-feature-not-supported#task#1.

Cause 3 of 3: DescribeLoggingOptions resolves workspaceName to state and 404s, where AWS serves the account-level logging options.
AWS: Smithy — DescribeLoggingOptions GET /logging, workspaceName is an OPTIONAL httpQuery member; output loggingOptions is required (LoggingOptions.level). Recorded behavior: a request whose workspaceName names no workspace is still answered HTTP 200 with the account's loggingOptions {level: <LoggingLevel>} — the query parameter does not gate the read.
Emulator: HTTP 404 with no loggingOptions member (the workspace lookup fails first).
Why: a caller reading the account's logging configuration is told the configuration does not exist because of a parameter AWS does not use to resolve the resource; log-configuration reconciliation breaks on a request AWS serves.
Fix: the DescribeLoggingOptions handler must serve the account-level logging options and must not refuse on a workspaceName that resolves to nothing.
Traces: iotsitewise-describe-logging-options-account-and-unknown-workspace#task#2. (Note for the fixer: resolved issue 20261029T131102Z-iotsitewise-describeloggingoptions-error-response.md asked for exactly the opposite — a workspace-existence check here — and this recording shows the real service answering 200, so that check must be removed, not re-added.)

## Evidence
Cause 1 — CancelQuery: expected 404 {"message": "Unknown Operation"} with content-type 'application/json; charset=utf-8'; got 404 {"message": "Workspace with ID sim2real-probe-sw-ws-2e22b84e not found"} with content-type 'application/json'. Same expected/actual pair on DescribeQuery (workspace sim2real-probe-sw-ws-a737080c), DescribePipelineExecution (…-50c047e2), ListPipelineExecutions (…-395efafe) and StartPipelineExecution (…-94a3ccd0). The workspace names are per-run values filling the emulator's template; only the status, the fixed text and the content-type are requirements.

Cause 2 — ListWorkspaces: expected status 400, $.message == 'This feature is not supported yet', x-amzn-errortype present; got status 200 with neither member ($.message missing, $headers.x-amzn-errortype missing).

Cause 3 — DescribeLoggingOptions with an unknown workspaceName: expected status 200 and $.loggingOptions == {level: <enum>}; got status 404 and $.loggingOptions missing.

## Steps to Reproduce
1. Call CancelQuery (or DescribeQuery / DescribePipelineExecution / ListPipelineExecutions / StartPipelineExecution) naming any workspaceName — the emulator answers 404 'Workspace with ID <name> not found' with content-type application/json, instead of 404 {"message":"Unknown Operation"} with content-type 'application/json; charset=utf-8'.
2. Call ListWorkspaces with no parameters — the emulator answers 200 with a workspaceSummaries list instead of 400 InvalidRequestException 'This feature is not supported yet'.
3. Call DescribeLoggingOptions?workspaceName=<a name no workspace holds> — the emulator answers 404 instead of 200 with the account's loggingOptions.
