Issue-Source: trace-sweep-divergence
Issue-Trace: cancel-pending-step-behind-running-step
Issue-Step: task#18
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cancel-pending-step-behind-running-step emr-cluster-tags-visibility-and-node-replacement emr-cluster-ui-link-and-spark-connect-sessions emr-instance-fleet-cluster-list-and-resize emr-instance-group-cluster-scaling-and-termination-policies emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.Applications[*].Version
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.MasterPublicDnsName
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.NormalizedInstanceHours
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.Status.StateChangeReason
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.Tags[Key="owner-note"].Value
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.VisibleToAllUsers
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.Tags[Key="aws:reserved-prefix"]
Issue-Key: elasticmapreduce|DescribeCluster|2xx->2xx|$.Cluster.Applications[*]
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR DescribeCluster omits StateChangeReason and misreports applications, visibility, tags and cost

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCluster

## Description
This issue bundles 6 net-new root causes in the EMR crate (service token `elasticmapreduce`), observed across 8 divergence clusters of ONE operation: DescribeCluster's `Cluster` projection. They share ONE fault — the emulator's cluster state does not carry (or does not derive) several members AWS always populates for a running cluster, and reports host-local values where AWS reports service-derived ones. Every cluster listed under Traces must be re-replayed; the causes are the distinct members.

Cause 1 of 6: `Cluster.Status.StateChangeReason` is never populated.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeCluster -> Cluster.Status: ClusterStatus{State, StateChangeReason: ClusterStateChangeReason{Code, Message}, Timeline, ErrorDetails}; `StateChangeReason` is documented as "The reason for the cluster status change". Recorded behavior: a cluster that has finished bootstrapping and is waiting for steps carries `Status.StateChangeReason` = `{"Message": "Cluster ready to run steps."}` — fixed text for that transition, with no variable part and no `Code` member.
Emulator: `Cluster.Status.StateChangeReason` is absent entirely (the whole structure is omitted) on every DescribeCluster of a waiting cluster.
Why: operators and automation read `StateChangeReason.Message` to explain why a cluster sits in its current state; with the structure absent a client cannot distinguish "ready and idle" from "state reason unknown", and failure-diagnosis paths that read it get null for every state.
Fix: the cluster state machine in the EMR crate must record a state-change reason on each transition, and DescribeCluster's projection must serialize it.
Traces: cancel-pending-step-behind-running-step#task#18, emr-cluster-tags-visibility-and-node-replacement#task#18, emr-cluster-tags-visibility-and-node-replacement#task#23, emr-cluster-tags-visibility-and-node-replacement#task#25, emr-cluster-ui-link-and-spark-connect-sessions#task#19, emr-instance-fleet-cluster-list-and-resize#task#18, emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#11.

Cause 2 of 6: `Cluster.Applications` reports the wrong version, or is empty.
AWS: Cluster.Applications: ApplicationList, "The applications installed on this cluster" — the versions are those the requested `ReleaseLabel` installs, i.e. derived from the release-label catalog. Recorded behavior: for the release label used by these fixtures the first application is Hadoop at version `3.4.1`, and for the keepalive fixture's release label it is `{"Name": "Hadoop", "Version": "3.4.2"}`.
Emulator: reports `Applications[0].Version` = `3.4.0` for the first release label, and returns an EMPTY `Applications` list for the second (the member is absent where AWS returns one entry).
Why: a client that picks a code path per installed application version (Hadoop/Spark feature gates, connector selection) chooses wrongly, and one that reads `Applications` to decide what is installed concludes the cluster has no applications at all.
Fix: derive `Applications` from the same release-label catalog DescribeReleaseLabel serves (see the companion release-catalog issue) instead of a hard-coded version table, and populate it for every release label the emulator accepts.
Traces: cancel-pending-step-behind-running-step#task#18 (3.4.1 vs 3.4.0), emr-instance-fleet-cluster-list-and-resize#task#18, emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#11 and #task#22 (Applications empty).

Cause 3 of 6: `Cluster.MasterPublicDnsName` is a bare loopback IP literal.
AWS: Cluster.MasterPublicDnsName, "The DNS name of the master node. If the cluster is on a private subnet, this is the private DNS name. On a public subnet, this is the public DNS name." The recorded value is asserted by SHAPE (it is per-environment and redacted to `<shaped-not-asserted>`): a DNS name, not an address literal.
Emulator: serializes `127.0.0.1`. The host/port of the emulator is not a requirement, but an IP literal does not conform to the member's shape — AWS always puts a resolvable DNS name here.
Why: clients build master-node URLs and SSH targets from this member and some validate that it is a hostname; a loopback literal also tells the caller the master is on its own machine.
Fix: DescribeCluster's projection in the EMR crate — render a DNS-name-shaped master endpoint (the emulator's own synthesized internal DNS name for the primary instance, as ListInstances already does with `PrivateDnsName`).
Traces: cancel-pending-step-behind-running-step#task#18, emr-cluster-tags-visibility-and-node-replacement#task#18, #task#23, #task#25.

Cause 4 of 6: `Cluster.NormalizedInstanceHours` is pre-charged instead of accrued.
AWS: Cluster.NormalizedInstanceHours, "An approximation of the cost of the cluster, represented in m1.small/hours. This value is incremented one time for every hour an m1.small instance runs." Recorded behavior: a cluster that has just reached its waiting state reports `0`.
Emulator: reports `8` immediately — it appears to charge a full normalized hour per provisioned instance at launch rather than incrementing per elapsed hour.
Why: cost-estimation and chargeback clients read this member; a cluster that has run for seconds reporting 8 normalized hours makes every cost assertion wrong, and the value never corresponds to elapsed runtime.
Fix: the cluster state's normalized-instance-hour accounting in the EMR crate — accrue from elapsed runtime (0 until the first hour boundary) rather than at provisioning time.
Traces: cancel-pending-step-behind-running-step#task#18.

