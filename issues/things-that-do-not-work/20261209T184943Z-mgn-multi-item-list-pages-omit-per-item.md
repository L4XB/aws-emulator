Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-list-applications-archive-filter-and-paging
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-list-applications-archive-filter-and-paging mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-ba51445d7947340e0"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-ba51445d7947340e0"].tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e0b34444243dffa10"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e0b34444243dffa10"].tags
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-3694cc67cc9c75120"].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-e6b6c3c345fc0fab0"].ssmCommandConfig
Issue-Commit: 67435c242c6cc31d9abcc6fcd3c1b8f0f32acf43

# mgn multi-item list pages omit per-item defaulted members

> _Note: this issue was identified against the code base at commit `67435c242c6cc31d9abcc6fcd3c1b8f0f32acf43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
The mgn list operations serialize each item of a multi-item page through a projection that DROPS members whose value is a default or an empty container, instead of materializing them the way AWS always does. Two shapes are affected on the multi-item (ARN-matched) paging path: ApplicationsList elements lose applicationAggregatedStatus.healthStatus and the empty tags map, and ConnectorsList elements lose the whole defaulted ssmCommandConfig structure. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2 - ListApplications omits applicationAggregatedStatus.healthStatus and the empty tags map for EVERY item of a multi-item page.
AWS: Smithy: ListApplications -> output ListApplicationsResponse.items of ApplicationsList, element shape com.amazonaws.mgn#Application, HTTP 200. Application.applicationAggregatedStatus targets ApplicationAggregatedStatus, whose healthStatus member targets ApplicationHealthStatus; Application.tags targets TagsMap (@length 0..50, @sensitive). Recorded behavior: each listed application - healthy, with no source servers and no tags supplied on create - carries applicationAggregatedStatus.healthStatus = "HEALTHY" and carries tags as an empty JSON object {}, for every element of the page and not just the first.
Emulator: for both listed applications (selected by their arn) the 200 body has no applicationAggregatedStatus.healthStatus member and no tags member at all.
Why: a client that renders application health from the list view shows blank health for every application in the inventory, and a client that indexes response.items[i].tags[k] without a null guard - safe against AWS, where the map is always present - faults on the emulator. The paging/filter path is the one a console-style enumeration uses, so the loss is total rather than incidental.
Fix: the shared Application serializer used by the ListApplications handler (and the ApplicationAggregatedStatus construction in application state that leaves healthStatus unset) - emit healthStatus and emit TagsMap as {} when empty rather than omitting the member.
Traces: mgn-list-applications-archive-filter-and-paging#task#4.

Cause 2 of 2 - ListConnectors omits the defaulted ssmCommandConfig structure for EVERY item of a multi-item page.
AWS: Smithy: ListConnectors -> output items of ConnectorsList, element shape com.amazonaws.mgn#Connector, HTTP 200. Connector.ssmCommandConfig targets ConnectorSsmCommandConfig, a structure whose s3OutputEnabled and cloudWatchOutputEnabled members are BOTH @required (outputS3BucketName / cloudWatchLogGroupName are optional). Recorded behavior: a connector created without an ssmCommandConfig is listed with ssmCommandConfig present and both required flags serialized as false, for every element of the page.
Emulator: both listed connectors (selected by their arn) have no ssmCommandConfig member in the 200 body.
Why: both inner members are @required, so an SDK that deserializes Connector into a non-optional nested type - or a client that reads connector.ssmCommandConfig.s3OutputEnabled without a null guard - breaks, and the effective SSM output configuration of the connector inventory is invisible.
Fix: the shared Connector serializer used by the ListConnectors handler / connector state - persist and serialize a ConnectorSsmCommandConfig defaulted to s3OutputEnabled false and cloudWatchOutputEnabled false when the request omitted one.
Traces: mgn-connector-name-and-settings-refusals#task#5.

Related open issues that do NOT cover these two clusters: 20261209T172621Z-mgn-application-responses-omit-aggregated-status-health-empty.md and 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md describe the same omissions on the single-resource and first-element paths, but their recorded replay keys for the multi-item page are qualified by per-run application/connector ARNs, so neither issue's replay pointer matches these clusters on a re-replay and the replay report reports them as unowned. The requirement here is the per-item serializer behavior on a multi-item page, independent of any particular ARN.

Note on values: the ARNs, application ids, connector ids and names in the recordings are per-run and are not part of the requirement. The requirements are the PRESENCE of applicationAggregatedStatus.healthStatus, of tags as {} when empty, and of ssmCommandConfig with both @required booleans set to false when defaulted - on every element of the list, not only the first.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false).

Cause 1 - fixture mgn-list-applications-archive-filter-and-paging, step task#4, ListApplications, expected 200 / actual 200:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-ba51445d7947340e0"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-ba51445d7947340e0"].tags: missing (expected {}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e0b34444243dffa10"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-e0b34444243dffa10"].tags: missing (expected {}, got None)
  (divergence_key: service=mgn|ListApplications|status=200->200|keys=$.items[arn=...].applicationAggregatedStatus.healthStatus,$.items[arn=...].tags; owned_by: none)

Cause 2 - fixture mgn-connector-name-and-settings-refusals, step task#5, ListConnectors, expected 200 / actual 200:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-3694cc67cc9c75120"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-e6b6c3c345fc0fab0"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  (divergence_key: service=mgn|ListConnectors|status=200->200|keys=$.items[arn=...].ssmCommandConfig; owned_by: none)

Model evidence: Smithy com.amazonaws.mgn#Application.tags -> TagsMap (@length 0..50, @sensitive); com.amazonaws.mgn#ApplicationAggregatedStatus.healthStatus -> ApplicationHealthStatus; com.amazonaws.mgn#ConnectorSsmCommandConfig.s3OutputEnabled and .cloudWatchOutputEnabled -> Boolean, both @required. Status codes and member values above are from the recorded responses.

## Steps to Reproduce
1. git clone the repo and build the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1 (representative): fixture mgn-list-applications-archive-filter-and-paging, step task#4 - create two applications with no tags, then POST /ListApplications so the page carries BOTH of them; each item is missing applicationAggregatedStatus.healthStatus and missing tags (expected {}).
4. Cause 2: fixture mgn-connector-name-and-settings-refusals, step task#5 - create two connectors with {"name":..., "ssmInstanceID":"mi-..."} and NO ssmCommandConfig, then POST /ListConnectors; neither item carries ssmCommandConfig (expected {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}).
5. Re-replay both fixture#step bindings listed in Traces / trace_ids to confirm both causes are closed.
