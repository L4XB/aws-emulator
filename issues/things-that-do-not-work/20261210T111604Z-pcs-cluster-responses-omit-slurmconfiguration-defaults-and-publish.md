Issue-Source: trace-sweep-divergence
Issue-Trace: pcs-cluster-and-node-group-lifecycle
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: pcs-cluster-and-node-group-lifecycle
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs|CreateCluster|2xx->2xx|$.cluster.createdAt
Issue-Key: pcs|CreateCluster|2xx->2xx|$.cluster.modifiedAt
Issue-Key: pcs|CreateCluster|2xx->2xx|$.cluster.slurmConfiguration.accounting
Issue-Key: pcs|CreateCluster|2xx->2xx|$.cluster.slurmConfiguration.scaleDownIdleTimeInSeconds
Issue-Key: pcs|CreateCluster|2xx->2xx|$.cluster.slurmConfiguration.slurmRest
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.createdAt
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.endpoints[*].privateIpAddress
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.modifiedAt
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.slurmConfiguration.accounting
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.slurmConfiguration.scaleDownIdleTimeInSeconds
Issue-Key: pcs|GetCluster|2xx->2xx|$.cluster.slurmConfiguration.slurmRest
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.createdAt
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.endpoints[*].privateIpAddress
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.modifiedAt
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.slurmConfiguration.accounting
Issue-Key: pcs|UpdateCluster|2xx->2xx|$.cluster.slurmConfiguration.slurmRest
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 00f5430af5b9bee0cde3828dc250b2b408a4c9f3

# pcs cluster responses omit slurmConfiguration defaults and publish a reserved endpoint IP

> _Note: this issue was identified against the code base at commit `00f5430af5b9bee0cde3828dc250b2b408a4c9f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Every cluster-shaped response (CreateCluster, GetCluster, UpdateCluster) diverges from AWS in the same two ways: the documented defaults of `slurmConfiguration` are not reported when the request did not name them, and the published Slurm-controller endpoint carries a fixed address that is not an assignable subnet address. The epoch-number timestamp fault these same steps also show is filed separately (see the `createdAt`/`modifiedAt` serialization issue for pcs) — do not close that one from here.

Shared fault A — omitted `slurmConfiguration` defaults.
AWS: Smithy `com.amazonaws.pcs#ClusterSlurmConfiguration` — `scaleDownIdleTimeInSeconds` documents "Default: 600"; `accounting` targets `Accounting`, whose `mode` is `required` and documents "The default value for mode is NONE"; `slurmRest` targets `SlurmRest`, whose `mode` is `required` and documents "The default value for mode is NONE". A cluster therefore REPORTS `slurmConfiguration.scaleDownIdleTimeInSeconds = 600`, `slurmConfiguration.accounting = {"mode": "NONE"}` and `slurmConfiguration.slurmRest = {"mode": "NONE"}` even when the create/update request named none of them; the recorded responses carry exactly those three.
Emulator: answers 200 with `slurmConfiguration.accounting` and `slurmConfiguration.slurmRest` absent, and `scaleDownIdleTimeInSeconds` absent on the create path. In `state.rs` the `From<ClusterSlurmConfigurationRequest> for ClusterSlurmConfiguration` impl writes `accounting: request.accounting.map(Accounting::from)` and `slurm_rest: request.slurm_rest.map(SlurmRest::from)` — both stay `None` unless the request carried them — and the `scaleDownIdleTimeInSeconds` default is only applied inside that conversion, so a request with no `slurmConfiguration` block gets no default at all.
Why: a client cannot read the cluster's effective scale-down idle time, nor whether Slurm accounting or the Slurm REST API is enabled, from a cluster the emulator serves. Code that branches on `accounting.mode`/`slurmRest.mode` (both `required` members of their structures) sees an absent structure and must either fail or guess, and a client that reads back the scale-down setting it relies on sees nothing where AWS reports 600.

