Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-answers-every-query-whatever-the-token pi.list-available-resource-metrics-answers-one-page-whatever-the-token pi.list-available-resource-dimensions-metric-other-than-db-load-rejected
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-answers-every-query-whatever-the-token|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-metrics-answers-one-page-whatever-the-token|_source_instance#2|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Key: pi.list-available-resource-dimensions-metric-other-than-db-load-rejected|_source_instance#1|AssertionError|raise AssertionError(f"the source instance was still {state!r} at its deadline")
Issue-Commit: 7b47b075edf4dbac2671622b59d771e63de3d52d

# pi: the RDS source DB instance these PI checks provision in a client-created DB subnet group never reaches DBInstanceStatus 'available', so three pi checks reach no verdict

> _Note: this issue was identified against the code base at commit `7b47b075edf4dbac2671622b59d771e63de3d52d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBInstances

## Description
Cause 1 of 1: a PI-enabled MySQL DB instance created with an explicit DBSubnetGroupName (a client-created group over the check's own VPC subnets) is still reported with DBInstanceStatus 'creating' when the check's provisioning wait expires, so the Performance Insights operations the three checks exist to grade are never called.

Failing check ids for this cause: pi.get-resource-metrics-answers-every-query-whatever-the-token, pi.list-available-resource-metrics-answers-one-page-whatever-the-token, pi.list-available-resource-dimensions-metric-other-than-db-load-rejected.

AWS: Smithy model, RDS DBInstance$DBInstanceStatus — "The current state of this database" (free-form string; the RDS User Guide status table is the vocabulary). AWS CreateDBInstance answers a record in 'creating' and the instance moves to 'available' on its own, within minutes, whether the instance is placed in the account's `default` DB subnet group or in a group the caller created with CreateDBSubnetGroup; the group's identity does not change whether the instance ever becomes available. The recorded behavior shows the same thing from the other side: the one pi check that creates its source WITHOUT naming a DBSubnetGroupName (pi.describe-dimension-keys-sorted-by-load-descending, which uses the boto3 `db_instance_available` waiter) gets past the wait on this same emulator and dies later, at its MySQL connect — so provisioning to 'available' is reachable here, just not for an instance placed in a caller-created group.

Emulator: for all three checks the provisioning poll ends with AssertionError: the source instance was still 'creating' at its deadline — i.e. DescribeDBInstances(DBInstanceIdentifier=<name>) keeps answering DBInstanceStatus='creating' for the whole budget (up to _PROVISION_BUDGET_S = 1500 s) after a CreateDBInstance that was accepted. No error, no 'failed'/'incompatible-*'/'storage-full' terminal state: the record simply never settles. The create itself is accepted (DescribeDBInstances finds the instance, so it is in the store), and the status/ready_at machinery exists — CreateDBInstance computes (pending_status, ready_at) via crate::state::provisioning_to(DB_INSTANCE_STATUS_AVAILABLE, cluster_ready_at) and stores status = DB_INSTANCE_STATUS_CREATING with the due instant on the record. Hypothesis: for an instance whose db_subnet_group_name is a caller-created group (not crate::state::DEFAULT_DB_SUBNET_GROUP), the pending 'available' transition is never applied on read — the branch that resolves the group's network is only taken for the default group — so the stored 'creating' is served forever.

Why: a client that does what every AWS RDS tutorial and the boto3 `db_instance_available` waiter do — create a DB instance into its own DB subnet group, then poll DescribeDBInstances until DBInstanceStatus is 'available' — hangs until its own timeout and never gets a usable instance. Every downstream workflow is unreachable: nothing can read Endpoint, open a session, or (as here) ask Performance Insights about the instance's DbiResourceId, so the whole PI control-plane surface that needs a real source (GetResourceMetrics, ListAvailableResourceMetrics, ListAvailableResourceDimensions) cannot be exercised at all.

Fix: the RDS DB-instance lifecycle — where the stored pending_status/ready_at is settled onto DBInstanceStatus for a read (the shared crate::state DB-instance projection used by DescribeDBInstances), and the CreateDBInstance path that sets it. It must not depend on which DB subnet group the instance was placed in.

Traces: the three check ids above; the contrasting PASSING-past-the-wait example is pi.describe-dimension-keys-sorted-by-load-descending (owned by 20261120T153000Z-pi-rds-the-published-db-instance-endpoint-is-unreachable-from-the-replay-client.md, which is a different, endpoint-reachability cause and does NOT cover this one). Open issues 20261118T181500Z-rds-the-published-endpoint-of-a-served-engine-is-the-core-listeners.md and 20261122T000359Z-rds-db-instance-envelopes-publish-the-emulator-s.md concern the ADDRESS/PORT a DB instance publishes once available, not whether it ever becomes available, so neither covers this either.

## Evidence
All three failures, verbatim tail from the replay report:

[mismatch] pi.get-resource-metrics-answers-every-query-whatever-the-token
  File "check_pi_get_resource_metrics_answers_every_query_whatever_the_token.py", line 122, in _source_instance
    raise AssertionError(f"the source instance was still {state!r} at its deadline")
  AssertionError: the source instance was still 'creating' at its deadline

[mismatch] pi.list-available-resource-metrics-answers-one-page-whatever-the-token
  File "check_pi_list_available_resource_metrics_answers_one_page_whatever_the_token.py", line 131, in _source_instance
  AssertionError: the source instance was still 'creating' at its deadline

[mismatch] pi.list-available-resource-dimensions-metric-other-than-db-load-rejected
  File "check_pi_list_available_resource_dimensions_metric_other_than_db_load_rejected.py", line 138, in _source_instance
  AssertionError: the source instance was still 'creating' at its deadline

Expected (AWS): after CreateDBInstance(Engine='mysql', DBInstanceClass='db.t3.medium', AllocatedStorage=20, StorageType='gp2', EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName='<caller-created group>', VpcSecurityGroupIds=[<sg>]) is accepted, DescribeDBInstances reports DBInstanceStatus 'creating' and then 'available', with PerformanceInsightsEnabled=true and a DbiResourceId the pi calls can be made against.

Actual (emulator): DescribeDBInstances answers DBInstanceStatus='creating' on every poll for the whole budget (≤1500 s), never 'available' and never a terminal failure state. The same emulator does serve 'available' for a source created WITHOUT DBSubnetGroupName (pi.describe-dimension-keys-sorted-by-load-descending reaches its MySQL connect, which is downstream of the waiter).

Status/code: no HTTP error is involved — both CreateDBInstance and DescribeDBInstances answer 200; the divergence is the value of DBInstance.DBInstanceStatus, which stays at the literal 'creating' instead of advancing to 'available'. 'creating' and 'available' are the fixed status tokens; the instance identifier, the group name and the DbiResourceId are per-run values from the request and the emulator's state.

## Steps to Reproduce
1. EC2: create a VPC with subnets in at least two AZs and a security group (as the checks' network fixture does).
2. RDS: CreateDBSubnetGroup(DBSubnetGroupName='<name>-sng', DBSubnetGroupDescription='...', SubnetIds=[<those subnets>]).
3. RDS: CreateDBInstance(DBInstanceIdentifier='<name>', DBInstanceClass='db.t3.medium', Engine='mysql', MasterUsername='piadmin', MasterUserPassword='<secret>', AllocatedStorage=20, StorageType='gp2', BackupRetentionPeriod=0, MultiAZ=False, PubliclyAccessible=False, EnablePerformanceInsights=True, PerformanceInsightsRetentionPeriod=7, DBSubnetGroupName='<name>-sng', VpcSecurityGroupIds=['<sg-id>']).
4. Poll DescribeDBInstances(DBInstanceIdentifier='<name>') every 2 s (or use the boto3 'db_instance_available' waiter). Observe DBInstanceStatus stays 'creating' indefinitely — it never becomes 'available' and never reaches a terminal failure state.
5. Contrast: repeat step 3 omitting DBSubnetGroupName (so the instance lands in the account's `default` DB subnet group) and poll again — the instance does reach 'available'.
6. Because step 4 never settles, GetResourceMetrics / ListAvailableResourceMetrics / ListAvailableResourceDimensions for that source's DbiResourceId are never called.
