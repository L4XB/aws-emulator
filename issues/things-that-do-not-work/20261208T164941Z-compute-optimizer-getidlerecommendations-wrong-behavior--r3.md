Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 3ff710ae9523b9618cd5ce7196e5edbbf6733098

# The idle analysis holds no row of the five resource types it shares with the rightsizing readers, so `idle` is a constant False and the seed's own agreement claim is false

_Filed: 2026-12-08T16:49:41Z_
_Operation: GetIdleRecommendations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3ff710ae9523b9618cd5ce7196e5edbbf6733098`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The idle-resource analysis is a fixed in-crate seed of eight rows covering only `ec2:natgateway`, `ec2:volume`, `dynamodb:table`, `elasticache:cluster`, `memorydb:cluster`, `rds:cluster`, `workspaces:workspace` and `sagemaker:endpoint`. It holds no `ec2:instance`, `rds:db`, `autoscaling:autoScalingGroup` or `ecs:service` row, and `seed_idle_resource_analyses()` at `state.rs:4170` is the ONLY path that ever fills the store (no handler writes to it). Three consequences, one cause:

1. `RDSDBRecommendation$idle` and `InstanceRecommendation$idle` are computed by looking the LIVE resource's ARN up in that store (`state.rs:3474`, `get_ec2_instance_recommendations.rs:375`, and the `Idle` export column at `state/export.rs:1264`). Since no seeded row is an instance or a DB instance, the lookup can never succeed: both members are the constant `"False"` for every resource a caller can observe, and the `IDLE_TRUE` arm is unreachable code. This contradicts the rule both call sites state ("it is exactly when this service also holds an IDLE recommendation for it") and the store field's own doc ("It is the SINGLE source for an idle resource: `GetRDSDatabaseRecommendations$idle` is derived from it too").
2. `idle.rs` declares EC2Instance, EBSVolume, ECSService, RDSDBInstance and AutoScalingGroup as resource types the idle analysis covers and states that "the idle analysis of one resource is summarised under the same group the rightsizing analysis of that resource is" — yet no account can ever hold an idle row of four of those five groups, so their `idleSummaries` counts in `GetRecommendationSummaries` are structurally zero and a `ResourceType` filter naming them always selects nothing.
3. The seed justifies its one EBS row by claiming the rightsizing analysis agrees with it — "plus an UNATTACHED Amazon EBS volume, which the rightsizing analysis of the account's volumes ([`analysed_volumes`]) reports no recommendation for either, because a volume attached to nothing carries no workload to rightsize". `analysed_volumes`/`observed_volume` implement no such rule: a volume is dropped only when it published no utilization, and attachment state is read ONLY to decide `root_volume`. So a live, unattached volume with published metrics IS reported as a rightsizing candidate and is never reported idle, while the seeded volume is absent from the rightsizing answer merely because `vol-0a1b2c3d4e5f60009` is in no EC2 inventory at all.

The crate already has the live sweeps this analysis would need (`analysed_volumes` reads EC2's volume store and CloudWatch; `analysed_instances` reads EC2's instance store and CloudWatch, including whether the instance is RUNNING and what it published), so the idle surface is skipping inventory readers the crate already owns rather than lacking them.

## Evidence

The seed and its agreement claim — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/state/idle.rs:312-317:
```
/// The set holds the resource kinds Compute Optimizer reports ONLY as idle resources — a NAT
/// gateway, a DynamoDB table, an ElastiCache cluster, a MemoryDB cluster, a DocumentDB
/// cluster, a WorkSpace and a SageMaker endpoint — plus an UNATTACHED Amazon EBS volume,
/// which the rightsizing analysis of the account's volumes ([`analysed_volumes`]) reports no
/// recommendation for either, because a
/// volume attached to nothing carries no workload to rightsize.
```
The eight rows it returns (idle.rs:356-482) are `natgateway/nat-0a1b2c3d4e5f60001`, `volume/vol-0a1b2c3d4e5f60009`, `table/legacy-sessions`, `cluster:sessions-cache`, `cluster/leaderboard-archive`, `cluster:docdb-reporting`, `workspace/ws-0a1b2c3d4e5f6`, `endpoint/scoring-canary` — no `instance/...`, no `db/...`.

The only path that fills the store — src/state.rs:4170:
```
            idle_recommendations: seed_idle_resource_analyses().into_iter().collect(),
```
and the field's own claim — src/state.rs:4136-4141:
```
    /// The resources Compute Optimizer's analysis found IDLE, which
    /// `GetIdleRecommendations` reports. Part of the store's initial value rather than
    /// something a reader writes on first use: that reader REPORTS this analysis and must
    /// not mutate the store (see [`IdleRecommendationStore`] and
    /// [`seed_idle_resource_analyses`]). It is the SINGLE source for an idle resource:
    /// `GetRDSDatabaseRecommendations$idle` is derived from it too.
