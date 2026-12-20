Issue-Source: trace-sweep-divergence
Issue-Trace: pcs-cluster-and-node-group-lifecycle
Issue-Step: task#14
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pcs-cluster-and-node-group-lifecycle
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.createdAt
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.modifiedAt
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 17ee8de0e61790c4fd402503a6ed322e0715f98f

# PCS UpdateCluster success response carries cluster.createdAt and cluster.modifiedAt that the recorded response does not

> _Note: this issue was identified against the code base at commit `17ee8de0e61790c4fd402503a6ed322e0715f98f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCluster

## Description
Cause 1 of 1: the body the emulator returns for a successful UpdateCluster carries two members at $.cluster.createdAt and $.cluster.modifiedAt that the recorded AWS response for the same call does not carry at all, so the update path's Cluster projection is wider than the recorded one. The HTTP status is right (200 on both sides) and every other member of the returned cluster (name, id, arn, status, scheduler, size, networking, slurmConfiguration) matches; the whole divergence is these two extra timestamp members. The same cluster projection matches the recording on every other step of the same fixture (CreateCluster/GetCluster/ListClusters all pass, 178/179 steps), so this is specific to the UpdateCluster response and not to how the service renders a Cluster or formats a timestamp in general.

AWS: recorded behavior only for the presence question. Smithy (services/service-com-amazonaws-pcs-awsparallelcomputingservice/smithy-model/com-amazonaws-pcs-awsparallelcomputingservice.json): service AWSParallelComputingService, protocol awsJson1_0; UpdateCluster -> UpdateClusterResponse with optional member `cluster` (shape Cluster); Cluster$createdAt and Cluster$modifiedAt are `Timestamp` with @timestampFormat("date-time") and are marked @required. The recorded 200 response for this UpdateCluster step nevertheless carries NO value at $.cluster.createdAt or $.cluster.modifiedAt, which is the wire behavior the corpus records for this operation. Hypothesis: PCS renders a reduced cluster view on the update path, where a model @required on an output member is not honoured on the wire (a common gap between AWS output models and real responses) — neither the model nor the recording states a reason, so the only requirement established here is the recorded shape of the response.

Emulator: the replayed UpdateCluster answer serializes both members, as ISO-8601 date-time strings, e.g. $.cluster.createdAt = '2026-12-16T20:53:22.633Z' and $.cluster.modifiedAt = '2026-12-16T20:53:22.685Z' (the values themselves are per-run clock values and are not the point — their presence is). The replay reports this as `$.cluster.createdAt: type_mismatch (expected None, got <string>)` and the same for $.cluster.modifiedAt: the comparison finds a value where the recorded response holds none.

Why: a client that diffs or snapshots the UpdateCluster response against AWS sees two fields a real call does not return, so assertions on the response's key set, snapshot/golden-file tests over the update result, and code that treats a present createdAt/modifiedAt on an update reply as service-supplied all behave differently against the emulator than against PCS. Conversely, a client that reads the update reply's modifiedAt as authoritative gets a value AWS never gave it, and only a subsequent GetCluster would reveal the service's real view.

Fix: the UpdateCluster handler's response construction and the Cluster projection it uses — the emulator builds its reply from the stored record via `ClusterRecord::to_api()` (which always populates created_at/modified_at) and hands it back as `UpdateClusterOutput { cluster: Some(..) }`, so the update path needs its own projection (or a serializer-level suppression of those two members on this operation) rather than the full read projection the GetCluster path legitimately uses. Whatever is chosen must leave CreateCluster/GetCluster/ListClusters untouched, since those steps match the recording today.

Traces: pcs-cluster-and-node-group-lifecycle#task#14 (UpdateCluster, expected 200 / actual 200, divergence key `service=pcs|UpdateCluster|status=200->200|keys=$.cluster.createdAt,$.cluster.modifiedAt`). No other open issue covers this step; the only PCS-related open issue is 20261209T085535Z-cloudformation-pcs-cloudformation-rejects-every-template-containing-aws-pcs-cluster.md, which is about CloudFormation resource types, not the PCS UpdateCluster response shape.

## Evidence
Replay of trace set simparity-wire-aws-v1 (179 steps, 178 passed, 1 mismatched, score 99.4%).

Divergence cluster (verbatim):
  fixture_id: pcs-cluster-and-node-group-lifecycle
  step_key:   task#14
  service:    pcs
  operation:  UpdateCluster
  verdict:    mismatch
  expected_status: 200, actual_status: 200
  detail:
    $.cluster.createdAt: type_mismatch (expected None, got '2026-12-16T20:53:22.633Z')
    $.cluster.modifiedAt: type_mismatch (expected None, got '2026-12-16T20:53:22.685Z')
  affected: [pcs-cluster-and-node-group-lifecycle#task#14] (affected_count 1)
  stub_path: (none), owned_by: (none)

Expected (recorded AWS): 200 with body {"cluster": { ... }} whose cluster object carries NO createdAt and NO modifiedAt member.
Actual (emulator):       200 with the same cluster object PLUS "createdAt": "<ISO-8601 date-time>" and "modifiedAt": "<ISO-8601 date-time>".
The quoted timestamp values are this run's clock values filling the template; the requirement at issue is the presence of the two members, not their values.

Model citations: Smithy Cluster$createdAt / Cluster$modifiedAt — target Timestamp, @timestampFormat("date-time"), @required; UpdateCluster output UpdateClusterResponse$cluster (optional) — from services/service-com-amazonaws-pcs-awsparallelcomputingservice/smithy-model/com-amazonaws-pcs-awsparallelcomputingservice.json.
Emulator code the reply comes from: services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/ops/update_cluster.rs (handler returns UpdateClusterOutput { cluster: Some(stored.to_api()) }) and services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/state.rs (ClusterRecord::to_api sets created_at/modified_at unconditionally).

## Steps to Reproduce
1. Build and start the emulator from this checkout (cargo run -p aws-emulator-router).
2. Replay fixture `pcs-cluster-and-node-group-lifecycle` from trace set simparity-wire-aws-v1 and stop at step `task#14`.
   Equivalently, by hand against the emulator's PCS endpoint:
   a. CreateCluster for a cluster name of your choice (Slurm scheduler, size SMALL, a networking block with a subnet and security group), then let one further request settle it to ACTIVE (e.g. GetCluster).
   b. Call UpdateCluster on that cluster with a change the handler applies (for example a newer scheduler.version, or a slurmConfiguration change), i.e. awsJson1_0 target `AWSParallelComputingService.UpdateCluster`.
3. Inspect the 200 response body: the emulator returns $.cluster.createdAt and $.cluster.modifiedAt as ISO-8601 date-time strings, while the recorded AWS response for the same step carries neither member.
4. Compare with the preceding GetCluster/CreateCluster steps in the same fixture, which match the recording and must keep doing so after the fix.
