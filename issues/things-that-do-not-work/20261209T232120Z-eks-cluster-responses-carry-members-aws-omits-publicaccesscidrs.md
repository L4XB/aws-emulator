Issue-Source: trace-sweep-divergence
Issue-Trace: cluster-trust-bundle-rotation-and-kro-capability-lifecycle
Issue-Step: task#10
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cluster-trust-bundle-rotation-and-kro-capability-lifecycle eks-fargate-profile-create-describe-delete-on-private-cluster connected-cluster-register-describe-deregister
Issue-Shape-Id: com.amazonaws.eks#AWSWesleyFrontend
Issue-Key: eks|CreateCluster|2xx->2xx|$.cluster.resourcesVpcConfig.publicAccessCidrs[*]
Issue-Key: eks|DescribeCluster|2xx->2xx|$.cluster.resourcesVpcConfig.publicAccessCidrs[*]
Issue-Key: eks|DeleteCluster|2xx->2xx|$.cluster.resourcesVpcConfig.publicAccessCidrs[*]
Issue-Key: eks|RegisterCluster|2xx->2xx|$.cluster.deletionProtection
Issue-Key: eks|RegisterCluster|2xx->2xx|$.cluster.vendedLogs
Issue-Key: eks|DescribeCluster|2xx->2xx|$.cluster.connectorConfig.activationCode
Issue-Key: eks|DescribeCluster|2xx->2xx|$.cluster.deletionProtection
Issue-Key: eks|DescribeCluster|2xx->2xx|$.cluster.vendedLogs
Issue-Key: eks|DeregisterCluster|2xx->2xx|$.cluster.connectorConfig.activationCode
Issue-Key: eks|DeregisterCluster|2xx->2xx|$.cluster.deletionProtection
Issue-Key: eks|DeregisterCluster|2xx->2xx|$.cluster.vendedLogs
Issue-Commit: 8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7

# eks Cluster responses carry members AWS omits: publicAccessCidrs, deletionProtection, vendedLogs, connector activationCode

