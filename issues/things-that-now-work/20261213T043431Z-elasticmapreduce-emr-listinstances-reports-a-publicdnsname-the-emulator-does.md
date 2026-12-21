Issue-Source: trace-sweep-divergence
Issue-Trace: emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster
Issue-Step: task#18
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|ListInstances|2xx->2xx|$.Instances[*].PublicDnsName
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 12dd2ba5625469a41ccea35362f6cc863118630b

# EMR ListInstances reports a PublicDnsName the emulator does not own and AWS would never emit

> _Note: this issue was identified against the code base at commit `12dd2ba5625469a41ccea35362f6cc863118630b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstances

## Description
Cause 1 of 1: ListInstances advertises each cluster instance's public DNS name in a domain that is neither AWS's public-DNS form nor a host the emulator itself answers on.
AWS: Smithy: Instance.PublicDnsName (target String), documented as "The public DNS name of the instance"; the model places no pattern on it, so the wire form comes from recorded behavior. AWS EC2-backed EMR instances report a public DNS name in the service's own public-DNS namespace - the regional `compute.amazonaws.com` form, i.e. `ec2-<public-ipv4-with-dots-replaced-by-dashes>.<region>.compute.amazonaws.com` for a non-us-east-1 region. The fixture asserts the field as `<shaped-not-asserted>`: the particular address is a per-run value and is NOT a requirement, but the field being a name in a namespace the responder can actually be reached through IS. The replay classifies the emulator's answer with verdict `host_not_own`, i.e. the emulator announced a host other than the one it is served on.
Emulator: the field is populated with a name under the reserved `.localhost` pseudo-TLD - replay reports `$.Instances[0].PublicDnsName: host_not_own (expected '<shaped-not-asserted>', got 'ec2-3-0-0-4.us-west-2.compute.localhost')` at HTTP 200. The emulator synthesizes the AWS prefix and region labels but swaps the registrable suffix for `compute.localhost`, a name no resolver maps to the emulator's data listener and which the emulator does not serve.
Why: PublicDnsName is a connection target. A client that takes it and connects - an SSH/bootstrap step, a Hadoop/Spark client addressing the master or a worker, a health probe, or any test that resolves the returned host - gets a name-resolution failure or, worse, is sent to the local loopback namespace instead of the emulated instance. Against AWS the same code path reaches the node. Code that merely parses the name also breaks: the recovered region/IP-bearing label is in the wrong namespace, so suffix checks against `compute.amazonaws.com` fail and any derivation of the instance's address from its DNS name is wrong.
Fix: the ListInstances handler's instance projection in the EMR service crate (services/service-com-amazonaws-emr-elasticmapreduce/src/ops/, with the instance records in src/state.rs), wherever the synthetic public DNS name is composed. It must emit either the AWS-shaped `ec2-<dashed-public-ip>.<region>.compute.amazonaws.com` name or a host the emulator actually answers on - never a `.localhost` name it does not own. The same composition should be checked for PrivateDnsName and for the cluster-level master DNS name so the fix is not applied to one field only.
Traces: emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster#task#18.

Note: the open issue "EMR DescribeCluster omits StateChangeReason and misreports applications, visibility, tags and cost" (20261209T115042Z-elasticmapreduce-emr-describecluster-omits-statechangereason-and-misreports-applications-visibility.md) carries a DescribeCluster MasterPublicDnsName observation, but it owns only the DescribeCluster replay keys and does not cover ListInstances' per-instance PublicDnsName, which is this issue's cause and is not owned by any open issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

Fixture emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster, step task#18, ListInstances, expected HTTP 200 / actual HTTP 200, verdict mismatch:
  $.Instances[0].PublicDnsName: host_not_own (expected '<shaped-not-asserted>', got 'ec2-3-0-0-4.us-west-2.compute.localhost')

Expected (AWS): a public DNS name in AWS's regional public-DNS namespace, of the form ec2-<public-ipv4-with-dashes>.<region>.compute.amazonaws.com - the specific address and region label are per-run values, the namespace is not.
Actual (emulator): ec2-3-0-0-4.us-west-2.compute.localhost - the AWS prefix and region labels with the registrable suffix replaced by compute.localhost, a reserved pseudo-TLD name that resolves to loopback and that the emulator does not serve. The replay's host_not_own classification is exactly this: a host announced that is not the one the responder is reached on.

Model evidence: smithy_query query=shape shape=Instance on services/service-com-amazonaws-emr-elasticmapreduce/smithy-model/com-amazonaws-emr-elasticmapreduce.json gives PublicDnsName -> String, doc "The public DNS name of the instance", with no pattern constraint; the wire form is therefore recorded behavior.

The status (200) and the rest of the Instances projection match; only this field diverges.

## Steps to Reproduce
1. Boot the emulator built from this checkout.
2. Replay fixture emr-keepalive-flag-scaling-policy-and-task-group-on-running-cluster from trace set simparity-wire-aws-v1 up to step task#18 (a RUNNING cluster with a task group added).
3. At step task#18 call ListInstances for the cluster and read Instances[0].PublicDnsName.
4. Observe a name ending in .compute.localhost rather than .compute.amazonaws.com; attempt to resolve or connect to the returned host and observe it does not reach the emulator's instance endpoint, which is what the replay flags as host_not_own.