Shared fault B — the cluster endpoint's `privateIpAddress`.
AWS: `com.amazonaws.pcs#Endpoint$privateIpAddress` is `required` and documented "For clusters that use IPv4, this is the endpoint's private IP address. Example: 10.1.2.3" — i.e. an address of a network interface the service placed in the cluster's subnet. The fixture asserts the member's shape, not a literal value. Recorded behavior only for the exact address: AWS draws it from the cluster's subnet. Hypothesis: the emulator's constant fails the shape assertion because the first four addresses of any subnet (x.x.x.0-x.x.x.3) are reserved by AWS and can never be an interface address, so a literal `10.0.0.2` is not a possible endpoint address.
Emulator: publishes the constant `10.0.0.2` as `$.cluster.endpoints[0].privateIpAddress` on every cluster, independent of the subnet the cluster was created in.
Why: a client that connects to the reported `slurmctld` address, or that checks the endpoint lies inside the cluster's own subnet/VPC CIDR, is given an address that cannot belong to any interface and does not track the cluster's networking.

Fix: the cluster projection and its Slurm-configuration conversion in services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/state.rs — apply the documented `accounting.mode = NONE`, `slurmRest.mode = NONE` and `scaleDownIdleTimeInSeconds = 600` defaults when building a stored cluster's `ClusterSlurmConfiguration` (including when the request carried no `slurmConfiguration` at all), and derive `ClusterRecord::endpoint`'s `privateIpAddress` from the cluster's resolved subnet rather than from a constant.

Cause 1 of 4: CreateCluster — `slurmConfiguration.accounting`, `slurmConfiguration.slurmRest` and `slurmConfiguration.scaleDownIdleTimeInSeconds` all missing from the 200 body. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#10`.
Cause 2 of 4: GetCluster — the same three members missing, plus the fixed `endpoints[0].privateIpAddress`. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#11`.
Cause 3 of 4: UpdateCluster — `slurmConfiguration.accounting` and `slurmConfiguration.slurmRest` missing from the 200 body, plus the fixed `endpoints[0].privateIpAddress`. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#14`.
Cause 4 of 4: GetCluster after the update — `slurmConfiguration.accounting` and `slurmConfiguration.slurmRest` still missing, plus the fixed `endpoints[0].privateIpAddress`, so the omission is in the stored record and not only in one serializer. Fixture `pcs-cluster-and-node-group-lifecycle`, step `task#15`.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict `mismatch`, expected 200 / actual 200 on all four steps.

CreateCluster (task#10):
  $.cluster.slurmConfiguration.accounting: missing (expected {'mode': 'NONE'}, got None)
  $.cluster.slurmConfiguration.scaleDownIdleTimeInSeconds: missing (expected 600, got None)
  $.cluster.slurmConfiguration.slurmRest: missing (expected {'mode': 'NONE'}, got None)

GetCluster (task#11):
  same three omissions, plus
  $.cluster.endpoints[0].privateIpAddress: value_mismatch (expected '<shaped-not-asserted>', got '10.0.0.2')

UpdateCluster (task#14) and GetCluster (task#15):
  $.cluster.slurmConfiguration.accounting: missing (expected {'mode': 'NONE'}, got None)
  $.cluster.slurmConfiguration.slurmRest: missing (expected {'mode': 'NONE'}, got None)
  $.cluster.endpoints[0].privateIpAddress: value_mismatch (expected '<shaped-not-asserted>', got '10.0.0.2')

Model evidence (smithy_query shape ClusterSlurmConfiguration, Accounting, SlurmRest, Endpoint): `scaleDownIdleTimeInSeconds` "Default: 600"; `Accounting$mode` required, "The default value for mode is NONE"; `SlurmRest$mode` required, "The default value for mode is NONE"; `Endpoint$privateIpAddress` required, "the endpoint's private IP address. Example: 10.1.2.3".

Source: services/service-com-amazonaws-pcs-awsparallelcomputingservice/src/state.rs:2444-2466 (`From<ClusterSlurmConfigurationRequest> for ClusterSlurmConfiguration`: `accounting`/`slurm_rest` are `.map(...)` of the request only), :479-494 (`ClusterRecord::to_api`).

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the wire fixture corpus (trace set simparity-wire-aws-v1).
3. Inspect fixture `pcs-cluster-and-node-group-lifecycle` steps `task#10` (CreateCluster), `task#11` (GetCluster), `task#14` (UpdateCluster) and `task#15` (GetCluster).
4. In each 200 body, read `$.cluster.slurmConfiguration`: `accounting` and `slurmRest` are absent (AWS reports `{"mode":"NONE"}` for both) and on the create path `scaleDownIdleTimeInSeconds` is absent (AWS reports 600).
5. Read `$.cluster.endpoints[0].privateIpAddress`: the emulator always answers the constant `10.0.0.2` instead of an assignable address in the cluster's subnet.
