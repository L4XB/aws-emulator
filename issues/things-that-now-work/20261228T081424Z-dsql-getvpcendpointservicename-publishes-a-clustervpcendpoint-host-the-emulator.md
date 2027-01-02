Issue-Source: trace-sweep-divergence
Issue-Trace: dsql-vpc-endpoint-service-name
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dsql-vpc-endpoint-service-name
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql|GetVpcEndpointServiceName|2xx->2xx|$.clusterVpcEndpoint
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: c78b536f512804cf03f4f312e3c5796fabcc5c10

# dsql GetVpcEndpointServiceName publishes a clusterVpcEndpoint host the emulator does not serve

> _Note: this issue was identified against the code base at commit `c78b536f512804cf03f4f312e3c5796fabcc5c10`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpcEndpointServiceName

## Description
Cause 1 of 1: the `clusterVpcEndpoint` member GetVpcEndpointServiceName returns in its 200 body names a host this emulator is not reached on, so a client that does the one thing the member exists for — resolve the name and dial that cluster's data plane on it — never reaches the emulator at all.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="GetVpcEndpointServiceName", query="doc" shape="GetVpcEndpointServiceNameOutput" member="clusterVpcEndpoint"): GET /clusters/{identifier}/vpc-endpoint-service-name -> 200 with required `serviceName` (ServiceName, @length(1,128), pattern ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$) and optional `clusterVpcEndpoint` (ClusterVpcEndpoint, pattern ^[a-zA-Z0-9.-]+$), documented as "The VPC connection endpoint for the cluster". The model constrains only the character set, so the requirement is structural rather than a literal string: the value is the private DNS name a client resolves and then DIALS to reach THAT cluster's PostgreSQL data plane on the responding deployment, and an IAM auth token is presigned against exactly that hostname. On real AWS the name is in a zone the responding deployment owns and answers in (the recording shows AWS's own form <cluster-id>.dsql-<endpoint-service-suffix>.<region>.on.aws, where the 26-char cluster id and the 4-char endpoint-service suffix are per-cluster minted values and only the shape is invariant). No error code or message is involved: this is a 200 success and the diverging thing is a member value in the success body.

Emulator: the handler returns 200 and composes `clusterVpcEndpoint` as `{identifier}.dsql-{endpoint-service-suffix}.{region}.{announced-zone}`, where the announced zone collapses to RFC 6761's reserved `localhost` for every loopback/literal/wildcard/unserved base (services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs: vpc_endpoint_host / cluster_vpc_endpoint, over service_common::data_plane_addressing::announced_zone_of_authority). The replayed step reports `$.clusterVpcEndpoint: host_not_own` — the emulator answered with a multi-label name under `.localhost` that is not one of the hosts this deployment is reached on: it is neither the endpoint host the request arrived on nor a documented own host nor a loopback address literal, and nothing resolves an invented subdomain of `localhost`. The per-cluster labels (the cluster identifier, the `dsql-<suffix>` label) and the region label are per-run values and are NOT the divergence; the divergence is the invariant part — a zone/host the process does not answer in, derived with no reference to the address the request was actually served on.

Why: `clusterVpcEndpoint` is not a label a client merely reads back. A client of the documented flow — create a cluster, read its VPC connection endpoint, key its connection configuration by that name, presign a DbConnect/admin auth token against it, and open a PostgreSQL session to it — is handed a name that does not resolve to this emulator, so the connection fails before any DSQL data-plane behaviour (TLS enforcement, token mapping and expiry, OCC/locking conflict rejection, unsupported-statement rejection, CDC delivery) can be exercised. A token presigned for that hostname is also scoped to a host the emulator does not serve, so even a listener added behind it later would reject the session.

Fix: the clusterVpcEndpoint derivation in the DSQL service's addressing state — the single helper the GetVpcEndpointServiceName handler calls — must render a name this process is actually reached at (the host the request was served on, or a host this deployment documents as its own and registers for the cluster), and the cluster's data plane must answer at that same name on the database port, so the announced address and the served address cannot drift. The concrete host is environment-specific and is not itself a requirement; what is required is that the published name be one the responding deployment serves and that it identify THAT cluster. `serviceName` in the same reply is not diverging and must keep carrying the cluster's stored endpoint-service suffix so the two members continue to agree. Related open issues, none of which the replay report marks as owning this step's replay key: 20261109T235613Z-dsql-publishes-a-cluster-endpoint-on-a-host.md files the same class of fault for CreateCluster/GetCluster's `endpoint` member from the BEHAVIORAL corpus and carries only behavioral check ids, not this wire key, and it does not mention `clusterVpcEndpoint` at all; 20261122T190000Z-dsql-the-served-cluster-data-plane-is-not-reachable-on-postgresqls-port.md and 20261227T204010Z-dsql-the-active-cluster-s-published-endpoint-answers.md describe the adjacent, distinct defect that no PostgreSQL listener answers behind a published endpoint.

Traces: fixture `dsql-vpc-endpoint-service-name`, step `task#3` (verdict mismatch, expected_status 200, actual_status 200, divergence key service=dsql|GetVpcEndpointServiceName|status=200->200|keys=$.clusterVpcEndpoint). File citations: services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs lines 121-169 (cluster_vpc_endpoint / vpc_endpoint_host compose `{cluster}.dsql-{service}.{region}.{zone}`) and lines 92-94 (announced_host); services/service-com-amazonaws-dsql-dsql/src/ops/get_vpc_endpoint_service_name.rs lines 202-213 (the member is filled from that helper).

## Evidence
Replayed step (one divergence cluster, affected_count 1):

  fixture_id: dsql-vpc-endpoint-service-name
  step_key:   task#3
  service:    dsql
  operation:  GetVpcEndpointServiceName
  verdict:    mismatch
  expected_status: 200, actual_status: 200
  detail: $.clusterVpcEndpoint: host_not_own (expected '01maxv6xvqr1hkzvnw9p3spz1c.dsql-7cwu.us-west-2.on.aws', got '01maxv6xvqr1hkzvnw9p3spz1c.dsql-0w9v.us-west-2.localhost')
  stub_path: (none), owned_by: (none)

Expected (AWS): 200 whose `clusterVpcEndpoint` names a host the responding deployment serves and that reaches THAT cluster's PostgreSQL data plane; shaped as <cluster-id>.dsql-<endpoint-service-suffix>.<region>.<zone the deployment answers in>. In the recording the cluster id `01maxv6xvqr1hkzvnw9p3spz1c`, the endpoint-service suffix `7cwu` and the zone `on.aws` are that recording's own values — the id and suffix are per-run minted values and are not asserted.

Actual (emulator): 200 whose `clusterVpcEndpoint` is `<cluster-id>.dsql-<suffix>.<region>.localhost` (this run: 01maxv6xvqr1hkzvnw9p3spz1c.dsql-0w9v.us-west-2.localhost). The invariant, diverging part is the trailing zone: an invented multi-label name under `localhost` that is not the endpoint host the request arrived on, not a documented own host of the deployment, and not a loopback address literal — classified by the replay as `host_not_own`. The differing `dsql-0w9v` vs `dsql-7cwu` label is a per-run minted suffix and is not part of the requirement.

Status / error code / message: no error is returned and no status diverges (200 -> 200); the divergence is entirely the value of `$.clusterVpcEndpoint` in the success body. `$.serviceName` in the same reply matched.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator.
2. Call CreateCluster (POST /cluster) and poll GetCluster until the cluster reports ACTIVE; note the 26-character identifier.
3. Call GetVpcEndpointServiceName (GET /clusters/{identifier}/vpc-endpoint-service-name). It answers 200.
4. Read `clusterVpcEndpoint` from the body: it is `<identifier>.dsql-<suffix>.<region>.localhost`.
5. Compare that host with the host[:port] the emulator is actually being reached on (the base this process serves its whole surface at): they differ — the published name is an invented subdomain of the reserved `localhost` zone, not the endpoint host, not a documented own host, and not a loopback address literal.
6. Resolve the published name and open a PostgreSQL connection to it on the database port: it does not resolve to this emulator, so the cluster just created is never reached. An admin/DbConnect auth token presigned against that hostname is likewise scoped to a host the emulator does not serve.
7. Replay fixture `dsql-vpc-endpoint-service-name`, step `task#3`: the step diverges with `$.clusterVpcEndpoint: host_not_own`.
