Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dsql.get-vpc-endpoint-service-name-valid
Issue-Shape-Id: com.amazonaws.dsql#DSQL
Issue-Key: dsql.get-vpc-endpoint-service-name-valid|run#11|AssertionError|assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", endpoint) and endpoint.startswith(f"{identifier}."), (
Issue-Finder-Service: com.amazonaws.dsql#DSQL
Issue-Trace-Services: com.amazonaws.dsql#DSQL
Issue-Commit: 216357c97186ac76d1beae7442f2f86a0001e621

# dsql GetVpcEndpointServiceName again reports clusterVpcEndpoint as the emulator's bare announced host, with no cluster-identifier leading label (regression of 20261205T164511Z)

> _Note: this issue was identified against the code base at commit `216357c97186ac76d1beae7442f2f86a0001e621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetVpcEndpointServiceName

## Description
Cause 1 of 1: GetVpcEndpointServiceName answers 200 with a well-formed `serviceName`, but reports `clusterVpcEndpoint` as the bare host this emulator is announced on, carrying no leading label for the cluster the call named, so the member does not identify the cluster it is the VPC connection endpoint FOR and is the identical string for every cluster the process holds. Failing check id: dsql.get-vpc-endpoint-service-name-valid.

NOTE — this is a REGRESSION of the already-resolved issue 20261205T164511Z-dsql-getvpcendpointservicename-reports-clustervpcendpoint-as-the-bare-listener.md, which described exactly this divergence on exactly this check and whose Resolution claims `clusterVpcEndpoint` is now 'composed from the PERSISTED cluster — its identifier as the leading DNS label …' rendered by `cluster_vpc_endpoint` in `src/state/cluster_addressing.rs`. In the checkout under replay that helper is `pub fn cluster_vpc_endpoint(ctx) -> String { cluster_endpoint(ctx) }` — the per-cluster label was removed again and the member is once more the announced host verbatim. It is NOT a refusal (the call still returns 200), so this is filed as the member-value defect it is, not as a failed-fix reopen. It is also distinct from the open issue 20261229T194040Z-dsql-kms-the-cluster-endpoint-getcluster-createcluster-publish.md, which carries the SAME shape of defect for a DIFFERENT member (the cluster `endpoint` of CreateCluster/GetCluster) under a different service heading and a different check, and from the open endpoint/data-plane issues (20261023T121409Z, 20261107T211056Z, 20261109T235613Z, 20261122T190000Z, 20261127T131522Z, 20261227T204010Z), which concern whether a PostgreSQL listener answers behind a published endpoint. The replay report marks this check neither ALREADY FILED nor OWNED.

AWS: Smithy (services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json; smithy_query query="operation" operation="GetVpcEndpointServiceName"): GET /clusters/{identifier}/vpc-endpoint-service-name -> 200; input `identifier` (ClusterId, httpLabel, required, pattern ^[a-z0-9]{26}$); output `serviceName` (ServiceName, required, @length(1,128), pattern ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$) and `clusterVpcEndpoint` (ClusterVpcEndpoint, pattern ^[a-zA-Z0-9.-]+$), documented as "The VPC connection endpoint for the cluster." The model constrains only the character set, so the requirement is structural and comes from recorded behavior: the value is the PER-CLUSTER private DNS name a client in the VPC resolves and dials to reach THAT cluster's data plane, and its leading dot-separated label is the 26-character cluster identifier the request named, followed by the endpoint-service/Region suffix. Two different clusters therefore report two different values and a value can be matched back to the cluster that produced it. No error code or message is in play — the divergence is a member value inside a 200 success body. The concrete zone/suffix of a given deployment is environment-specific and is NOT the requirement; the cluster-identifier leading label is.

Emulator: the 200 body carries `clusterVpcEndpoint` = the single host this process announces itself on (the replay observed the literal "127.0.0.1"; the host itself is per-environment, the invariant defect is that it is the announced bind host with no per-cluster label). The handler passes only `ctx` to the renderer — `cluster_vpc_endpoint: Some(crate::state::cluster_vpc_endpoint(ctx))` — and that renderer delegates straight to `cluster_endpoint(ctx)`, which is `announced_dns_host(ctx.endpoint())`. The stored cluster is in hand at that point (its ARN is read one line earlier to derive the Region, and its `vpc_endpoint_service_suffix` feeds `serviceName`), but the identifier never reaches the endpoint value, so every cluster in the process reports the same string.

Why: a client relying on AWS's behavior keys its connection configuration per cluster by `clusterVpcEndpoint`, builds connection strings from it, and presigns DSQL IAM auth tokens (GenerateDbConnectAdminAuthToken / GenerateDbConnectAuthToken) against exactly that hostname. One account-wide literal breaks all three: two clusters are indistinguishable by their reported endpoint, so a client holding several silently crosses clusters; no presigned token can be scoped per cluster; and any client or test that validates the member names the cluster it asked about rejects the reply as malformed.

Fix: the VPC-connection-endpoint derivation in the DSQL service's state — the `cluster_vpc_endpoint` helper `GetVpcEndpointServiceName`'s handler calls — must render a cluster-qualified host whose leading label is that cluster's own identifier (the way the sibling `vpc_endpoint_service_name` already derives its value from the stored cluster's Region and endpoint-service suffix), instead of returning the announced host unchanged; the handler must therefore hand the cluster (or its identifier) to that helper rather than `ctx` alone. The host must remain one this deployment answers that cluster's data plane at, so the member stays dialable while naming the cluster, and every read path that reports a cluster's VPC endpoint must go through that one helper so two reads of one cluster cannot drift.

Traces: dsql.get-vpc-endpoint-service-name-valid (verdict mismatch). File citations: services/service-com-amazonaws-dsql-dsql/src/ops/get_vpc_endpoint_service_name.rs lines 196-209 (the comment asserting the member is "the host this deployment is reached at", and `cluster_vpc_endpoint(ctx)` taking no cluster); services/service-com-amazonaws-dsql-dsql/src/state/cluster_addressing.rs lines 106-126 (`cluster_vpc_endpoint` delegating to `cluster_endpoint`) and lines 74-93 (`cluster_endpoint`/`announced_host`), with lines 213-278 pinning the regressed behavior in a unit test.

## Evidence
Failing behavioral check under service heading `### dsql`:

  #### [mismatch] dsql.get-vpc-endpoint-service-name-valid
  File "check_dsql_get_vpc_endpoint_service_name_valid.py", line 33, in run
    assert re.fullmatch(r"[A-Za-z0-9.-]+(:\d+)?", endpoint) and endpoint.startswith(f"{identifier}."), (
  AssertionError: expected clusterVpcEndpoint to be a well-formed host named for identifier '01mba05r6hwt0ned840762406b', got '127.0.0.1'

The check first calls CreateCluster(deletionProtectionEnabled=false, tags={...}) and then GetVpcEndpointServiceName(identifier=<the returned 26-char identifier>). Both `serviceName` assertions pass (it matches ^com\.amazonaws\.[a-z0-9-]+\.dsql[a-z0-9-]*$ and contains the request Region), so the sole divergence is `clusterVpcEndpoint`.

Expected (AWS): 200 whose `clusterVpcEndpoint` is a host under ^[a-zA-Z0-9.-]+$ whose leading dot-separated label is the 26-character cluster identifier the request named — i.e. endpoint.startswith(f"{identifier}.") — and therefore differs per cluster. The literal zone/suffix is not asserted.
Actual (emulator): 200 whose `clusterVpcEndpoint` is the emulator's bare announced host ('127.0.0.1' in this environment — a per-run, per-environment value), with no identifier label and no service/Region suffix, identical for every cluster the process holds.
Status / error code / message: none — no error is returned; the divergence is a member value in a 200 body. The identifier and the loopback literal quoted above are per-run values; the fixed part of the divergence is that the value is the announced host verbatim rather than a name whose leading label is the cluster's identifier.

## Steps to Reproduce
1. Point an AWS DSQL client at the emulator.
2. Call CreateCluster (POST /cluster) with deletionProtectionEnabled=false; note the 26-character `identifier` in the 200 response.
3. Call GetVpcEndpointServiceName(identifier=<that identifier>) (GET /clusters/{identifier}/vpc-endpoint-service-name).
4. Observe 200 with a valid `serviceName` (com.amazonaws.<region>.dsql-<suffix>) but `clusterVpcEndpoint` equal to the emulator's announced host (e.g. 127.0.0.1): it does not begin with "<identifier>.".
5. Repeat steps 2-3 for a second cluster: both clusters report the SAME `clusterVpcEndpoint`, so the member cannot identify which cluster it fronts.
6. Re-replay dsql.get-vpc-endpoint-service-name-valid to confirm a fix.
