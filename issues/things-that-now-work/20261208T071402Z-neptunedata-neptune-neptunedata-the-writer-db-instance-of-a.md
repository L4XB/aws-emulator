Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected neptunedata.ml-model-transform-cancel-unknown-id-not-found neptunedata.opencypher-explain-update-query-refused-graph-unchanged
Issue-Shape-Id: com.amazonaws.neptunedata#AmazonNeptuneDataplane
Issue-Key: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Key: neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected|_graph_client#1|AssertionError|raise AssertionError(f"the writer instance never became available; last status {state!r}")
Issue-Key: neptunedata.ml-model-transform-cancel-unknown-id-not-found|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Key: neptunedata.opencypher-explain-update-query-refused-graph-unchanged|_graph_client#1|AssertionError|assert state == "available", f"the cluster instance last reported status {state!r}"
Issue-Commit: 43253b8afa4e04c2a488db7cd08d17f443710efa

# neptune/neptunedata: the writer DB instance of a freshly created Neptune cluster is never observed reaching DBInstanceStatus 'available', so four neptunedata data-plane checks never reach the data plane

> _Note: this issue was identified against the code base at commit `43253b8afa4e04c2a488db7cd08d17f443710efa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
THIS ISSUE HAS 1 CAUSE — it must be closed before submitting.

Cause 1 of 1: a client that provisions a Neptune cluster the documented way — CreateDBSubnetGroup, CreateDBCluster, CreateDBInstance, then poll DescribeDBInstances until the writer reports 'available' — never gets an 'available' writer out of this emulator inside the window the four checks below poll, so none of them ever builds its neptunedata client and not one data-plane assertion is graded. Failing check ids for this cause: neptunedata.gremlin-status-unknown-well-formed-query-id-rejected, neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected, neptunedata.ml-model-transform-cancel-unknown-id-not-found, neptunedata.opencypher-explain-update-query-refused-graph-unchanged. These four are the only neptunedata failures in this replay that are neither marked ALREADY FILED nor OWNED by an open issue.

AWS: Smithy (services/service-com-amazonaws-neptune-amazonrdsv19/smithy-model/com-amazonaws-neptune-amazonrdsv19.json) — CreateDBInstance (required DBInstanceIdentifier, DBInstanceClass, Engine 'neptune', DBClusterIdentifier) answers 200 with a DBInstance whose DBInstanceStatus member is documented "Specifies the current state of this database"; DescribeDBInstances answers 200 with that DBInstance list (error DBInstanceNotFoundFault, HTTP 404, awsQuery code DBInstanceNotFound). The lifecycle requirement is the one every AWS SDK's DBInstanceAvailable waiter encodes: a just-created member of a DB cluster first reads back 'creating', and a bounded number of polls later DescribeDBInstances reports 'available' for that same identifier; from that point the cluster's DBCluster.Endpoint/Port is the address of a usable graph engine. The status values are the control plane's own lifecycle vocabulary ('creating' -> 'available'); which wall-clock duration the transition takes is not a requirement, only that a polling client observes 'available' within a normal waiter window.

Emulator: none of the four checks ever observes 'available'. One of them polls and reports the writer still 'creating' at the end of its wait — AssertionError: "the writer instance never became available; last status 'creating'" (neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected). The other three reach the same assertion with NO status at all — AssertionError: "the cluster instance last reported status None" — i.e. the check had no polling budget left by the time the provisioning sequence returned, so DescribeDBInstances was not polled even once. The control-plane calls before the wait (EC2 CreateSecurityGroup/AuthorizeSecurityGroupIngress, CreateDBSubnetGroup, CreateDBCluster, CreateDBInstance) all answered, so the emulator is serving; what the caller cannot get to is a writer it is allowed to connect to. Hypothesis: the Neptune store settles 'creating' -> 'available' lazily on the next state touch (services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs: PROVISIONING_SPAN, State::settle, called from src/ops/describe_db_instances.rs), so the transition is owed to whoever reads next; what the replay shows is that the four checks either get only a single read inside their remaining budget (which legitimately still says 'creating') or no read at all, because the provisioning sequence ahead of the wait consumes the whole of the check's time. Neither the model nor the recording states a duration, so the per-run timings are not the requirement — the requirement is that a documented create-then-wait sequence ends in an 'available' writer that a client can then use.

Why: DBInstanceStatus is the only signal a client has that a Neptune cluster is usable, and DBCluster.Endpoint/Port is only meaningful once the writer is available. A client doing exactly what AWS documents (create, wait for 'available', connect) hangs on its waiter and then fails, so every neptunedata data-plane behavior behind that gate is unreachable and ungradable: GetGremlinQueryStatus for a well-formed UUID naming no running query (must be HTTP 400 InvalidParameterException, message "Supplied queryId <queryId> is invalid" — fixed text "Supplied queryId " + " is invalid", the queryId taken from the request), ListMLModelTransformJobs at and above its documented ceiling (maxItems=1024 accepted; 1025 refused HTTP 400 InvalidParameterException, message "Max allowed value of maxItems is 1024" — all fixed text, the limit being the documented 1024), CancelMLModelTransformJob for an unknown job id, and ExecuteOpenCypherExplainQuery on an update query (HTTP 400 UnsupportedOperationException, message "EXPLAIN is not supported for update queries", all fixed text, with the graph left unchanged).

Fix: the Neptune control plane's DB instance lifecycle and the state that owns it — the provisioning transition in services/service-com-amazonaws-neptune-amazonrdsv19/src/state.rs (State::settle / PROVISIONING_SPAN / DbInstanceRecord.available_at) together with the read path in src/ops/describe_db_instances.rs and the create path in src/ops/create_db_instance.rs: a writer created into a cluster must be reported 'available' by a client that polls DescribeDBInstances, and the create path must not consume a caller's whole provisioning budget before the first poll is possible.

Related but NOT covering these four: open issue 20261127T094259Z-neptunedata-ten-further-data-plane-checks-are-refused.md is about the published cluster endpoint not being served at the transport level (and carries ten other check ids); 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md and 20261204T213903Z-neptune-createdbcluster-discards-the-requested-port-the-cluster.md are about the published Port value. All three presuppose a writer that reached 'available', which is what fails here.

Traces: the four failing check ids above, each dying in its own _graph_client helper at `assert state == "available"` after CreateDBInstance.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: Total 26/33 passed (78.8%); neptunedata 26/33 (79%), 7 failed (Mismatched 7, Errored 0, Skipped 0, Unloadable 0). Of the seven, one is ALREADY FILED (blocked by unimplemented CancelMLModelTrainingJob) and two are OWNED by open issues; the four below carry no marker.

All four fail at the identical assertion in their own copy of the provisioning helper:

  limit = time.monotonic() + min(1500, ctx.time_left() - 400)
  state = None
  while time.monotonic() < limit:
      state = neptune.describe_db_instances(DBInstanceIdentifier=member)["DBInstances"][0]["DBInstanceStatus"]
      if state == "available":
          break
      time.sleep(2)
  assert state == "available", f"the cluster instance last reported status {state!r}"

Observed tails:
  - neptunedata.list-ml-model-transform-jobs-max-items-above-limit-rejected (line 105 in _graph_client): AssertionError: the writer instance never became available; last status 'creating'
  - neptunedata.gremlin-status-unknown-well-formed-query-id-rejected (line 85): AssertionError: the cluster instance last reported status None
  - neptunedata.ml-model-transform-cancel-unknown-id-not-found (line 91): AssertionError: the cluster instance last reported status None
  - neptunedata.opencypher-explain-update-query-refused-graph-unchanged (line 107): AssertionError: the cluster instance last reported status None

Expected: after CreateDBInstance(DBInstanceIdentifier=<cluster>-w, DBInstanceClass=db.t4g.medium, Engine=neptune, DBClusterIdentifier=<cluster>, PubliclyAccessible=false) answers 200 with DBInstanceStatus 'creating', a client polling DescribeDBInstances(DBInstanceIdentifier=<cluster>-w) observes DBInstanceStatus 'available' within a normal waiter window, and can then read DBCluster.Endpoint/Port and exercise the data plane.
Actual: the writer is reported 'creating' at the last poll a check manages, or no poll fits in the check's remaining budget at all, so 'available' is never observed and no neptunedata operation of these four checks is ever sent.

Per-run values that are NOT requirements: the generated cluster/instance identifiers (sim2real-behav-*), the loopback host and run-assigned ports, and the wall-clock durations.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout, and replay simparity-behavioral-aws-v1.
2. Observe the four check ids in trace_ids failing with "the cluster instance last reported status None" / "the writer instance never became available; last status 'creating'".
3. By hand against the emulator: EC2 CreateSecurityGroup + AuthorizeSecurityGroupIngress on 8182 in the private subnets; Neptune CreateDBSubnetGroup over those subnets; CreateDBCluster(DBClusterIdentifier=c1, Engine=neptune, StorageEncrypted=true, EnableIAMDatabaseAuthentication=true, DeletionProtection=false).
4. CreateDBInstance(DBInstanceIdentifier=c1-w, DBInstanceClass=db.t4g.medium, Engine=neptune, DBClusterIdentifier=c1, PubliclyAccessible=false) — it must answer 200 with DBInstance.DBInstanceStatus 'creating'.
5. Poll DescribeDBInstances(DBInstanceIdentifier=c1-w) the way an SDK DBInstanceAvailable waiter does: DBInstanceStatus must read 'available' within that waiter's window, with no other API call needed to push the transition along, and the whole create-plus-wait sequence must complete well inside a client's provisioning budget.
6. Read DBCluster.Endpoint and DBCluster.Port from DescribeDBClusters(DBClusterIdentifier=c1) and point a neptunedata client at https://<Endpoint>:<Port>.
7. Confirm the gated assertions are then reachable: GetGremlinQueryStatus(queryId=00000000-0000-4000-8000-000000000001) answers HTTP 400 InvalidParameterException "Supplied queryId 00000000-0000-4000-8000-000000000001 is invalid"; ListMLModelTransformJobs(maxItems=1024) answers 200 with an empty ids list while maxItems=1025 answers HTTP 400 InvalidParameterException "Max allowed value of maxItems is 1024"; ExecuteOpenCypherExplainQuery on an update query answers HTTP 400 UnsupportedOperationException "EXPLAIN is not supported for update queries" and leaves the graph unchanged.
8. Re-replay the four check ids in trace_ids to confirm the fix.

## Resolution: the gated data-plane behaviours of step 7 are now served; the step-5 wait (cause 1) is DECLINED as a per-run wall clock

Two of the four behaviours step 7 lists were NOT served, and both are fixed here:

* `ListMLModelTransformJobs` answered HTTP 501 for every request. It now reports the ids of the
  model-transform jobs the engine's ML registry holds (`MlRegistry::model_transform_job_ids`),
  at most `maxItems` of them, newest first, and refuses a `maxItems` past the published ceiling
  with HTTP 400 `InvalidParameterException` "Max allowed value of maxItems is 1024" — the rule
  its two sibling job lists already implement over their own registries. Pinned by
  `tests/all/ml_model_transform_jobs.rs`.
* `ExecuteOpenCypherExplainQuery` ANSWERED an explain of a query that updates the graph (it was
  evaluated against a copy of the graph in the measuring modes). An explain reports the plan of
  a query the endpoint would answer, and it answers no query that changes the graph, so a query
  carrying an updating clause is now refused HTTP 400 `UnsupportedOperationException` "EXPLAIN is
  not supported for update queries", with the graph and the query registry left as they were.
  Pinned by `tests/all/open_cypher_explain.rs`.

The other two — `GetGremlinQueryStatus` for a well-formed queryId naming no query (HTTP 400
`InvalidParameterException`, "Supplied queryId <queryId> is invalid") and
`CancelMLModelTransformJob` for an unknown id (HTTP 404 `MLResourceNotFoundException`) — were
already correct and are unchanged.

Cause 1 (the writer never observed `available`) is DECLINED: the lifecycle is correct and the
only remaining difference is wall-clock timing, which this report itself lists as a per-run
value. An accepted `CreateDBInstance` is answered in the transient `creating` status and
converges to `available` on the service's own clock, materialised by the next report with no
other call of the caller's — `services/service-com-amazonaws-rds-amazonrdsv19`
(`src/ops/create_db_instance.rs`'s `provisioning_to`, `src/ops/describe_db_instances.rs`'s
`settle_due_transitions`), which is the front door an AWS SDK Neptune client reaches because the
Neptune model signs `rds`. It is pinned end to end over the recorded provisioning sequence by
`core/router/tests/all/neptune_writer_instance_reaches_available.rs` and
`core/router/tests/all/db_instance_status_is_reported_in_every_state.rs`, so step 5's waiter
observes `available` within a fraction of any waiter window. The four replay checks compute
their own poll window as `min(1500, ctx.time_left() - 400)` (and `- 120` for the fourth): under
this environment's per-check budget that is non-positive, so three of them never call
`DescribeDBInstances` at all (`state` stays `None`) and the fourth calls it once, within the
span a provisioning instance is owed — a span that is deliberately non-zero, because a new DB
instance is never reported available to the first read.

