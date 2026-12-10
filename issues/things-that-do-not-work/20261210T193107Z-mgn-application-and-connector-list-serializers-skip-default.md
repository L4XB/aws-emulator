Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-list-applications-archive-filter-and-paging
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-list-applications-archive-filter-and-paging mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-1b122e15d2889a3c0"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-1b122e15d2889a3c0"].tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-37f8085daf41f4490"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-37f8085daf41f4490"].tags
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-a440c0a59a6021740"].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-ff1f4a8b2eb5e8a50"].ssmCommandConfig
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 62d53b3168d8d8319a3a89d0da6963459c2e61b4

# mgn Application and Connector list serializers skip default-valued members

> _Note: this issue was identified against the code base at commit `62d53b3168d8d8319a3a89d0da6963459c2e61b4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
The mgn list handlers serialize each element of a page through a projection that DROPS any member whose value is a type default or an empty container, instead of always materializing it the way AWS does. Two element shapes are affected on the multi-item paging path (the path whose items the corpus addresses by arn rather than by ordinal): ApplicationsList elements lose applicationAggregatedStatus.healthStatus and the empty tags map, and ConnectorsList elements lose the whole defaulted ssmCommandConfig structure. This is ONE bundle of 2 causes; BOTH must be closed before this issue is submitted.

Cause 1 of 2: ListApplications omits applicationAggregatedStatus.healthStatus and the empty tags map for EVERY element of a multi-item page (fixture mgn-list-applications-archive-filter-and-paging, step task#4).
AWS: Smithy: ListApplications -> POST /ListApplications, code 200, errors [UninitializedAccountException httpError 400]; output ListApplicationsResponse.items -> ApplicationsList, element com.amazonaws.mgn#Application. Application.applicationAggregatedStatus targets com.amazonaws.mgn#ApplicationAggregatedStatus, whose healthStatus member targets ApplicationHealthStatus (values HEALTHY | LAGGING | ERROR) and whose totalSourceServers carries @default 0; Application.tags targets TagsMap (map, @length 0..50, @sensitive). The model does not state the presence rule for an unset health or an empty tag map, so for that: recorded behavior only - the recording shows every listed application that is healthy, has no source servers and was created without tags carrying applicationAggregatedStatus.healthStatus = "HEALTHY" and carrying tags as an empty JSON object {}, for every element of the page and not only the first. Status 200 with no error code, matching the model's http code.
Emulator: the step answers the correct 200, but for each listed application the body carries no applicationAggregatedStatus.healthStatus member and no tags member at all (healthStatus: missing, expected 'HEALTHY'; tags: missing, expected {}). Both applications on the page are affected.
Why: a client that renders application health from the list view shows blank health for its whole inventory rather than HEALTHY, and a client that indexes response.items[i].tags[k] without a null guard - which is safe against AWS, where the map is always present - faults against the emulator. The filter/paging path is the one a console-style enumeration uses, so the loss covers every record returned rather than a single read.
Fix: the shared Application response serializer used by the ListApplications handler, together with the ApplicationAggregatedStatus construction in application state that leaves healthStatus unset - always emit healthStatus, and emit TagsMap as {} when empty instead of omitting the member. The omission must be impossible for ANY element of ANY page, independent of the generated application ids.
Traces: mgn-list-applications-archive-filter-and-paging#task#4.

Cause 2 of 2: ListConnectors omits the defaulted ssmCommandConfig structure for EVERY element of a multi-item page (fixture mgn-connector-name-and-settings-refusals, step task#5).
AWS: Smithy: ListConnectors -> POST /ListConnectors, code 200, errors [UninitializedAccountException httpError 400, ValidationException httpError 400]; output items -> ConnectorsList, element com.amazonaws.mgn#Connector. Connector.ssmCommandConfig targets com.amazonaws.mgn#ConnectorSsmCommandConfig, a structure whose s3OutputEnabled and cloudWatchOutputEnabled members are BOTH @required Boolean (outputS3BucketName and cloudWatchLogGroupName are optional). The model does not state the default applied when a create request omits the structure, so for that value: recorded behavior only - a connector created without an ssmCommandConfig is listed with ssmCommandConfig present and both @required flags serialized as false, for every element of the page. Status 200 with no error code.
Emulator: the step answers the correct 200, but neither listed connector carries an ssmCommandConfig member in the body (ssmCommandConfig: missing, expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}).
Why: both inner members are @required, so an SDK that deserializes Connector into a non-optional nested type, or a client reading connector.ssmCommandConfig.s3OutputEnabled without a null guard, breaks outright; and the effective SSM output configuration of the connector inventory is invisible to any caller that enumerates connectors.
Fix: the shared Connector response serializer used by the ListConnectors handler, and the connector state that does not persist a defaulted config - persist and serialize a ConnectorSsmCommandConfig with s3OutputEnabled false and cloudWatchOutputEnabled false when the create request omitted it, for every element of every page.
Traces: mgn-connector-name-and-settings-refusals#task#5.

Related open issues that do NOT cover these two clusters: 20261210T124145Z-mgn-list-pages-selected-by-arn-still-omit.md, 20261210T050338Z-mgn-arn-matched-list-pages-drop-defaulted-per.md and 20261209T184943Z-mgn-multi-item-list-pages-omit-per-item.md describe the same two omissions, but every one of their recorded replay keys is qualified by a per-run application/connector ARN, and those ARNs are regenerated on each replay, so none of their pointers resolves these clusters - this replay reports both clusters with owned_by: none and stub_path: none. 20261209T172621Z-mgn-application-responses-omit-aggregated-status-health-empty.md and 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md cover only the single-resource and first-element ($.items[0]) paths. A durable fix must make the omission impossible for any element of any page regardless of the generated ids, so that the fix is verifiable without an ARN-qualified key.

Note on values: the ARNs, application ids, connector ids and names in the recordings are per-run and are NOT part of the requirement. The requirements are the PRESENCE of applicationAggregatedStatus.healthStatus, of tags as {} when the resource has no tags, and of ssmCommandConfig with both @required booleans set to false when defaulted - on every element of a list page.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, steps_total=343, steps_passed=165, steps_mismatched=168, score_pct=48.1, divergence_count=40. These are the only two divergence clusters the report returned with owned_by: none and stub_path: none.

Cause 1 - fixture mgn-list-applications-archive-filter-and-paging, step task#4, operation ListApplications, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-37f8085daf41f4490"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-37f8085daf41f4490"].tags: missing (expected {}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-1b122e15d2889a3c0"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-1b122e15d2889a3c0"].tags: missing (expected {}, got None)
  divergence_key: service=mgn|ListApplications|status=200->200|keys=$.items[arn=...].applicationAggregatedStatus.healthStatus,$.items[arn=...].tags
  owned_by: none; stub_path: none. The two app- ids above are per-run fill-ins for the selector, not part of the requirement.

Cause 2 - fixture mgn-connector-name-and-settings-refusals, step task#5, operation ListConnectors, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1:
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-a440c0a59a6021740"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  $.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-ff1f4a8b2eb5e8a50"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  divergence_key: service=mgn|ListConnectors|status=200->200|keys=$.items[arn=...].ssmCommandConfig
  owned_by: none; stub_path: none. The two connector- ids above are per-run fill-ins for the selector.

Both steps returned the HTTP status AWS returns (200) and no error code, so the divergence is purely the omitted response members - there is no status, error-code or error-message difference to reproduce for either cause.

Model evidence (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json): ListApplications http {POST /ListApplications, code 200}, paginated {items}; ListApplicationsResponse.items -> ApplicationsList of com.amazonaws.mgn#Application; Application.applicationAggregatedStatus -> ApplicationAggregatedStatus; ApplicationAggregatedStatus.healthStatus -> ApplicationHealthStatus [HEALTHY, LAGGING, ERROR]; ApplicationAggregatedStatus.totalSourceServers -> PositiveInteger @default 0; Application.tags -> TagsMap (map, @length 0..50, @sensitive). ListConnectors http {POST /ListConnectors, code 200}; items -> ConnectorsList of com.amazonaws.mgn#Connector; Connector.ssmCommandConfig -> ConnectorSsmCommandConfig; ConnectorSsmCommandConfig.s3OutputEnabled @required Boolean and .cloudWatchOutputEnabled @required Boolean.

## Steps to Reproduce
1. git_clone the repository and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it (replay_wire_corpus). Observe both clusters below reported with owned_by: none and stub_path: none.
3. Cause 1 (representative binding, Issue-Trace mgn-list-applications-archive-filter-and-paging / Issue-Step task#4): POST /CreateApplication twice with a name and description and NO tags, then POST /ListApplications with a filter that returns BOTH applications on one page. Each item in the 200 body is missing applicationAggregatedStatus.healthStatus (AWS: "HEALTHY") and missing tags (AWS: {}).
4. Cause 2 (mgn-connector-name-and-settings-refusals#task#5): POST /CreateConnector twice with {"name": <name>, "ssmInstanceID": "mi-..."} and NO ssmCommandConfig, then POST /ListConnectors so both connectors are on one page. Neither item in the 200 body carries ssmCommandConfig (AWS: {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false}).
5. After fixing, re-replay BOTH fixture#step bindings - the representative in Issue-Trace/Issue-Step AND every entry of Issue-Trace-Ids (mgn-connector-name-and-settings-refusals#task#5) - to confirm both causes are closed. Closing only the ListApplications cause leaves the ListConnectors cause live.
