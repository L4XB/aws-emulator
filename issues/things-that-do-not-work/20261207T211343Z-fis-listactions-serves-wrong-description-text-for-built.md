Issue-Source: trace-sweep-divergence
Issue-Trace: fis-catalog-list-actions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fis-catalog-list-actions
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:lambda:invocation-add-delay"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:lambda:invocation-error"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:lambda:invocation-http-integration-response"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:memorydb:multi-region-cluster-pause-replication"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:disrupt-connectivity"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:disrupt-vpc-endpoint"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:route-table-disrupt-cross-region-connectivity"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:rds:failover-db-cluster"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:s3:bucket-pause-replication"].description
Issue-Commit: 5838303207e8956a5654cfa1bd7274322462681d

# FIS ListActions serves wrong description text for built-in actions in the action catalog

> _Note: this issue was identified against the code base at commit `5838303207e8956a5654cfa1bd7274322462681d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActions

## Description
Cause 1 of 1: ListActions returns the AWS FIS built-in action catalog, but the emulator's catalog carries paraphrased `description` strings instead of the ones AWS serves, for at least ten actions (aws:lambda:invocation-add-delay, aws:lambda:invocation-error, aws:lambda:invocation-http-integration-response, aws:memorydb:multi-region-cluster-pause-replication, aws:network:disrupt-connectivity, aws:network:disrupt-vpc-endpoint, aws:network:route-table-disrupt-cross-region-connectivity, aws:network:transit-gateway-disrupt-cross-region-connectivity, aws:rds:failover-db-cluster, aws:s3:bucket-pause-replication).

AWS: GET /actions returns 200 with ListActionsResponse.actions, a list of ActionSummary (Smithy: fis#ListActions -> ListActionsResponse.actions: ActionSummaryList; ActionSummary.description -> ActionDescription, @length 0..512, pattern ^[\s\S]+$, doc "The description for the action."). The description text itself is catalog data the service owns and is not enumerated in the Smithy model, so this is recorded behavior only: the recorded 200 response gives, per action id, the exact text AWS publishes for that built-in action — e.g. aws:lambda:invocation-add-delay is described as "Adds delay to the start of a function invocation.", aws:lambda:invocation-error as "Returns an error response for a function invocation.", aws:network:disrupt-connectivity as "Introduces connectivity issues in your application.", aws:network:disrupt-vpc-endpoint as "Disrupt AWS PrivateLink connectivity.", aws:s3:bucket-pause-replication and aws:memorydb:multi-region-cluster-pause-replication likewise with AWS's own wording. The whole string is fixed text per action id: it contains no request-derived or per-run values, so it is reproducible verbatim and is a requirement.

Emulator: status and response shape are correct (200, same action ids and ARNs, matching list membership), but the `description` of those actions is locally invented prose. Replay reports value_mismatch on $.actions[arn=...].description for each, e.g. for aws:lambda:invocation-add-delay expected 'Adds delay to the start of a function invocation.' and got 'Adds delay to the invocations of a set of Lambda functions.'; for aws:network:disrupt-connectivity expected 'Introduces connectivity issues in your application.' and got 'Disrupts network connectivity for a set of subnets.'; for aws:network:disrupt-vpc-endpoint expected 'Disrupt AWS PrivateLink connectivity.' and got 'Disrupts connectivity to a VPC endpoint.'; for aws:memorydb:multi-region-cluster-pause-replication expected 'Pauses the replication link of the current region member cluster from the rest of the multi-region cluster.' and got 'Pauses replication for a MemoryDB multi-region cluster.'. The same substitution appears on the remaining listed action ids.

Why: the action catalog is the authoritative description of what each fault action does, and clients consume it as data — console/CLI listings, catalog caches and golden-file or snapshot assertions over ListActions output, plus tooling that matches an action by its documented description. Against the emulator every such consumer sees text that exists nowhere in AWS, so catalog diffs are permanently dirty and any assertion on the published description fails even though the client is correct. Because status, ids and ARNs all match, the defect is silent: nothing signals that the payload is not AWS's.

Fix: the FIS built-in action catalog seed data that backs ListActions (and GetAction, which serves the same ActionSummary fields and will carry the same wrong text) in the fis service crate — correct each affected action's description string to AWS's published wording rather than a paraphrase, and audit the rest of the seeded catalog for the same hand-written drift.

Traces: fis-catalog-list-actions#task#1 (ListActions, expected 200 / actual 200, ten description value_mismatch keys).

## Evidence
Fixture fis-catalog-list-actions step task#1, operation ListActions, verdict mismatch, expected_status 200 / actual_status 200.

Diverging JSON pointers (expected -> actual):
- $.actions[arn=".../action/aws:lambda:invocation-add-delay"].description: 'Adds delay to the start of a function invocation.' -> 'Adds delay to the invocations of a set of Lambda functions.'
- $.actions[arn=".../action/aws:lambda:invocation-error"].description: 'Returns an error response for a function invocation.' -> 'Returns an error from the invocations of a set of Lambda functions.'
- $.actions[arn=".../action/aws:lambda:invocation-http-integration-response"].description: 'Returns an overridden HTTP integration response for a function invocation.' -> 'Returns the specified HTTP integration response from the invocations of a set of Lambda functions.'
- $.actions[arn=".../action/aws:memorydb:multi-region-cluster-pause-replication"].description: 'Pauses the replication link of the current region member cluster from the rest of the multi-region cluster.' -> 'Pauses replication for a MemoryDB multi-region cluster.'
- $.actions[arn=".../action/aws:network:disrupt-connectivity"].description: 'Introduces connectivity issues in your application.' -> 'Disrupts network connectivity for a set of subnets.'
- $.actions[arn=".../action/aws:network:disrupt-vpc-endpoint"].description: 'Disrupt AWS PrivateLink connectivity.' -> 'Disrupts connectivity to a VPC endpoint.'
- $.actions[arn=".../action/aws:network:route-table-disrupt-cross-region-connectivity"].description: 'Disrupts cross region connectivity via route tables' -> 'Disrupts traffic between the subnets a set of route tables serve and another Region.'
- $.actions[arn=".../action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description, $.actions[arn=".../action/aws:rds:failover-db-cluster"].description and $.actions[arn=".../action/aws:s3:bucket-pause-replication"].description diverge the same way (see the cluster's divergence_key).

The ARNs above are environment-specific only in their account/region prefix (arn:aws:fis:us-west-2:000000000000:action/<id>); the requirement is keyed by the action id, and the description strings are fixed text with no per-run values.

Smithy citation: fis#ListActions GET /actions -> 200, ListActionsResponse.actions: ActionSummaryList; ActionSummary.description -> ActionDescription @length 0..512, pattern ^[\s\S]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture fis-catalog-list-actions, step task#1 — or call FIS ListActions directly: GET /actions on the fis endpoint (aws fis list-actions).
3. Read the returned actions list and compare each entry's `description` against AWS's published catalog text for that action id.
4. Observe 200 with correct ids/ARNs but paraphrased descriptions for aws:lambda:invocation-add-delay, aws:lambda:invocation-error, aws:lambda:invocation-http-integration-response, aws:memorydb:multi-region-cluster-pause-replication, aws:network:disrupt-connectivity, aws:network:disrupt-vpc-endpoint, aws:network:route-table-disrupt-cross-region-connectivity, aws:network:transit-gateway-disrupt-cross-region-connectivity, aws:rds:failover-db-cluster and aws:s3:bucket-pause-replication.
5. Call GetAction on any of those ids to confirm the same seed text is served there too.
