Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines
Issue-Key: logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines|run#1|PublishedUrlRejected|host_dial, port_dial = ctx.endpoint_host(host, int(port))
Issue-Commit: 938a92d7b90fca9c56955baf73c896d0bdfcc35c

# logs__rds: an available Aurora cluster publishes DBCluster.Endpoint on the unserved '<id>.cluster-<token>.<region>.rds.localhost' authority, so the cluster is undialable and the postgresql log export can never be exercised

> _Note: this issue was identified against the code base at commit `938a92d7b90fca9c56955baf73c896d0bdfcc35c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
Cause 1 of 1: the writer endpoint RDS publishes for an available Aurora cluster is not an address the emulator serves, so no client can connect to it.

Failing check id for this cause: logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines.

AWS: Smithy: RDS DBCluster.Endpoint — "The connection endpoint for the primary instance of the DB cluster", read together with DBCluster.Port. AWS publishes a resolvable writer host of the form <cluster-id>.cluster-<token>.<region>.rds.amazonaws.com that accepts TCP connections on the reported Port once Status is 'available'; the recording's behavior is that the published Endpoint/Port pair is dialed directly and a PostgreSQL session is established. The requirement is that the announced authority is one the service actually answers on — the token, region and port are per-run values, the servability of the announced host is not.

Emulator: once the cluster reaches 'available', DescribeDBClusters reports Endpoint on a '.rds.localhost' zone the emulator does not serve or resolve, paired with an ephemeral listener port — recorded as 'sim2real-xsvc-aurlog-679149e04981.cluster-lv7bmw44a4ar.us-west-2.rds.localhost:39165'. The announced address is not one of the emulator's own hosts, so the dial attempt is refused outright (simparity.published.PublishedUrlRejected: "endpoint_host was given <host>:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address"). The check therefore never opens a psycopg session, never writes the forced undefined_table (SQLSTATE 42P01) statement, and never gets to assert the /aws/rds/cluster/<id>/postgresql delivery or the ERROR metric filter count.

Why: a client that does what AWS documents — take DBCluster.Endpoint and DBCluster.Port and connect — cannot reach the database at all, because the emulator announces an address other than the one it is reachable on. Everything downstream of a connection (engine-side effects, CloudWatch Logs export of the postgresql log, metric filters over those events) is unreachable.

Fix: the RDS DB-cluster endpoint publication — the state/serializer that fills DBCluster.Endpoint (and ReaderEndpoint) for CreateDBCluster/DescribeDBClusters — must announce a host the emulator actually serves the engine on (its own host, or a loopback address for a loopback listener) instead of a synthetic unserved .rds.localhost name.

Related open issue that does NOT carry this check's replay key (the suite did not mark this check as owned by it): 20261208T104044Z-rds-rds-data-secretsmanager-rds-rds-data-an-aurora-cluster-s-published.md, which reports the same unserved-authority shape for the Data-API checks.

Traces: logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines (fails at ctx.endpoint_host(host, int(port)) immediately after asserting the cluster is 'available' with EnabledCloudwatchLogsExports == ['postgresql']).

## Evidence
Expected (AWS): after CreateDBCluster(Engine='aurora-postgresql', EnableCloudwatchLogsExports=['postgresql']) reaches Status 'available', DescribeDBClusters reports Endpoint = '<cluster-id>.cluster-<token>.<region>.rds.amazonaws.com' and Port = 5432, and a client can open a PostgreSQL connection to that host:port.

Actual (emulator): Endpoint = '<cluster-id>.cluster-<token>.<region>.rds.localhost', Port = an ephemeral listener port; the host is not served by the emulator, so the dial is refused before any connection is attempted.

Replay output:
  [mismatch] logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines
    File "context.py", line 772, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
    simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-xsvc-aurlog-679149e04981.cluster-lv7bmw44a4ar.us-west-2.rds.localhost:39165 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address

Fixed text of the divergence: the published Endpoint host ends in '.rds.localhost' instead of the service's DNS authority, and that host is not one the emulator answers on. The cluster id, the cluster- token, the region and the port are per-run values.

## Steps to Reproduce
1. rds.create_db_cluster(Engine='aurora-postgresql', DatabaseName='simparitydb', MasterUsername='sim2real', ..., EnableCloudwatchLogsExports=['postgresql']) plus its writer instance.
2. Poll rds.describe_db_clusters until Status == 'available'; confirm EnabledCloudwatchLogsExports == ['postgresql'].
3. Read Endpoint and Port from the cluster.
4. Attempt a TCP/PostgreSQL connection to that Endpoint:Port — the announced host ('<id>.cluster-<token>.<region>.rds.localhost') is not served or resolvable by the emulator, so the connection cannot be made.
5. Re-replay: logs__rds.obs-rds-3-aurora-postgresql-log-export-error-metric-filter-counts-only-error-lines.
