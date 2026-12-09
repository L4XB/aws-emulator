Issue-Source: trace-sweep-divergence
Issue-Trace: elasticmapreduce-release-label-and-instance-type-catalog
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticmapreduce-release-label-and-instance-type-catalog elasticmapreduce-release-label-max-results-has-no-effect
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.AvailableOSReleases[*]
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[Name="AmazonCloudWatchAgent"]
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[Name="Presto"].Version
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->2xx|$.Applications[Name="ZooKeeper"].Version
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->4xx|$.Applications
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->4xx|$.AvailableOSReleases
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->4xx|$.ReleaseLabel
Issue-Key: elasticmapreduce|DescribeReleaseLabel|2xx->4xx|status
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR DescribeReleaseLabel serves a stale catalog and refuses a MaxResults the service accepts

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReleaseLabel

## Description
This issue bundles 3 net-new root causes in the EMR crate (service token `elasticmapreduce`) in ONE operation, DescribeReleaseLabel, sharing ONE fault: the release-label catalog the emulator serves is not the catalog the recordings show, and the operation's pagination argument is treated as a validated, enforced limit rather than the no-op AWS makes of it.

AWS (common): Smithy (com.amazonaws.emr#ElasticMapReduce) DescribeReleaseLabel(ReleaseLabel, NextToken, MaxResults: MaxResultsNumber @range 1..100) -> output {ReleaseLabel, Applications: SimplifiedApplicationList, NextToken, AvailableOSReleases: OSReleaseList}; errors InternalServerException (500), InvalidRequestException (400). The catalog contents are recorded behavior only.

Cause 1 of 3: `AvailableOSReleases` is an outdated Amazon Linux release list.
AWS: recorded behavior — for the queried release label the response lists the Amazon Linux releases that label supports, newest first, and the recording's list is materially newer and longer than the emulator's (26 list positions diverge, the newest expected label being a 2.0.2025xxxx.x generation while the emulator's newest for the same index is a 2.0.2024xxxx.x one).
Emulator: serves a frozen, older catalog, so from some index onwards every element differs and the tail of AWS's list is absent.
Why: callers use `AvailableOSReleases` to pick an `OSReleaseLabel` for RunJobFlow; a client that selects the newest supported release from this list picks one the recorded service no longer offers as newest, and a client that pins a release present in AWS's list cannot find it at all.
Fix: the release-label catalog data the EMR crate serves (the static catalog backing DescribeReleaseLabel) must carry the OS release list the corpus records, and the ordering (newest first) must be preserved.
Traces: elasticmapreduce-release-label-and-instance-type-catalog#task#2.

Cause 2 of 3: `Applications` for a release label omits an application and reports two wrong versions.
AWS: recorded behavior — the release label's application list includes `{"Name": "AmazonCloudWatchAgent", "Version": "1.300031.1"}`, and within the same label Presto is at `0.283` and ZooKeeper at `3.5.10`.
Emulator: omits `AmazonCloudWatchAgent` entirely, and reports Presto `0.284` and ZooKeeper `3.9.1` — versions from a different release generation.
Why: this is the authoritative answer to "what does release emr-x.y.z install"; clients gate features and build classpaths on these versions, and the same wrong versions leak into `Cluster.Applications` on DescribeCluster (filed separately). An application absent from the list reads as not installable on that release.
Fix: the same release-label catalog data, and the derivation DescribeCluster shares with it.
Traces: elasticmapreduce-release-label-max-results-has-no-effect#task#1.

Cause 3 of 3: a MaxResults the service accepts is refused with HTTP 400.
AWS: recorded behavior — the probe (fixture name: "release-label-max-results-has-no-effect") sends a MaxResults value and EMR answers HTTP 200 with the COMPLETE `Applications` and `AvailableOSReleases` catalog for the label: the argument neither truncates the lists nor fails the call. Hypothesis: DescribeReleaseLabel does not paginate its catalog, so MaxResults is accepted and ignored even outside the modeled @range 1..100.
Emulator: answers HTTP 400 and serves no body members at all (`Applications`, `AvailableOSReleases` and `ReleaseLabel` all absent), i.e. it rejects the request instead of answering it.
Why: this is a hard break, not a fidelity nuance — a caller that passes MaxResults (as paginating SDK helpers and the CLI do by default) cannot read the release catalog at all, and the 400 is unrecoverable without changing the client's call.
Fix: DescribeReleaseLabel's handler/validation in the EMR crate — accept `MaxResults` without failing the call and return the full catalog (do not enforce it as a page size for this operation).
Traces: elasticmapreduce-release-label-max-results-has-no-effect#task#3.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). All 3 clusters are net-new: empty `stub_path`, empty `owned_by`.

1. elasticmapreduce-release-label-and-instance-type-catalog#task#2, 200->200: 26 `$.AvailableOSReleases[N]` positions diverge, e.g. `$.AvailableOSReleases[10]: missing (expected {'Label': '2.0.20251027.1'}, got {'Label': '2.0.20241217.0'})`, `$.AvailableOSReleases[11]: missing (expected {'Label': '2.0.20250929.2'}, got {'Label': '2.0.20241113.0'})`, ... `$.AvailableOSReleases[45]`. divergence_key service=elasticmapreduce|DescribeReleaseLabel|status=200->200|keys=$.AvailableOSReleases[10],...
2. elasticmapreduce-release-label-max-results-has-no-effect#task#1 (cluster also covers #task#2), 200->200: `$.Applications[Name="AmazonCloudWatchAgent"]: missing (expected {'Name': 'AmazonCloudWatchAgent', 'Version': '1.300031.1'}, got None)`, `$.Applications[Name="Presto"].Version: value_mismatch (expected '0.283', got '0.284')`, `$.Applications[Name="ZooKeeper"].Version: value_mismatch (expected '3.5.10', got '3.9.1')`.
3. elasticmapreduce-release-label-max-results-has-no-effect#task#3 (cluster also covers #task#4), expected 200 / actual 400: `status: expected 200, got 400`, `$.Applications: missing (expected [{'Name': 'AmazonCloudWatchAgent', 'Version': '1.300031.1'}, {'Name': 'Flink', 'Version': '1.18.0'}, ... {'Name': 'ZooKeeper', 'Version': '3.5.10'}], got None)`, `$.AvailableOSReleases: missing (expected [{'Label': '2023.12.20261117.0'}, ...], got None)`, `$.ReleaseLabel: missing`. divergence_key service=elasticmapreduce|DescribeReleaseLabel|status=200->400|keys=$.Applications,$.AvailableOSReleases,$.ReleaseLabel,status.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`):
1. elasticmapreduce-release-label-and-instance-type-catalog#task#2 — DescribeReleaseLabel for the fixture's release label; assert `AvailableOSReleases` equals the recorded list (same elements, newest first).
2. elasticmapreduce-release-label-max-results-has-no-effect#task#1 — assert `Applications` contains AmazonCloudWatchAgent and that Presto/ZooKeeper carry the versions that release label installs.
3. elasticmapreduce-release-label-max-results-has-no-effect#task#3 — DescribeReleaseLabel with MaxResults set; assert HTTP 200 and that `ReleaseLabel`, the full `Applications` list and the full `AvailableOSReleases` list are returned (MaxResults must neither truncate nor fail the call).
