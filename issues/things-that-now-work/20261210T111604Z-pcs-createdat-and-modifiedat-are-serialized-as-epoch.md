Issue-Source: trace-sweep-divergence
Issue-Trace: pcs-cluster-and-node-group-lifecycle
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pcs-cluster-and-node-group-lifecycle pcs-compute-node-group-and-queue-lifecycle pcs-node-group-and-queue-update pcs-queue-listing-and-tagging-lifecycle
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|ListClusters|2xx->2xx|$.clusters[arn="arn:aws:pcs:us-west-2:000000000000:cluster/pcs_e220a8397b1dcdaf"].createdAt
Issue-Key: pcs|ListClusters|2xx->2xx|$.clusters[arn="arn:aws:pcs:us-west-2:000000000000:cluster/pcs_e220a8397b1dcdaf"].modifiedAt
Issue-Key: pcs|CreateComputeNodeGroup|2xx->2xx|$.computeNodeGroup.createdAt
Issue-Key: pcs|CreateComputeNodeGroup|2xx->2xx|$.computeNodeGroup.modifiedAt
Issue-Key: pcs|GetComputeNodeGroup|2xx->2xx|$.computeNodeGroup.createdAt
Issue-Key: pcs|GetComputeNodeGroup|2xx->2xx|$.computeNodeGroup.modifiedAt
Issue-Key: pcs|ListComputeNodeGroups|2xx->2xx|$.computeNodeGroups[*].createdAt
Issue-Key: pcs|ListComputeNodeGroups|2xx->2xx|$.computeNodeGroups[*].modifiedAt
Issue-Key: pcs|CreateQueue|2xx->2xx|$.queue.createdAt
Issue-Key: pcs|CreateQueue|2xx->2xx|$.queue.modifiedAt
Issue-Key: pcs|GetQueue|2xx->2xx|$.queue.createdAt
Issue-Key: pcs|GetQueue|2xx->2xx|$.queue.modifiedAt
Issue-Key: pcs|UpdateComputeNodeGroup|2xx->2xx|$.computeNodeGroup.createdAt
Issue-Key: pcs|UpdateComputeNodeGroup|2xx->2xx|$.computeNodeGroup.modifiedAt
Issue-Key: pcs|UpdateQueue|2xx->2xx|$.queue.createdAt
Issue-Key: pcs|UpdateQueue|2xx->2xx|$.queue.modifiedAt
Issue-Key: pcs|ListQueues|2xx->2xx|$.queues[arn="arn:aws:pcs:us-west-2:000000000000:cluster/pcs_e220a8397b1dcdaf/queue/pcs_06c45d188009454f"].createdAt
Issue-Key: pcs|ListQueues|2xx->2xx|$.queues[arn="arn:aws:pcs:us-west-2:000000000000:cluster/pcs_e220a8397b1dcdaf/queue/pcs_06c45d188009454f"].modifiedAt
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# pcs createdAt and modifiedAt are serialized as epoch numbers instead of date-time strings

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListClusters

## Description
Every PCS read and write path that projects a stored record serves the required `createdAt`/`modifiedAt` members as a JSON NUMBER (epoch seconds carrying a microsecond fraction) where AWS serves an RFC3339 `date-time` STRING. One shared fault, nine replayed operations; each cause below is a distinct operation/response projection that must be re-replayed after the fix.

Shared root cause, stated once and true of all nine causes:

AWS: Smithy model `com.amazonaws.pcs` (protocol awsJson1_0): `Cluster$createdAt`, `Cluster$modifiedAt`, `ComputeNodeGroup$createdAt`, `ComputeNodeGroup$modifiedAt` and the corresponding `Queue`/`ClusterSummary`/`ComputeNodeGroupSummary`/`QueueSummary` members all target `Timestamp` and all carry `@timestampFormat("date-time")` with `required: true`. A `date-time` timestamp is serialized on the wire as an RFC3339/ISO-8601 instant string (e.g. `"2026-01-02T03:04:05.678Z"`), NOT as the awsJson default epoch-seconds number. The fixture's expectation for these members is a shape assertion (`<shaped-not-asserted>`): the instant's value is per-run and is not a requirement, its wire SHAPE is.

Emulator: answers 200 with these members as bare floating-point epoch seconds (the replay records values of the form `1796901009.836347`). `state.rs::now_date_time()` builds the value with `DateTime::from_secs_f64(SystemTime::now()...as_secs_f64())` and the projections (`ClusterRecord::to_api`/`to_summary`, `ComputeNodeGroupRecord::to_api`/`to_summary`, `QueueRecord::to_api`/`to_summary`) hand that `DateTime` straight out, so it is emitted in the protocol's default epoch form, with sub-millisecond digits, instead of the member's declared `date-time` form. One step (`pcs-cluster-and-node-group-lifecycle#task#14`) even reports it as a type mismatch, i.e. a number where a string is required.

