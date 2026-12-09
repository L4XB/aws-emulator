Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read kafka-provisioned-topic-admin-lifecycle kafka-topic-partition-layout-provisioned
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|DescribeConfiguration|2xx->2xx|$.creationTime
Issue-Key: kafka|DescribeConfiguration|2xx->2xx|$.latestRevision.creationTime
Issue-Key: kafka|DescribeConfigurationRevision|2xx->2xx|$.creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-398e1e03/270558d3-93fd-4d97-9b0b-0677f6ab0eb1-1"].creationTime
Issue-Key: kafka|ListConfigurations|2xx->2xx|$.configurations[arn="arn:aws:kafka:us-west-2:000000000000:configuration/sim2real-probe-kafka-ts-398e1e03/270558d3-93fd-4d97-9b0b-0677f6ab0eb1-1"].latestRevision.creationTime
Issue-Key: kafka|DescribeTopic|2xx->2xx|$.configs
Issue-Key: kafka|DescribeClusterV2|2xx->2xx|$.clusterInfo.provisioned.brokerNodeGroupInfo.brokerAZDistribution
Issue-Key: kafka|DescribeClusterV2|2xx->2xx|$.clusterInfo.provisioned.brokerNodeGroupInfo.connectivityInfo
Issue-Commit: a17d941057fd0ffc1e768650142a983b72fa5e2d

# MSK read responses omit server-side defaults and over-precise timestamps (5 causes)

