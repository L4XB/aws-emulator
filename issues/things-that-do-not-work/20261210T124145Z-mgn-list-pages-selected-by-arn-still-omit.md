Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-list-applications-archive-filter-and-paging
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-list-applications-archive-filter-and-paging mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-18aa62538d1c48d20"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-18aa62538d1c48d20"].tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-a72acb68dcc5f89e0"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-a72acb68dcc5f89e0"].tags
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-1e3933cad04d6ffd0"].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-4202f707944a2d2a0"].ssmCommandConfig
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 3ec76f63adbd75ba60ca5a40ee34169138219cbd

# mgn list pages selected by ARN still omit defaulted per-item members (2 causes)

> _Note: this issue was identified against the code base at commit `3ec76f63adbd75ba60ca5a40ee34169138219cbd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
The mgn list handlers serialize each element of a multi-item page through a projection that DROPS members whose value is a default or an empty container, instead of always materializing them as AWS does. Two element shapes are affected on the multi-item path (the one whose items the corpus selects by arn): ApplicationsList elements lose applicationAggregatedStatus.healthStatus and the empty tags map, and ConnectorsList elements lose the whole defaulted ssmCommandConfig structure. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2: ListApplications omits applicationAggregatedStatus.healthStatus and the empty tags map for EVERY item of a multi-item page (fixture mgn-list-applications-archive-filter-and-paging, step task#4).
AWS: Smithy: ListApplications -> POST /ListApplications, code 200, output items -> ApplicationsList, element com.amazonaws.mgn#Application. Application.applicationAggregatedStatus targets com.amazonaws.mgn#ApplicationAggregatedStatus, whose healthStatus member targets ApplicationHealthStatus; Application.tags targets TagsMap (map, @length 0..50, @sensitive). Recorded behavior: every listed application that is healthy, has no source servers and was created without tags carries applicationAggregatedStatus.healthStatus = "HEALTHY" and carries tags as an empty JSON object {} - for every element of the page, not only the first.
Emulator: for each listed application the 200 body carries no applicationAggregatedStatus.healthStatus member and no tags member at all.
Why: a client that renders application health from the list view shows blank health for the whole inventory, and a client that indexes response.items[i].tags[k] without a null guard - safe against AWS, where the map is always present - faults against the emulator. The filter/paging path is the one a console-style enumeration uses, so the loss covers every record rather than one.
Fix: the shared Application serializer used by the ListApplications handler, plus the ApplicationAggregatedStatus construction in application state that leaves healthStatus unset - emit healthStatus, and emit TagsMap as {} when empty instead of omitting the member.
Traces: mgn-list-applications-archive-filter-and-paging#task#4.

Cause 2 of 2: ListConnectors omits the defaulted ssmCommandConfig structure for EVERY item of a multi-item page (fixture mgn-connector-name-and-settings-refusals, step task#5).
AWS: Smithy: ListConnectors -> POST /ListConnectors, code 200, output items -> ConnectorsList, element com.amazonaws.mgn#Connector. Connector.ssmCommandConfig targets com.amazonaws.mgn#ConnectorSsmCommandConfig, a structure whose s3OutputEnabled and cloudWatchOutputEnabled members are BOTH @required (outputS3BucketName and cloudWatchLogGroupName are optional). Recorded behavior: a connector created without an ssmCommandConfig is listed with ssmCommandConfig present and both required flags serialized as false, for every element of the page.
Emulator: neither listed connector carries an ssmCommandConfig member in the 200 body.
Why: both inner members are @required, so an SDK deserializing Connector into a non-optional nested type - or a client reading connector.ssmCommandConfig.s3OutputEnabled without a null guard - breaks, and the effective SSM output configuration of the connector inventory is invisible.
Fix: the shared Connector serializer used by the ListConnectors handler / connector state - persist and serialize a ConnectorSsmCommandConfig defaulted to s3OutputEnabled false and cloudWatchOutputEnabled false when the create request omitted it.
Traces: mgn-connector-name-and-settings-refusals#task#5.

Note on values: the application ids, connector ids, ARNs and names in the recordings are per-run and are not part of the requirement. The requirements are the PRESENCE of applicationAggregatedStatus.healthStatus, of tags as {} when empty, and of ssmCommandConfig with both @required booleans set to false when defaulted - on every element of a list page, not only the first.

Related open issues that do NOT cover these two clusters: 20261210T050338Z-mgn-arn-matched-list-pages-drop-defaulted-per.md and 20261209T184943Z-mgn-multi-item-list-pages-omit-per-item.md describe the same two omissions, but their recorded replay keys are qualified by per-run application/connector ARNs, which change on every replay, so neither pointer resolves these clusters and the replay report reports both unowned (owned_by: none, stub_path: none). 20261209T172621Z-mgn-application-responses-omit-aggregated-status-health-empty.md and 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md cover the single-resource and first-element paths only. A durable fix must make the omission impossible for any element of any page, independent of the generated ids.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, score_pct=48.1, divergence_count=40).

Cause 1 - fixture mgn-list-applications-archive-filter-and-paging, step task#4, ListApplications, expected 200 / actual 200, affected_count 1:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-a72acb68dcc5f89e0"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-a72acb68dcc5f89e0"].tags: missing (expected {}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-18aa62538d1c48d20"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-18aa62538d1c48d20"].tags: missing (expected {}, got None)
  divergence_key: service=mgn|ListApplications|status=200->200|keys=$.items[arn=...].applicationAggregatedStatus.healthStatus,$.items[arn=...].tags; owned_by: none; stub_path: none.

Cause 2 - fixture mgn-connector-name-and-settings-refusals, step task#5, ListConnectors, expected 200 / actual 200, affected_count 1:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-4202f707944a2d2a0"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-1e3933cad04d6ffd0"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  divergence_key: service=mgn|ListConnectors|status=200->200|keys=$.items[arn=...].ssmCommandConfig; owned_by: none; stub_path: none.

Model evidence (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): com.amazonaws.mgn#Application.applicationAggregatedStatus -> ApplicationAggregatedStatus; ApplicationAggregatedStatus.healthStatus -> ApplicationHealthStatus; Application.tags -> TagsMap (map, @length 0..50, @sensitive); com.amazonaws.mgn#Connector.ssmCommandConfig -> ConnectorSsmCommandConfig; ConnectorSsmCommandConfig.s3OutputEnabled and .cloudWatchOutputEnabled -> Boolean, both @required. Both steps returned the correct HTTP status 200, so the divergence is purely the omitted members.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1 (representative, mgn-list-applications-archive-filter-and-paging#task#4): create two applications with no tags, then POST /ListApplications so the page carries BOTH of them; each item is missing applicationAggregatedStatus.healthStatus and missing tags (expected {}).
4. Cause 2 (mgn-connector-name-and-settings-refusals#task#5): create two connectors with {"name": ..., "ssmInstanceID": "mi-..."} and NO ssmCommandConfig, then POST /ListConnectors; neither item carries ssmCommandConfig (expected {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}).
5. Re-replay BOTH fixture#step bindings (issue_trace/issue_step plus every entry of trace_ids) to confirm both causes are closed.
