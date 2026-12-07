Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: keyspaces.native-cql-clustering-slice-returns-only-its-partition-rows keyspaces.native-cql-query-on-absent-table-rejected
Issue-Shape-Id: com.amazonaws.keyspaces#KeyspacesService
Issue-Key: keyspaces.native-cql-clustering-slice-returns-only-its-partition-rows|_open_session#12|Timeout|time.sleep(min(2 * 2**attempt, 30))
Issue-Key: keyspaces.native-cql-query-on-absent-table-rejected|_session#12|Timeout|time.sleep(min(2 * 2**n, 30))
Issue-Commit: cb20f68e94bbc6cb070c362820a8401b3373aae4

# keyspaces: the Cassandra data plane is served, but not on the port a client dials — a service cannot name the port its listener binds, so the stock driver's connection to the published 9142 endpoint still reaches nothing

> _Provenance: this is the UNFIXED remainder of `20261128T053804Z-keyspaces-two-more-native-protocol-data-plane-checks.md`, whose report now sits under `issues/things-that-now-work/`. What that fix landed is the data plane itself: a core-owned listener per Region that speaks Cassandra native binary protocol v4, authenticates the IAM service-specific credential issued for `cassandra.amazonaws.com`, and serves QUERY/PREPARE/EXECUTE/BATCH over the keyspaces, tables and rows this service's control plane owns — including the clustering-order slice and the `unconfigured table <keyspace>.<table>` refusal those two checks grade, each proved end to end over a real socket in `core/router/tests/all/keyspaces_native_cql_data_plane.rs`. What it could NOT land is the ADDRESS: both replay keys still time out, so they are re-filed here with their trace ids so they are not recorded as working. A later fixer starts from the implemented plane rather than from scratch._

## Operation
Query

## Description
One cause: the plane answers on the port the CORE assigned it, and the graded client dials the port the PROTOCOL fixes.

AWS: Amazon Keyspaces models a control plane only, and its data plane is the Apache Cassandra native binary protocol on the endpoint it publishes for the Region — `cassandra.<region>.amazonaws.com`, TLS port 9142. The service publishes no endpoint member a client could read a port out of, so a driver is configured with that host and supplies 9142 itself; the recordings' checks do exactly that (`ctx.endpoint_host(f"cassandra.{ctx.region}.amazonaws.com", 9142)`, then `cassandra.cluster.Cluster([host], port=port, ssl_context=…, protocol_version=4).connect()`).

Emulator: the data plane now exists and answers protocol v4, but on the socket the core bound it — a port of the CORE's choosing. `vendor/server/src/listeners.rs` is the whole of what a service may open a listener through, and neither `Listeners::tcp` nor `Listeners::tcp_plaintext` takes an address or a port (`Listeners` carries no configuration at all): the port comes from the operator's `EMULATOR_LISTENER_PORT_RANGE`, and is OS-assigned when that is unset. A service therefore cannot bind the one port its clients dial. The plane records itself at the endpoint a client composes (`cassandra.<region>.amazonaws.com:9142`) in the register of the planes this emulator serves IN PROCESS (`services/common/src/dialable_data_planes.rs`), which reaches a client running inside this process but not a driver that opens a host socket — so the two checks still exhaust their reconnect budget and are killed at the harness's 60 s cap.

Why: every row-level behaviour of the service is behind that one address. A client of this emulator configured the way AWS's own documentation configures one — the regional Cassandra host, port 9142 — still reaches nothing, and the failure mode with a real driver is a hang then a timeout rather than a clean refusal.

Fix: the CORE needs a listener entry point that binds a port the caller names — `Listeners::tcp_plaintext_on(port, handler)` (and the same for `tcp`), refusing when the port is taken and keeping every other property of the existing entry points (the operator-chosen bind interface, the TLS, the handshake deadline, the connection caps, the idle timeout, the teardown). With it, `ensure_cql_plane`
(`services/service-com-amazonaws-keyspaces-keyspacesservice/src/state/cql_plane.rs`) asks for `CQL_PORT` instead of taking whatever the core assigns, and the plane that already serves the protocol answers at the address the published endpoint names. Nothing else about the data plane has to change. `vendor/` is read-only to a fixer, so this cannot be done from a service crate: a request handler may neither bind a socket of its own (the core owns every socket, the bind interface and the TLS) nor move the operator's port-range setting out from under the listeners of every other service in the process.

## Evidence
keyspaces.native-cql-clustering-slice-returns-only-its-partition-rows
  Verdict: mismatch — "Check timed out after 60.0s"
  All control-plane work succeeds (IAM CreateUser, PutUserPolicy, CreateServiceSpecificCredential for `cassandra.amazonaws.com`, CreateKeyspace, CreateTable, GetTable reaching ACTIVE); `_open_session()` then loops 10 times over `Cluster(...).connect()`, each attempt raising NoHostAvailable because nothing is listening on the port it dials, and the harness kills the check before its first assertion.
  Expected: the connect is accepted, and `SELECT seq, reading FROM <ks>.readings WHERE sensor='hot' AND seq > 2 AND seq <= 5` returns [(3,'c'),(4,'d'),(5,'e')] in the declared clustering order, reversed under `ORDER BY seq DESC`, with `sensor='cold'` returning only that partition's rows and a full scan returning exactly the 8 rows written.
  Actual: zero CQL frames exchanged on the dialled port. The same statements ARE served on the address the core bound, which the suite named above asserts over a real socket.

keyspaces.native-cql-query-on-absent-table-rejected
  Verdict: mismatch — "Check timed out after 60.0s"
  Same shape: `_session()` exhausts the identical 10-attempt NoHostAvailable backoff.
  Expected: `SELECT id, note FROM <ks>.later_tbl` and `INSERT INTO <ks>.later_tbl (id, note) VALUES ('k2','lost')` are each refused with protocol code 0x2200 and the message `unconfigured table <ks>.later_tbl`, the refused INSERT leaves the table empty once it is created, and the sibling `present_tbl` keeps answering.
  Actual: zero CQL frames exchanged on the dialled port. That refusal, its no-write guarantee and the sibling table are implemented and asserted on the core-bound address.

## Steps to Reproduce
1. Control plane: CreateKeyspace(K); CreateTable(K, "readings", allColumns=[sensor text, seq int, reading text], partitionKeys=[sensor], clusteringKeys=[{seq, ASC}]); poll GetTable until status == ACTIVE.
2. IAM: CreateUser(U); PutUserPolicy allowing cassandra:Select and cassandra:Modify; CreateServiceSpecificCredential(UserName=U, ServiceName="cassandra.amazonaws.com") and keep ServiceUserName/ServicePassword.
3. With the Python `cassandra` driver, resolve the endpoint the emulator publishes for cassandra.<region>.amazonaws.com port 9142 and call `Cluster([host], port=port, ssl_context=<TLS, verify off>, auth_provider=PlainTextAuthProvider(ServiceUserName, ServicePassword), protocol_version=4).connect()`.
4. Observe: the connect never completes, because the plane is listening on the port the core assigned it instead of 9142.
5. Read the port the plane IS answering on out of the store
   (`service_com_amazonaws_keyspaces_keyspacesservice::state::cql_plane_authority`) and dial that instead: the handshake completes (OPTIONS -> SUPPORTED with CQL_VERSION 3.4.4, STARTUP -> AUTHENTICATE org.apache.cassandra.auth.PasswordAuthenticator, AUTH_RESPONSE -> AUTH_SUCCESS) and both checks' statements are served. That is the whole of the gap: the port, not the protocol.