> _Note: this issue was identified against the code base at commit `a17d941057fd0ffc1e768650142a983b72fa5e2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfiguration

## Description
The MSK (kafka) emulator's 200-level read responses are shaped differently from AWS: timestamps are serialized with more fractional-second precision than MSK returns, and two describe paths drop the server-side defaults AWS materializes at create time. Five causes, all on the kafka service, all status 200 on both sides (so a client sees a well-formed but wrong body).

Cause 1 of 5 — DescribeConfiguration creationTime precision.
AWS: Smithy models CreationTime as com.amazonaws.kafka#__timestampIso8601 with timestampFormat 'date-time' (RFC3339). Recorded behavior: MSK accepts up to nine fractional digits on write and renders the value on read as a UTC RFC3339 instant with exactly three fractional digits and a 'Z' offset (e.g. '<yyyy-mm-dd>T<hh:mm:ss>.<mmm>Z'). The requirement is the serialized shape — three fractional digits, UTC 'Z' — not any particular instant; the instant itself is a per-run value.
Emulator: serializes six fractional digits, e.g. '2026-12-09T10:31:59.459992Z' for $.creationTime and $.latestRevision.creationTime, which fails the recorded shape assertion.
Why: a client parsing or string-comparing MSK timestamps (or round-tripping them into a request) sees a precision AWS never emits; fixed-width timestamp parsers and golden-file comparisons break.
Fix: the kafka timestamp serializer used by the configuration read path — truncate/round __timestampIso8601 to milliseconds before rendering.
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#3.

Cause 2 of 5 — DescribeConfigurationRevision creationTime precision.
AWS: same contract on DescribeConfigurationRevision (GET /v1/configurations/{Arn}/revisions/{Revision}); CreationTime is __timestampIso8601, rendered with three fractional digits and 'Z'.
Emulator: six fractional digits on $.creationTime.
Why / Fix: as Cause 1, on the configuration-revision read path.
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#4 (also #task#5).

Cause 3 of 5 — ListConfigurations creationTime precision.
AWS: ListConfigurations (GET /v1/configurations) returns each Configuration with CreationTime and LatestRevision.CreationTime in the same three-fractional-digit UTC form.
Emulator: six fractional digits on $.configurations[*].creationTime and $.configurations[*].latestRevision.creationTime.
Why / Fix: as Cause 1, on the list path's element serializer (the same defect surfaces through three operations, so fixing one shared serializer should close all three — but each is asserted separately).
Traces: kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read#task#7.

Cause 4 of 5 — DescribeTopic Configs returns only the client's overrides, not the effective topic configuration.
AWS: Smithy models DescribeTopic.Configs as __string (jsonName 'configs'); recorded behavior is that it carries a base64-encoded JSON object of the topic's COMPLETE effective configuration — every broker/topic default (cleanup.policy, compression.type and the per-codec compression levels, delete.retention.ms, file.delete.delay.ms, flush.messages, flush.ms, index.interval.bytes, local.retention.*, max.compaction.lag.ms, max.message.bytes, message.* keys, min.insync.replicas, preallocate, remote.storage.enable, retention.bytes, retention.ms, segment.*, unclean.leader.election.enable, etc.) with the values supplied at CreateTopic/UpdateTopic applied on top, keys sorted and the JSON rendered compactly (no space after ':').
Emulator: returns base64 of just the override the client sent — the decoded body is a single-entry object containing only the retention override, and it is rendered with a space after the colon.
Why: a client reading a topic's effective configuration (console-style config views, drift detection, config-diff tooling) sees essentially no configuration and cannot tell a default from an unset value; the formatting difference also breaks byte-level comparison of the blob.
Fix: DescribeTopic's response construction/state — materialize the default topic-config map at topic creation and merge client overrides into it, then serialize sorted-compact JSON before base64.
Traces: kafka-provisioned-topic-admin-lifecycle#task#8 (also #task#12).

Cause 5 of 5 — DescribeClusterV2 omits brokerNodeGroupInfo defaults AWS materializes at create.
AWS: Smithy BrokerNodeGroupInfo.BrokerAZDistribution documents "This is an optional parameter. If you don't specify it, Amazon MSK gives it the value DEFAULT", and BrokerNodeGroupInfo.ConnectivityInfo is echoed back with its defaults filled in: publicAccess.type 'DISABLED', vpcConnectivity.clientAuthentication.tls.enabled false, vpcConnectivity.clientAuthentication.sasl.scram.enabled false, vpcConnectivity.clientAuthentication.sasl.iam.enabled false, and networkType 'IPV4' (ConnectivityInfo.NetworkType defaults to the IPv4 network type). So a provisioned cluster created without these members still reports them on DescribeClusterV2.
Emulator: $.clusterInfo.provisioned.brokerNodeGroupInfo.brokerAZDistribution is absent and $.clusterInfo.provisioned.brokerNodeGroupInfo.connectivityInfo is absent entirely.
Why: a client that reads back a cluster to decide whether public access or VPC-connectivity auth is enabled (or to re-submit the structure on an update) finds the members missing and must guess; infrastructure tools that diff declared vs actual configuration report spurious drift. (The open issue 20261117T225957Z-kafka-msk-response-payloads-omit-modeled-fields covers tagging content-length and ListClustersV2 serverless securityGroupIds — different members and operations, and it does not carry this step's replay key.)
Fix: cluster creation state plus the DescribeClusterV2 provisioned serializer — default brokerAZDistribution to DEFAULT and populate connectivityInfo with its documented defaults at create time.
Traces: kafka-topic-partition-layout-provisioned#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (65 fixtures, 300 steps, 271 passed, 29 mismatched, score 90.3%). Expected (AWS recording) vs actual (emulator), all 200/200:
1. DescribeConfiguration — $.creationTime and $.latestRevision.creationTime: expected the recorded three-fractional-digit UTC shape, got '2026-12-09T10:31:59.459992Z' / '2026-12-09T10:31:59.475858Z' (six fractional digits; the instants themselves are per-run values and not the requirement).
2. DescribeConfigurationRevision — $.creationTime: same six-digit precision mismatch (2 steps).
3. ListConfigurations — $.configurations[arn=...].creationTime and .latestRevision.creationTime: same six-digit precision mismatch.
4. DescribeTopic — $.configs: expected base64 of the full effective topic configuration (decodes to a sorted, compact JSON object with ~40 keys: cleanup.policy=delete, compression.type=producer, compression.gzip.level=-1, compression.lz4.level=9, compression.zstd.level=3, delete.retention.ms=86400000, file.delete.delay.ms=60000, flush.messages/flush.ms=9223372036854775807, index.interval.bytes=4096, local.retention.bytes/ms=-2, max.message.bytes=1048588, min.insync.replicas=1, preallocate=false, remote.storage.enable=false, retention.bytes=-1, retention.ms=7200000, segment.bytes=1073741824, segment.index.bytes=10485760, segment.ms=604800000, unclean.leader.election.enable=true, ...); got base64 of '{"retention.ms": "7200000"}' — overrides only, and non-compact JSON (2 steps).
5. DescribeClusterV2 — $.clusterInfo.provisioned.brokerNodeGroupInfo.brokerAZDistribution: expected 'DEFAULT', got None; $.clusterInfo.provisioned.brokerNodeGroupInfo.connectivityInfo: expected {'publicAccess': {'type': 'DISABLED'}, 'vpcConnectivity': {'clientAuthentication': {'tls': {'enabled': false}, 'sasl': {'scram': {'enabled': false}, 'iam': {'enabled': false}}}}, 'networkType': 'IPV4'}, got None.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Representative: fixture kafka-configuration-creation-time-utc-z-up-to-nine-digits-on-write-three-on-read, step task#3 — CreateConfiguration then DescribeConfiguration, and inspect the fractional-second digit count of $.creationTime (expect three, 'Z'-suffixed; emulator emits six).
3. Same fixture steps task#4 and task#7 for DescribeConfigurationRevision and ListConfigurations.
4. Fixture kafka-provisioned-topic-admin-lifecycle step task#8 — CreateTopic with a retention override, then DescribeTopic; base64-decode $.configs and confirm the complete default config map is present, sorted and compactly encoded.
5. Fixture kafka-topic-partition-layout-provisioned step task#6 — DescribeClusterV2 on a provisioned cluster created without brokerAZDistribution/connectivityInfo; confirm both members are present with their AWS defaults.
6. All five causes must be closed before submitting.