Why: a client that reads these members as the model declares them — an SDK or a hand-written consumer parsing an ISO-8601 instant string — gets a type error or a wrong instant for every cluster, compute node group and queue it reads, on create, get, update and list alike. The members are `required`, so there is no path that avoids them: no PCS resource can be described correctly against this emulator.

Fix: the record->response timestamp projection in the pcs crate — the `DateTime` minted by `now_date_time()` and the serialization of `createdAt`/`modifiedAt` in the six `to_api`/`to_summary` projections — must honour the members' `@timestampFormat("date-time")` and emit an RFC3339 instant string (with at most millisecond fractional precision, as AWS renders it).

Cause 1 of 9: ListClusters — `$.clusters[...].createdAt`, `$.clusters[...].modifiedAt` are epoch numbers. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#12`.
Cause 2 of 9: CreateComputeNodeGroup — `$.computeNodeGroup.createdAt`, `$.computeNodeGroup.modifiedAt`. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#16` (cluster also seen at `pcs-compute-node-group-and-queue-lifecycle#task#12`).
Cause 3 of 9: GetComputeNodeGroup — `$.computeNodeGroup.createdAt`, `$.computeNodeGroup.modifiedAt`. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#17` (also `pcs-compute-node-group-and-queue-lifecycle#task#13`, `pcs-node-group-and-queue-update#task#20`).
Cause 4 of 9: ListComputeNodeGroups — `$.computeNodeGroups[0].createdAt`, `$.computeNodeGroups[0].modifiedAt`. Fixture `pcs-compute-node-group-and-queue-lifecycle`, step `task#14`.
Cause 5 of 9: CreateQueue — `$.queue.createdAt`, `$.queue.modifiedAt`. Fixture `pcs-compute-node-group-and-queue-lifecycle`, step `task#15` (also `pcs-queue-listing-and-tagging-lifecycle#task#15`).
Cause 6 of 9: GetQueue — `$.queue.createdAt`, `$.queue.modifiedAt`. Fixture `pcs-compute-node-group-and-queue-lifecycle`, step `task#16` (also `pcs-node-group-and-queue-update#task#22`, `pcs-queue-listing-and-tagging-lifecycle#task#16`).
Cause 7 of 9: UpdateComputeNodeGroup — `$.computeNodeGroup.createdAt`, `$.computeNodeGroup.modifiedAt`. Fixture `pcs-node-group-and-queue-update`, step `task#19`.
Cause 8 of 9: UpdateQueue — `$.queue.createdAt`, `$.queue.modifiedAt`. Fixture `pcs-node-group-and-queue-update`, step `task#21`.
Cause 9 of 9: ListQueues — `$.queues[...].createdAt`, `$.queues[...].modifiedAt`. Fixture `pcs-node-group-and-queue-update`, step `task#23` (also `pcs-queue-listing-and-tagging-lifecycle#task#17`).

Note: the same fault also shows up inside the two cluster-response clusters filed separately (`pcs-cluster-and-node-group-lifecycle#task#10`/`#task#11`/`#task#14`/`#task#15`) and inside `pcs-node-group-and-queue-update#task#18`; those steps are listed in their own issues because they carry additional, independent causes.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict `mismatch`, expected status 200 / actual status 200 on all nine clusters.

Example (ListClusters, pcs-cluster-and-node-group-lifecycle#task#12):
  $.clusters[arn="arn:aws:pcs:...:cluster/pcs_..."].createdAt: value_mismatch (expected '<shaped-not-asserted>', got 1796901009.836347)
  $.clusters[arn="arn:aws:pcs:...:cluster/pcs_..."].modifiedAt: value_mismatch (expected '<shaped-not-asserted>', got 1796901009.8617513)

Example (UpdateCluster response, same fixture task#14) reported as a TYPE mismatch:
  $.cluster.createdAt: type_mismatch (expected None, got 1796901009.836347)

Expected shape: an RFC3339 `date-time` string, per `@timestampFormat("date-time")` on `Cluster$createdAt`/`$modifiedAt`, `ComputeNodeGroup$createdAt`/`$modifiedAt` and the queue/summary equivalents (smithy_query shape Cluster, ComputeNodeGroup).
Actual: a JSON number with microsecond fractional digits.

Source: services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/state.rs:1294-1299 (`now_date_time`), :479-494, :717-752, :783-798 (the `to_api`/`to_summary` projections).

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Inspect fixture `pcs-cluster-and-node-group-lifecycle` step `task#12` (ListClusters) — equivalently CreateCluster/GetCluster/CreateComputeNodeGroup/GetComputeNodeGroup/ListComputeNodeGroups/CreateQueue/GetQueue/UpdateComputeNodeGroup/UpdateQueue/ListQueues in the fixtures listed above.
4. Read `createdAt`/`modifiedAt` in the response body: the emulator returns a JSON number (epoch seconds, microsecond fraction) where the model's `@timestampFormat("date-time")` requires an RFC3339 instant string.
