Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__rds-data__secretsmanager.aurora-mysql-backtrack-removes-a-later-data-api-write-from-both-surfaces rds__rds-data__secretsmanager.aurora-postgresql-failover-preserves-data-api-writes-on-both-surfaces rds__rds-data__secretsmanager.concurrent-data-api-and-native-increments-lose-no-update rds__rds-data__secretsmanager.concurrent-data-api-and-native-mysql-increments-lose-no-update rds__rds-data__secretsmanager.data-api-and-native-mysql-sessions-read-each-others-writes rds__rds-data__secretsmanager.data-api-insert-is-read-by-a-native-postgres-session rds__rds-data__secretsmanager.data-api-open-transaction-is-invisible-to-a-native-mysql-session-until-commit rds__rds-data__secretsmanager.data-api-open-transaction-is-invisible-to-a-native-session-until-commit rds__rds-data__secretsmanager.data-api-rollback-and-a-native-rollback-leave-no-trace-on-aurora-mysql rds__rds-data__secretsmanager.data-api-rollback-and-a-native-rollback-leave-no-trace-on-aurora-postgresql rds__rds-data__secretsmanager.data-api-row-lock-makes-a-native-mysql-nowait-lock-rejected-until-commit rds__rds-data__secretsmanager.data-api-row-lock-makes-a-native-nowait-lock-rejected-until-commit rds__rds-data__secretsmanager.data-api-rows-survive-cluster-snapshot-restore rds__rds-data__secretsmanager.data-api-survives-secret-rotation-while-the-old-native-password-is-refused rds__rds-data__secretsmanager.execute-statement-rejected-when-http-endpoint-disabled-native-sql-still-works rds__rds-data__secretsmanager.mysql-lock-wait-timeout-rejects-an-update-of-a-row-a-data-api-transaction-holds rds__rds-data__secretsmanager.mysql-repeatable-read-snapshot-ignores-a-later-commit-until-it-ends rds__rds-data__secretsmanager.native-insert-is-read-by-the-data-api-postgres rds__rds-data__secretsmanager.native-uncommitted-write-is-invisible-to-a-second-session-under-read-committed rds__rds-data__secretsmanager.rollback-transaction-on-an-already-committed-transaction-id-is-refused-on-aurora-mysql rds__rds-data__secretsmanager.typed-values-agree-between-the-data-api-and-a-native-mysql-session rds__rds-data__secretsmanager.typed-values-agree-between-the-data-api-and-a-native-session
Issue-Key: rds__rds-data__secretsmanager.aurora-mysql-backtrack-removes-a-later-data-api-write-from-both-surfaces|run#20|PublishedUrlRejected|host, port = ctx.endpoint_host(cluster["Endpoint"], int(cluster.get("Port") or _PORT))
Issue-Key: rds__rds-data__secretsmanager.aurora-postgresql-failover-preserves-data-api-writes-on-both-surfaces|run#23|PublishedUrlRejected|host, port = ctx.endpoint_host(cluster["Endpoint"], int(cluster.get("Port") or _PORT))
Issue-Key: rds__rds-data__secretsmanager.concurrent-data-api-and-native-increments-lose-no-update|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.concurrent-data-api-and-native-mysql-increments-lose-no-update|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-and-native-mysql-sessions-read-each-others-writes|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-insert-is-read-by-a-native-postgres-session|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-open-transaction-is-invisible-to-a-native-mysql-session-until-commit|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-open-transaction-is-invisible-to-a-native-session-until-commit|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-rollback-and-a-native-rollback-leave-no-trace-on-aurora-mysql|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-rollback-and-a-native-rollback-leave-no-trace-on-aurora-postgresql|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-row-lock-makes-a-native-mysql-nowait-lock-rejected-until-commit|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-row-lock-makes-a-native-nowait-lock-rejected-until-commit|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-rows-survive-cluster-snapshot-restore|_await_cluster#2|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.data-api-survives-secret-rotation-while-the-old-native-password-is-refused|run#14|PublishedUrlRejected|host, port = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.execute-statement-rejected-when-http-endpoint-disabled-native-sql-still-works|_provision#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.mysql-lock-wait-timeout-rejects-an-update-of-a-row-a-data-api-transaction-holds|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.mysql-repeatable-read-snapshot-ignores-a-later-commit-until-it-ends|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.native-insert-is-read-by-the-data-api-postgres|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.native-uncommitted-write-is-invisible-to-a-second-session-under-read-committed|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.rollback-transaction-on-an-already-committed-transaction-id-is-refused-on-aurora-mysql|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.typed-values-agree-between-the-data-api-and-a-native-mysql-session|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Key: rds__rds-data__secretsmanager.typed-values-agree-between-the-data-api-and-a-native-session|_await_cluster#1|PublishedUrlRejected|db["host"], db["port"] = ctx.endpoint_host(cluster["Endpoint"], int(cluster["Port"]))
Issue-Commit: 9b4624bb3a61bff9e9e2649d730bc912bfa93d26

# rds__rds-data: an Aurora cluster's published Endpoint host is an unserved '<id>.cluster-<token>.<region>.rds.localhost' authority, so all 22 Data-API/native-SQL cross-surface checks reach no verdict

> _Note: this issue was identified against the code base at commit `9b4624bb3a61bff9e9e2649d730bc912bfa93d26`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
1 cause, grounded in 22 failing checks.