Cause 5 of 6: `Cluster.VisibleToAllUsers` does not reflect the cluster's setting.
AWS: Cluster.VisibleToAllUsers — "Indicates whether the cluster is visible to IAM principals in the Amazon Web Services account... The default value is true if a value is not provided when creating a cluster using the Amazon EMR API RunJobFlow command". Recorded behavior: the cluster in this fixture reports `true`.
Emulator: reports `false`, i.e. neither the documented default nor the value the cluster was created/updated with is reflected.
Why: this member is an authorization-visibility signal; a client (or a console view) reading `false` concludes only the creator may act on the cluster, inverting the access model the recording shows.
Fix: the cluster record and DescribeCluster's projection — default `VisibleToAllUsers` to true when RunJobFlow omits it and honor SetVisibleToAllUsers updates.
Traces: emr-cluster-tags-visibility-and-node-replacement#task#23, emr-cluster-tags-visibility-and-node-replacement#task#25.

Cause 6 of 6: a tag whose value is the empty string loses its `Value` member.
AWS: Smithy Tag{Key, Value} — "A user-defined value, which is optional in a tag". Recorded behavior: a tag added with an empty value is returned as `{"Key": "<key>", "Value": ""}` — the member is present and empty.
Emulator: returns the tag with `Value` absent (None), i.e. it elides empty strings instead of serializing them.
Why: a client that round-trips tags (read, modify, write back) loses the distinction between "tag with an empty value" and "tag with no value member", and strict deserializers that expect the member fail; tag-diffing tools report a spurious change on every poll.
Fix: the tag serializer used by DescribeCluster's projection — serialize an empty `Value` rather than omitting the member.
Traces: emr-cluster-tags-visibility-and-node-replacement#task#23, emr-cluster-tags-visibility-and-node-replacement#task#25.

Not part of this issue: cluster emr-cluster-tags-visibility-and-node-replacement#task#25 also echoes a tag whose key begins `aws:`; that is a consequence of AddTags failing to refuse the reserved prefix and is filed in the companion "EMR accepts four inputs AWS refuses with 400" issue.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 8 clusters are net-new: empty `stub_path`, empty `owned_by`. Status matched (200->200) in every one; only body members diverge.

1. cancel-pending-step-behind-running-step#task#18 (representative): `$.Cluster.Applications[0].Version: value_mismatch (expected '3.4.1', got '3.4.0')`, `$.Cluster.MasterPublicDnsName: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')`, `$.Cluster.NormalizedInstanceHours: value_mismatch (expected 0, got 8)`, `$.Cluster.Status.StateChangeReason: missing (expected {'Message': 'Cluster ready to run steps.'}, got None)`.
2. emr-cluster-tags-visibility-and-node-replacement#task#18: Applications[0].Version, MasterPublicDnsName, Status.StateChangeReason as above.
3. emr-cluster-tags-visibility-and-node-replacement#task#23: the same three plus `$.Cluster.Tags[Key="owner-note"].Value: missing (expected '', got None)` and `$.Cluster.VisibleToAllUsers: value_mismatch (expected True, got False)`.
4. emr-cluster-tags-visibility-and-node-replacement#task#25: as #3 plus `$.Cluster.Tags[Key="aws:reserved-prefix"]: extra (expected None, got {'Key': 'aws:reserved-prefix', 'Value': 'x'})` (filed under the AddTags-refusal issue).
5. emr-cluster-ui-link-and-spark-connect-sessions#task#19: `$.Cluster.Status.StateChangeReason: missing (expected {'Message': 'Cluster ready to run steps.'}, got None)`.
6. emr-instance-fleet-cluster-list-and-resize#task#18 (cluster also covers emr-instance-group-cluster-scaling-and-termination-policies#task#20 and #task#30): `$.Cluster.Applications[0].Version: value_mismatch (expected '3.4.1', got '3.4.0')`, `$.Cluster.Status.StateChangeReason: missing (...)`.
7. emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#11: `$.Cluster.Applications[0]: missing (expected {'Name': 'Hadoop', 'Version': '3.4.2'}, got None)`, `$.Cluster.Status.StateChangeReason: missing (...)`.
8. emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#22: `$.Cluster.Applications[0]: missing (expected {'Name': 'Hadoop', 'Version': '3.4.2'}, got None)`.

`3.4.1`/`3.4.2` are the versions the clusters' respective release labels install; `owner-note`, `aws:reserved-prefix` and the instance count behind `8` are this run's probe inputs and fill the templates rather than being requirements themselves.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`); each is a DescribeCluster on a cluster that has reached its waiting state:
1. cancel-pending-step-behind-running-step#task#18 — assert `Cluster.Status.StateChangeReason` == {"Message": "Cluster ready to run steps."}, `Cluster.NormalizedInstanceHours` == 0, `Cluster.Applications[0].Version` == the version the cluster's release label installs, and `Cluster.MasterPublicDnsName` is a DNS name (not an IP literal).
2. emr-cluster-tags-visibility-and-node-replacement#task#18, #task#23, #task#25 — additionally assert `Cluster.VisibleToAllUsers` is true and that a tag added with an empty value round-trips as `"Value": ""`.
3. emr-cluster-ui-link-and-spark-connect-sessions#task#19 — assert the StateChangeReason is present.
4. emr-instance-fleet-cluster-list-and-resize#task#18 — assert StateChangeReason and the application version.
5. emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#11 and #task#22 — assert `Cluster.Applications` lists Hadoop at the release label's version instead of being empty.