```

The two readers whose `idle` member can therefore never be True — src/state.rs:3471-3481:
```
            // "Describes if an Amazon Aurora or RDS database is idle": it is exactly when this
            // service also holds an IDLE recommendation for it, which is the record
            // `GetIdleRecommendations` reports.
            idle: Some(
                if self.idle_recommendations.get(&resource_arn).is_some() {
                    IDLE_TRUE
                } else {
                    IDLE_FALSE
                }
                .to_string(),
            ),
```
and src/ops/get_ec2_instance_recommendations.rs:372-375:
```
                // "Describes if an Amazon EC2 instance is idle": it is exactly when this
                // service also holds an IDLE recommendation for it, which is the record
                // `GetIdleRecommendations` reports.
                let idle = guard.idle_recommendations.get(arn).is_some();
```
(the same lookup for the export's `Idle` column at src/state/export.rs:1261-1264).

The ARNs those lookups use are built for the LIVE resource: the instances come from the Amazon EC2 store — src/state/ec2_inventory.rs:224-234:
```
    // Pass one, under the Amazon EC2 store's lock alone: the instances of this Region and what
    // each of them runs. The lock is released before the metric store is read.
    let candidates = analysed_candidates(&inventory.lock(), region);
```
so no seeded row's identity can ever equal one of them.

The idle/rightsizing agreement the crate states — src/state/idle.rs:526-528:
```
/// against `RdsDBInstance`); the rest spell them identically. Stated once here, so the idle
/// analysis of one resource is summarised under the same group the rightsizing analysis of
/// that resource is.
```
with EC2Instance/EBSVolume/ECSService/RDSDBInstance/AutoScalingGroup all mapped at idle.rs:530-535, and the ARN catalog that classifies them at idle.rs:495-502 (`("ec2", "instance") => "EC2Instance"`, `("rds", "db") => "RDSDBInstance"`).

Why the "unattached" justification is not a rule the volume analysis implements — src/state/ebs_inventory.rs:195-202:
```
    // "Compute Optimizer generates recommendations for ... volumes that meet a specific set of
    // requirements": the utilization observed on the volume over the look-back period is the
    // analysis's input — Amazon EBS publishes it while the volume is attached to a running
    // instance — so a volume the account published none for has no finding at all.
    let samples = observed_samples(observations, &volume_id, oldest, now);
    if samples.is_empty() {
        return None;
    }
```
and the only use of attachment state, src/state/ebs_inventory.rs:301-305:
```
        // The attachments the volume holds NOW, as Amazon EC2 reports them — one whose attach
        root_volume: Some(record.attachments_at(live).iter().any(|attachment| {
```
The selection itself (ebs_inventory.rs:146-154) filters on withdrawal, Region and published samples only.

Test coverage: tests/all/idle_recommendations.rs drives the seeded rows, and tests/all/ec2_instance_recommendations.rs / rds_database_recommendations.rs assert the reported `idle` member only where the store holds no matching row, so nothing pins `idle: "True"` for any resource (the `IDLE_TRUE` arm is never exercised over the wire).

## Steps to Reproduce

1. Boot the emulator with Compute Optimizer, EC2 and CloudWatch mounted; UpdateEnrollmentStatus(status="Active") and wait out crate::state::ANALYSIS_DELAY.
2. Create an EC2 instance and publish a CloudWatch CPU series of zeros for it (as tests/all/ec2_instance_recommendations.rs does), so the analysis observes a completely unused instance.
3. Call GetEC2InstanceRecommendations: the instance is reported with idle: "False" — and no series of metrics can ever change that, because the idle store holds no ec2:instance row and nothing can add one (src/state.rs:4170 is its only writer).
4. Call GetIdleRecommendations: the answer never names that instance; it names nat-0a1b2c3d4e5f60001, vol-0a1b2c3d4e5f60009, legacy-sessions, … — identities EC2's DescribeNatGateways/DescribeVolumes and DynamoDB's ListTables do not hold.
5. Call GetRecommendationSummaries: the Ec2Instance, AutoScalingGroup, EcsService and RdsDBInstance groups report idleSummaries with every count at zero, although idle.rs:526-535 declares those groups idle-covered.
6. Create an EBS volume, leave it attached to nothing, and publish volume metrics for it: GetEBSVolumeRecommendations reports a rightsizing recommendation for it (ebs_inventory.rs excludes a volume only for having no samples), and GetIdleRecommendations reports no Unattached row for it — the opposite of the agreement idle.rs:312-317 states.