Cause 1 of 1: the connection endpoint the RDS control plane publishes for an Aurora DB cluster is a host the emulator does not answer on, so a client refuses the address before any engine session is opened. Every check in this group pairs a Data API call (rds-data ExecuteStatement/BeginTransaction/CommitTransaction/RollbackTransaction, authenticated with a Secrets Manager secret) with a NATIVE MySQL/PostgreSQL session opened on DBCluster.Endpoint:Port, in order to observe that both surfaces see one database. The native half can never be opened, so all 22 scenarios (cross-surface visibility, transaction isolation, row locking, backtrack, failover, snapshot restore, HTTP-endpoint-disabled, typed-value agreement, secret rotation) die at the same point and grade nothing.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models DBCluster$Endpoint as the connection endpoint for the primary instance of the DB cluster, paired with DBCluster$Port; for an Aurora cluster AWS's form is <cluster-identifier>.cluster-<token>.<region>.rds.amazonaws.com and an engine/TCP connect to Endpoint:Port is accepted for as long as DBCluster$Status is 'available'. Restated as the requirement on an emulator: the address announced in Endpoint must be an address the emulator itself is reachable at — one of its own hosts, a documented own host, or a loopback address for a loopback endpoint — and the engine listener must accept connections there while the cluster reports available. The control plane answers HTTP 200 here; no error code is involved, so the divergence is in the published value, not in a refusal.

Emulator: CreateDBCluster/DescribeDBClusters publish an AWS-SHAPED name whose domain is '.rds.localhost'. The general form is <cluster-identifier>.cluster-<random-token>.<region>.rds.localhost paired with an ephemeral port; identifier, token, region label and port are per-run values that fill the template and are not themselves the requirement. The diverging fixed part is the unserved '.rds.localhost' suffix (and a port the core does not bind). The client refuses it without dialing: 'simparity.published.PublishedUrlRejected: endpoint_host was given <host>:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address'.

Why: a client that does the only documented thing — read Endpoint/Port off an 'available' cluster and connect — can never reach the engine. The whole premise of the Data API, that it is a second front door onto the same cluster a native driver reaches, is unobservable: no application can cross-check a Data API write with a psql/mysql session, and nothing that depends on native-session semantics (isolation levels, SELECT ... FOR UPDATE NOWAIT, lock-wait timeouts, repeatable-read snapshots, post-failover and post-restore reads, the old password being refused after secret rotation) can be exercised at all.

Fix: the rds crate's endpoint publication — the component that fills DBCluster.Endpoint/ReaderEndpoint/Port at create and at describe — must announce an address the emulator actually serves the engine on, and the engine listener must accept native MySQL/PostgreSQL connections on that address and port for as long as the cluster reports available. Several open issues describe this same publication seam for OTHER service groups — 20261126T074828Z-rds-s3-an-available-aurora-cluster-publishes-its.md, 20261201T035612Z-cloudformation-rds-an-aurora-db-cluster-s-endpoint.md, 20261208T084530Z-cloudformation-ec2-rds-an-aurora-db-cluster-s.md and 20261208T090953Z-rds-s3-the-two-remaining-aurora-s3-import.md — and none of them is reported by the replay suite as owning any check listed here, so this group is filed as its own work item.

Traces: all 22 rds__rds-data__secretsmanager checks listed in trace_ids; each fails in context.py endpoint_host -> _published_target with PublishedUrlRejected on the published cluster host.

## Evidence
Expected (AWS): DBCluster.Endpoint on an 'available' Aurora cluster is a connectable address for the primary instance; a native MySQL/PostgreSQL connect to Endpoint:Port succeeds, and the same rows are visible through rds-data ExecuteStatement.

Actual (emulator): all 22 checks abort at the published address, before any SQL or Data API assertion:

  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-clus-7d3291d4cce7.cluster-1gh35kesk2m1.us-west-2.rds.localhost:35191 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-xsurf-757cc2e46c9a-c0.cluster-ln5f2nq75bpb.us-west-2.rds.localhost:35933 (...same sentence...)

  simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-behav-httpep-6c5ff8ec6ba9-c.cluster-xe16to3rgazr.us-west-2.rds.localhost:45173 (...same sentence...)

Stack (identical in all 22):
  File "context.py", line 772, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))

The cluster identifiers, 'cluster-' tokens and ports above are per-run values filling the template <cluster-identifier>.cluster-<token>.<region>.rds.localhost:<ephemeral-port>; they are not part of the requirement. The fixed, diverging part is the '.rds.localhost' host the emulator does not serve, announced with a port it does not bind.

## Steps to Reproduce
1. CreateDBCluster for an aurora-mysql (and separately an aurora-postgresql) cluster with EnableHttpEndpoint=true and a Secrets Manager-managed master user, plus a writer DB instance; poll DescribeDBClusters until Status=available.
2. Read DBCluster.Endpoint and DBCluster.Port from the response.
3. Observe the host is <cluster-id>.cluster-<token>.<region>.rds.localhost with an ephemeral port — not an address the emulator serves — so the client refuses it (PublishedUrlRejected) and no native MySQL/PostgreSQL session can be opened.
4. Because the native half never opens, none of the cross-surface assertions (a Data API INSERT read by a native session, an open Data API transaction invisible until commit, NOWAIT/lock-wait refusals, backtrack, failover, snapshot restore, typed-value agreement, post-rotation password refusal, ExecuteStatement refused while native SQL still works) is ever evaluated.
5. Replay the 22 checks listed in trace_ids.