> _Note: this issue was identified against the code base at commit `8bf90e30284cf2f2af99bb5a6c0f3d47d94403c7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
Six net-new wire divergences in which the emulator's Cluster response object carries members the recorded AWS response does not, on every operation that returns a Cluster. None is marked owned by an open issue; the nearest open issue, 20261117T115837Z-eks-5-net-new-root-causes-request-shape.md, concerns the publicAccessCidrs quota on the REQUEST side and does not cover the response shape.

Cause 1 of 6: CreateCluster's response synthesises resourcesVpcConfig.publicAccessCidrs when the request did not set it.
AWS: Smithy — Cluster.resourcesVpcConfig targets VpcConfigResponse, whose publicAccessCidrs is a StringList documented as 'The CIDR blocks that are allowed access to your cluster's public Kubernetes API server endpoint ... The default value is 0.0.0.0/0'. Recorded behavior: for a cluster created with the public endpoint disabled (private-access configuration), the CreateCluster response's resourcesVpcConfig does NOT include publicAccessCidrs at all — the member is absent rather than defaulted.
Emulator: the response carries publicAccessCidrs ['0.0.0.0/0'].
Why: a client reading the create response to confirm its lock-down (asserting that no public CIDR allow-list exists, or diffing desired against actual VPC config) sees an open 0.0.0.0/0 allow-list on a cluster whose public endpoint is disabled, and either fails the assertion or issues a corrective UpdateClusterConfig that real AWS does not need.
Fix: the VpcConfigResponse serializer / cluster state defaults in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/create_cluster.rs and the shared Cluster rendering) — do not materialise publicAccessCidrs when the request left it unset for a non-public endpoint.
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#10.

Cause 2 of 6: DescribeCluster returns the same synthesised publicAccessCidrs.
AWS: same Smithy member as Cause 1. Recorded behavior: DescribeCluster on that cluster returns resourcesVpcConfig with publicAccessCidrs absent.
Emulator: publicAccessCidrs ['0.0.0.0/0'] is present in the describe response.
Why: the persisted (not merely echoed) cluster record is wrong, so every read-back, drift check and infrastructure-as-code refresh reports a public allow-list that does not exist.
Fix: the Cluster/VpcConfigResponse serializer used by DescribeCluster in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_cluster.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#11 (also eks-fargate-profile-create-describe-delete-on-private-cluster#task#10).

Cause 3 of 6: DeleteCluster's echoed Cluster carries the same synthesised publicAccessCidrs.
AWS: same Smithy member; DeleteCluster output echoes the Cluster. Recorded behavior: the echoed resourcesVpcConfig omits publicAccessCidrs.
Emulator: publicAccessCidrs ['0.0.0.0/0'] is present.
Why: the record a client keeps of the deleted cluster misstates its network exposure, which matters for audit trails built from delete responses.
Fix: the shared Cluster serializer reached from DeleteCluster in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/delete_cluster.rs).
Traces: cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#31.

Cause 4 of 6: RegisterCluster returns deletionProtection and vendedLogs on a connected cluster, which AWS omits.
AWS: recorded behavior only — the RegisterCluster response's cluster object for a connected (EKS Connector) cluster contains neither deletionProtection nor vendedLogs; both members are absent, not false. The Smithy model declares both as optional Cluster members with no default, so an unset member must not be serialized.
Emulator: the response carries deletionProtection false and vendedLogs false.
Why: a client cannot distinguish 'this cluster type does not expose the feature' from 'the feature is explicitly off'. Code that branches on member presence (the normal way to detect capability support for a connected cluster) takes the wrong arm, and a round-trip of the response into an update request now asserts settings the client never chose.
Fix: the Cluster serializer / registered-cluster state construction in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/register_cluster.rs) — leave unset optional booleans out of the payload.
Traces: connected-cluster-register-describe-deregister#task#3.

Cause 5 of 6: DescribeCluster on a connected cluster additionally exposes connectorConfig.activationCode after registration.
AWS: Smithy — ConnectorConfigResponse.activationCode is 'A unique code associated with the cluster for registration purposes'. Recorded behavior: the activation code is returned ONLY by RegisterCluster; a later DescribeCluster returns connectorConfig with activationId, activationExpiry, provider and roleArn but NOT activationCode, and likewise omits deletionProtection and vendedLogs.
Emulator: DescribeCluster returns connectorConfig.activationCode (the registration secret) plus deletionProtection false and vendedLogs false.
Why: the activation code is a one-time registration credential; re-serving it on an ordinary read widens who can register an agent against the cluster to anyone with eks:DescribeCluster, which is a materially weaker posture than AWS's, and a client that tests 'the code is no longer readable' fails.
Fix: the ConnectorConfigResponse serializer in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/describe_cluster.rs) — suppress activationCode outside the RegisterCluster response, and omit unset optional booleans.
Traces: connected-cluster-register-describe-deregister#task#4.

Cause 6 of 6: DeregisterCluster's echoed Cluster carries the same three extra members.
AWS: as Causes 4 and 5. Recorded behavior: the DeregisterCluster response's cluster object omits connectorConfig.activationCode, deletionProtection and vendedLogs.
Emulator: all three are present (activationCode re-served, both booleans false).
Why: the deregistration response is the last record a client keeps of the connected cluster; it both leaks the activation code and misreports two features as explicitly disabled.
Fix: the shared Cluster/ConnectorConfigResponse serializer reached from DeregisterCluster in the eks service crate (services/service-com-amazonaws-eks-awswesleyfrontend/src/ops/deregister_cluster.rs).
Traces: connected-cluster-register-describe-deregister#task#6.

## Evidence
Cause 1 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#10 CreateCluster (200/200): $.cluster.resourcesVpcConfig.publicAccessCidrs[0] extra — expected None, got '0.0.0.0/0'.
Cause 2 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#11 DescribeCluster (200/200): same extra member; cluster also covers eks-fargate-profile-create-describe-delete-on-private-cluster#task#10.
Cause 3 — cluster-trust-bundle-rotation-and-kro-capability-lifecycle#task#31 DeleteCluster (200/200): same extra member.
Cause 4 — connected-cluster-register-describe-deregister#task#3 RegisterCluster (200/200): $.cluster.deletionProtection type_mismatch (expected None, got False); $.cluster.vendedLogs type_mismatch (expected None, got False).
Cause 5 — connected-cluster-register-describe-deregister#task#4 DescribeCluster (200/200): $.cluster.connectorConfig.activationCode type_mismatch (expected None, got a 20-character activation code); $.cluster.deletionProtection (expected None, got False); $.cluster.vendedLogs (expected None, got False).
Cause 6 — connected-cluster-register-describe-deregister#task#6 DeregisterCluster (200/200): the same three members present where AWS returns none of them.

## Steps to Reproduce
1. Replay fixture cluster-trust-bundle-rotation-and-kro-capability-lifecycle, steps task#10, task#11 and task#31.
2. Replay fixture connected-cluster-register-describe-deregister, steps task#3, task#4 and task#6.
3. By hand: eks.create_cluster(name=<n>, roleArn=<role>, resourcesVpcConfig={'subnetIds': [...], 'endpointPublicAccess': False, 'endpointPrivateAccess': True}) with no publicAccessCidrs — assert 'publicAccessCidrs' not in response['cluster']['resourcesVpcConfig']; repeat the assertion on describe_cluster and on delete_cluster.
4. eks.register_cluster(name=<n2>, connectorConfig={'roleArn': <role>, 'provider': 'OTHER'}) — assert 'deletionProtection' and 'vendedLogs' are absent from response['cluster'], and note the returned connectorConfig.activationCode.
5. eks.describe_cluster(name=<n2>) — assert 'activationCode' is absent from cluster['connectorConfig'] and that deletionProtection/vendedLogs are absent; then eks.deregister_cluster(name=<n2>) and assert the same three absences.
