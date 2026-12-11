Issue-Source: trace-sweep-divergence
Issue-Trace: fis-catalog-list-actions
Issue-Step: task#1
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fis-catalog-list-actions
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:rds:failover-db-cluster"].description
Issue-Key: fis|ListActions|2xx->2xx|$.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:s3:bucket-pause-replication"].description
Issue-Finder-Service: com.amazonaws.fis#FaultInjectionSimulator
Issue-Trace-Services: com.amazonaws.fis#FaultInjectionSimulator
Issue-Commit: 628b9299253ec50b7cb76353ad2bca0b9b3410ef

# FIS built-in action catalog serves paraphrased action descriptions

> _Note: this issue was identified against the code base at commit `628b9299253ec50b7cb76353ad2bca0b9b3410ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListActions

## Description
One cause (Cause 1 of 1).

Cause 1 of 1: ListActions returns the wrong `description` text for built-in actions in the FIS action catalog.

AWS: ListActions (GET /actions, 200) returns `actions`, a list of ActionSummary, whose `description` member is `ActionDescription` (string, @length 0..512, @pattern ^[\s\S]+$) documented as "The description for the action." (Smithy: services/service-com-amazonaws-fis-faultinjectionsimulator/smithy-model/com-amazonaws-fis-faultinjectionsimulator.json, ListActions -> ActionSummaryList/ActionSummary.description -> ActionDescription). The model constrains only the shape, not the text, so the required per-action text is recorded behavior only: FIS is a catalog service and every AWS-defined action id has one fixed, AWS-authored description that is identical on every call and in every account, and the recording captures it. The recorded catalog gives, verbatim: for action id aws:network:transit-gateway-disrupt-cross-region-connectivity -> "Introduces connectivity issues in your Transit Gateway attachments."; for aws:rds:failover-db-cluster -> "Failover a DB Cluster to one of the replicas."; for aws:s3:bucket-pause-replication -> "Pause object replication from source buckets to destination buckets." These strings are wholly fixed text — an action description has no variable part interpolated from the request or from state (the action id/arn are separate members), so the requirement is the exact fixed string per action id, not a template.

Emulator: status and response shape are correct (200, same action set, same arns), but the `description` value of these catalog entries is a different, paraphrased sentence. For the same three entries it serves "Disrupts traffic between a set of transit gateways and another Region.", "Fails over a set of Amazon Aurora DB clusters." and "Pauses replication from a set of S3 buckets." respectively. The replay reports these as value_mismatch at $.actions[arn=...].description for each of the three arns. Because the divergence is in the seeded catalog text rather than in the request path, the same wrong strings are expected to be served by any other read of these actions (e.g. GetAction, GET /actions/{id}), not only by ListActions.

Why: the FIS action catalog is reference data clients read and display or match on. A client that renders the catalog shows text AWS never returns; a client or test that asserts on, snapshots, diffs or searches an action's AWS-documented description (for example to let a user pick an action by its documented effect, or to assert a catalog export is unchanged) mismatches against the emulator even though the action ids, arns, targets and parameters are right. Nothing in the response signals that the text is a local paraphrase, so the failure looks like a catalog drift on AWS's side rather than an emulator fidelity gap.

Fix: the FIS service state — the built-in action catalog seed data that backs the action-catalog reads (ListActions and GetAction). The seeded `description` for each AWS-defined action id must carry AWS's own description string verbatim rather than a hand-written summary; no handler, validation or serializer change is needed, since the shape and status are already correct. Audit every seeded action, not only the three the corpus happened to assert on: the three mismatches are a sample of a catalog written in paraphrase, so entries no fixture covers are likely wrong in the same way.

Traces: fis-catalog-list-actions#task#1 (ListActions, expected 200 / actual 200, three value_mismatch entries on $.actions[...].description).

## Evidence
Fixture fis-catalog-list-actions, step task#1 (service fis, operation ListActions). Expected status 200, actual status 200 — body mismatch only.

Replay detail (verbatim):
  $.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:network:transit-gateway-disrupt-cross-region-connectivity"].description: value_mismatch (expected 'Introduces connectivity issues in your Transit Gateway attachments.', got 'Disrupts traffic between a set of transit gateways and another Region.')
  $.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:rds:failover-db-cluster"].description: value_mismatch (expected 'Failover a DB Cluster to one of the replicas.', got 'Fails over a set of Amazon Aurora DB clusters.')
  $.actions[arn="arn:aws:fis:us-west-2:000000000000:action/aws:s3:bucket-pause-replication"].description: value_mismatch (expected 'Pause object replication from source buckets to destination buckets.', got 'Pauses replication from a set of S3 buckets.')

All three expected strings are fixed text keyed by action id; the account id and region in the matching arns are environment values and are not part of the requirement. Divergence key: service=fis|ListActions|status=200->200|keys=$.actions[...].description (x3). Cluster size 1 (affected: fis-catalog-list-actions#task#1). Model reference: ActionSummary.description -> ActionDescription (string, length 0..512, pattern ^[\s\S]+$), "The description for the action."

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm it is serving (/__admin/health returns 200).
2. Replay fixture fis-catalog-list-actions, step task#1 — i.e. call FIS ListActions (GET /actions) against the emulator with no filters.
3. In the 200 response, locate the entries in `actions` whose action ids are aws:network:transit-gateway-disrupt-cross-region-connectivity, aws:rds:failover-db-cluster and aws:s3:bucket-pause-replication.
4. Compare each entry's `description` to the recorded AWS catalog text for that action id. The emulator returns a paraphrase instead of AWS's string in all three cases, so the step is reported as a mismatch while the status stays 200.
5. Also read the same actions individually via GetAction (GET /actions/{id}) to confirm the wrong description comes from the seeded catalog and is not specific to the ListActions projection.
