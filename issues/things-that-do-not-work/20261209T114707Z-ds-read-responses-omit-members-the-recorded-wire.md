Issue-Source: trace-sweep-divergence
Issue-Trace: ds-managed-ad-forwarder-and-computer-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ds-managed-ad-forwarder-and-computer-lifecycle ds-managed-ad-ip-routes-event-topic-and-client-ldaps ds-managed-directory-status-topic-controllers-and-data-access
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Key: ds|DescribeDirectories|2xx->2xx|$.DirectoryDescriptions[*].DnsIpv6Addrs
Issue-Key: ds|DescribeDirectories|2xx->2xx|$.DirectoryDescriptions[*].LaunchTime
Issue-Key: ds|DescribeDirectories|2xx->2xx|$.DirectoryDescriptions[*].RegionsInfo.AdditionalRegions
Issue-Key: ds|DescribeDirectories|2xx->2xx|$.DirectoryDescriptions[*].StageLastUpdatedDateTime
Issue-Key: ds|DescribeConditionalForwarders|2xx->2xx|$.ConditionalForwarders[*].DnsIpv6Addrs
Issue-Key: ds|ListIpRoutes|2xx->2xx|$.IpRoutesInfo[*].AddedDateTime
Issue-Key: ds|RegisterEventTopic|2xx->2xx|$
Issue-Key: ds|DescribeEventTopics|2xx->2xx|$.EventTopics[*].CreatedDateTime
Issue-Key: ds|DescribeEventTopics|2xx->2xx|$.RequestId
Issue-Key: ds|DeregisterEventTopic|2xx->2xx|$
Issue-Key: ds|DescribeCertificate|2xx->2xx|$.Certificate.RegisteredDateTime
Issue-Key: ds|DescribeCertificate|2xx->2xx|$.Certificate.StateReason
Issue-Key: ds|DescribeLDAPSSettings|2xx->2xx|$.LDAPSSettingsInfo[*].LDAPSStatusReason
Issue-Key: ds|DescribeLDAPSSettings|2xx->2xx|$.LDAPSSettingsInfo[*].LastUpdatedDateTime
Issue-Key: ds|DescribeDomainControllers|2xx->2xx|$.DomainControllers[*]
Issue-Commit: 3589fe5ceddecc0a83d4cec8ac4703da89dd53ac

# ds read responses omit members the recorded wire carries, shape timestamps differently and page controllers in the wrong order (10 causes)

> _Note: this issue was identified against the code base at commit `3589fe5ceddecc0a83d4cec8ac4703da89dd53ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
TEN net-new causes, one per divergence cluster reported by the wire replay of trace set simparity-wire-aws-v1 against this checkout. All ten are ds, all ten answer HTTP 200 with the recorded status, and none is marked blocked by an unimplemented operation (stub_path empty) or OWNED by an open issue (owned_by empty). They share one fault family: the ds READ-path projections serve a response envelope that is not the one the recorded ds responses carry — modelled members are dropped, timestamps are serialized in a shape the recording does not use, and one paged listing hands back its members in the wrong order. A fixer must close all TEN before submitting.

Related OPEN issue that does NOT cover any of these (the replay marks none of these ten steps as owned by it): 20261209T043004Z-ds-the-directory-stage-chain-still-settles-only.md. That one is a BEHAVIORAL filing about the directory/trust stage machine being clock-owed (checks dying in a poll sleep); none of its check ids is a wire fixture step and it reports no response-content divergence. The ten causes below are response-content divergences on calls that already answer 200.

Smithy consulted for every cause (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json): service DirectoryService_20150416, protocols [awsJson1_1, rpcv2Cbor], endpointPrefix/sigv4Name 'ds'. No timestamp member in this model carries @timestampFormat, so every ds timestamp takes the awsJson1_1 default, epoch-seconds.

--------------------------------------------------------------------
Cause 1 of 10: DescribeDirectories drops the empty DnsIpv6Addrs and RegionsInfo.AdditionalRegions lists, and shapes LaunchTime / StageLastUpdatedDateTime unlike the recording.
Fixture ds-managed-ad-forwarder-and-computer-lifecycle, step task#7 (cluster also covers ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#7 and ds-managed-directory-status-topic-controllers-and-data-access#task#7).
AWS: Smithy DescribeDirectories -> DescribeDirectoriesResult {DirectoryDescriptions, NextToken}; DirectoryDescription.DnsIpv6Addrs -> list DnsIpv6Addrs, DirectoryDescription.RegionsInfo -> RegionsInfo {PrimaryRegion, AdditionalRegions -> list AdditionalRegions}, LaunchTime -> timestamp LaunchTime, StageLastUpdatedDateTime -> timestamp LastUpdatedDateTime. Neither list is modelled @length(min:1), so an empty list is a legal value and the recorded response carries BOTH members present as empty arrays for an IPv4, single-Region Managed Microsoft AD directory: recorded behavior only for the presence rule (the model states no default), and the recording shows `"DnsIpv6Addrs": []` and `"RegionsInfo": {"PrimaryRegion": ..., "AdditionalRegions": []}`. For the timestamps, awsJson1_1 epoch-seconds is the modelled wire form and the recorded values are shaped-asserted (the value itself is NOT a requirement; no single run's instant is).
Emulator: `$.DirectoryDescriptions[0].DnsIpv6Addrs: missing (expected [], got None)` and `$.DirectoryDescriptions[0].RegionsInfo.AdditionalRegions: missing (expected [], got None)` — both members are absent from the body, not empty. `$.DirectoryDescriptions[0].LaunchTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815589.4282782)` and `$.DirectoryDescriptions[0].StageLastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815595.4282782)` — the emulator emits the raw f64 of SystemTime::now() (seven fractional digits, i.e. sub-millisecond precision), where the recorded wire shape is an epoch-seconds timestamp AWS never resolves finer than milliseconds. Hypothesis: the comparator asserts the recorded timestamp SHAPE and the divergence is precision/format, since the value is not asserted and every shaped timestamp in this corpus (causes 1, 3, 5, 8, 9) diverges identically across unrelated fixtures and operations — which locates it in the one shared renderer, not in any one handler's value.
Why: a client that reads `description['DnsIpv6Addrs']` or `description['RegionsInfo']['AdditionalRegions']` — both always present on AWS — raises a KeyError instead of iterating an empty list, so dual-stack and multi-Region code paths break on a directory that simply has neither; and any client that round-trips or formats the directory's timestamps sees a resolution AWS never emits.
Fix: the DirectoryDescription projection — Directory::to_description / Directory::regions_info in the ds crate's state, which render both lists through state.rs's `optional_list` (that helper collapses an empty Vec to None, so an empty modelled list can never be reported); and the shared timestamp renderer `as_timestamp` for the two timestamp members.
Traces: ds-managed-ad-forwarder-and-computer-lifecycle#task#7 (representative), plus ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#7 and ds-managed-directory-status-topic-controllers-and-data-access#task#7.

--------------------------------------------------------------------
Cause 2 of 10: DescribeConditionalForwarders drops the empty ConditionalForwarders[].DnsIpv6Addrs list.
Fixture ds-managed-ad-forwarder-and-computer-lifecycle, step task#10 (cluster also covers the same fixture's task#12).
AWS: Smithy DescribeConditionalForwarders -> DescribeConditionalForwardersResult {ConditionalForwarders}; ConditionalForwarder {RemoteDomainName, DnsIpAddrs, DnsIpv6Addrs -> list DnsIpv6Addrs, ReplicationScope}. DnsIpv6Addrs has no @length(min:1); the recorded response for an IPv4-only forwarder carries the member present and empty (`"DnsIpv6Addrs": []`) — recorded behavior only.
Emulator: `$.ConditionalForwarders[0].DnsIpv6Addrs: missing (expected [], got None)`.
Why: same class of client break as cause 1 — code that reads the forwarder's IPv6 server list unconditionally (AWS always returns it) fails on a key that is absent rather than empty.
Fix: ConditionalForwarderRecord::to_conditional_forwarder in the ds crate's state, which renders dns_ipv6_addrs through `optional_list`.
Traces: ds-managed-ad-forwarder-and-computer-lifecycle#task#10 (representative) and #task#12.

--------------------------------------------------------------------
Cause 3 of 10: ListIpRoutes shapes IpRoutesInfo[].AddedDateTime unlike the recording.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#9.
AWS: Smithy ListIpRoutes -> ListIpRoutesResult {IpRoutesInfo, NextToken}; IpRouteInfo.AddedDateTime -> timestamp AddedDateTime ('The date and time the address block was added to the directory'), no @timestampFormat, so awsJson1_1 epoch-seconds. The recorded value is shape-asserted only; the instant itself is not a requirement.
Emulator: `$.IpRoutesInfo[0].AddedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815546.359408)` — the same sub-millisecond f64 form as cause 1.
Why: the added-at instant a client stores or displays for a route is serialized in a form AWS does not produce, so wire-level comparisons and strict decoders disagree with the real service.
Fix: the shared timestamp renderer `as_timestamp` the IpRouteRecord projection calls (ds crate state), not ListIpRoutes' paging.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#9.

--------------------------------------------------------------------
Cause 4 of 10: RegisterEventTopic answers an EMPTY JSON body where the recorded response carries a top-level RequestId.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#12 (cluster also covers ds-managed-directory-status-topic-controllers-and-data-access#task#9).
AWS: Smithy RegisterEventTopic input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$, TopicName @required @length 1..256 @pattern ^[a-zA-Z0-9_-]+$} / output RegisterEventTopicResult {} — the MODEL declares no output member. Recorded behavior only for the member that is actually on the wire: the recorded 200 body is `{"RequestId": <id>}`, i.e. ds puts the call's request id in the response body itself (the same correlation handle this service already appends to every refusal). The id value is per-run and is NOT a requirement; its PRESENCE and member name are.
Emulator: `$: empty_body (expected {'RequestId': '<shaped-not-asserted>'}, got {})`.
Why: a client that logs or correlates the body's RequestId for a topic registration — the only handle ds gives it to reconcile with CloudTrail — finds nothing there, so the audit trail it builds against real ds silently loses its key on the emulator.
Fix: the ds success-response envelope: RegisterEventTopic's handler/serializer must report the minted request id (the ds crate already mints one per call for its refusal path) rather than returning the modelled-empty output as `{}`.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#12 (representative) and ds-managed-directory-status-topic-controllers-and-data-access#task#9.

--------------------------------------------------------------------
Cause 5 of 10: DescribeEventTopics omits the top-level RequestId and shapes EventTopics[].CreatedDateTime unlike the recording.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#13 (cluster also covers ds-managed-directory-status-topic-controllers-and-data-access#task#10).
AWS: Smithy DescribeEventTopics -> DescribeEventTopicsResult {EventTopics}; EventTopic {DirectoryId, TopicName, TopicArn, CreatedDateTime -> timestamp CreatedDateTime, Status}. The model declares no RequestId member; recorded behavior only — the recorded 200 body carries a top-level `RequestId` beside `EventTopics`. CreatedDateTime is awsJson1_1 epoch-seconds, shape-asserted.
Emulator: `$.RequestId: missing (expected '<shaped-not-asserted>', got None)` and `$.EventTopics[0].CreatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815566.4080975)`.
Why: as in cause 4 the body-level correlation handle is gone, and the association instant is in a form AWS does not emit.
Fix: the ds success-response envelope (the RequestId member on this operation's output projection) plus the shared `as_timestamp` renderer used by EventTopicRegistration::to_event_topic.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#13 (representative) and ds-managed-directory-status-topic-controllers-and-data-access#task#10.

--------------------------------------------------------------------
Cause 6 of 10: DeregisterEventTopic answers an EMPTY JSON body where the recorded response carries a top-level RequestId.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#14 (cluster also covers ds-managed-directory-status-topic-controllers-and-data-access#task#11).
AWS: Smithy DeregisterEventTopic input {DirectoryId @required, TopicName @required @length 1..256 @pattern ^[a-zA-Z0-9_-]+$} / output DeregisterEventTopicResult {} — again modelled empty, while the recorded 200 body is `{"RequestId": <id>}` (recorded behavior only; the id value is per-run and not a requirement).
Emulator: `$: empty_body (expected {'RequestId': '<shaped-not-asserted>'}, got {})`.
Why: same as cause 4 — the deregistration cannot be correlated from its own response.
Fix: the ds success-response envelope for DeregisterEventTopic.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#14 (representative) and ds-managed-directory-status-topic-controllers-and-data-access#task#11.

--------------------------------------------------------------------
Cause 7 of 10: DescribeEventTopics omits the top-level RequestId on the responses that carry no timestamp of their own.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#15 (cluster also covers ds-managed-directory-status-topic-controllers-and-data-access#task#8 and #task#12).
AWS: as cause 5 — recorded behavior only: the 200 body carries a top-level `RequestId` beside `EventTopics` (including when EventTopics is the post-deregistration/pre-registration listing).
Emulator: `$.RequestId: missing (expected '<shaped-not-asserted>', got None)` — reported as its own cluster because the omission is the only divergence on these steps, so it must be closed for the listing shape generally and not just for the timestamp-carrying case.
Why: every DescribeEventTopics answer a client correlates loses its handle, whatever the listing holds.
Fix: the ds success-response envelope for DescribeEventTopics (one place, shared with cause 5).
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#15 (representative), ds-managed-directory-status-topic-controllers-and-data-access#task#8 and #task#12.

--------------------------------------------------------------------
Cause 8 of 10: DescribeCertificate omits Certificate.StateReason for a certificate that reached its state on the clock, and shapes RegisteredDateTime unlike the recording.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#17.
AWS: Smithy DescribeCertificate input {DirectoryId @required, CertificateId @required @pattern ^c-[0-9a-f]{10}$} / output {Certificate}; Certificate {CertificateId, State -> enum CertificateState, StateReason -> string CertificateStateReason ('Describes a state change for the certificate'), CommonName, RegisteredDateTime -> timestamp, ExpiryDateTime -> timestamp, Type, ClientCertAuthSettings}. The recorded response for a successfully registered certificate reports StateReason with the fixed sentence 'Certificate registered successfully.' — all fixed text, no variable part — beside the settled State. Recorded behavior only for the wording; the model states the member's purpose.
Emulator: `$.Certificate.StateReason: missing (expected 'Certificate registered successfully.', got None)` and `$.Certificate.RegisteredDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815566.4326375)`. The ds crate's CertificateRecord keeps state_reason as an Option that is documented 'absent while nothing has changed the state but the clock', so the normal registration path never words the reason at all.
Why: a client that explains a certificate's state to an operator — or that distinguishes a clean registration from a failed one by reading StateReason, which AWS always words — gets nothing to show and cannot tell the two apart; and the registered-at instant is in a form AWS does not emit.
Fix: the certificate state machine's transition into the registered state must record the reason sentence, and CertificateRecord::to_certificate must report it (ds crate state); the timestamp belongs to the shared `as_timestamp` renderer.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#17.

--------------------------------------------------------------------
Cause 9 of 10: DescribeLDAPSSettings omits LDAPSSettingsInfo[].LDAPSStatusReason once LDAPS is enabled, and shapes LastUpdatedDateTime unlike the recording.
Fixture ds-managed-ad-ip-routes-event-topic-and-client-ldaps, step task#19 (cluster also covers the same fixture's task#21).
AWS: Smithy DescribeLDAPSSettings input {DirectoryId @required, Type -> enum LDAPSType, NextToken, Limit @range 1..50} / output {LDAPSSettingsInfo, NextToken}; LDAPSSettingInfo {LDAPSStatus -> enum LDAPSStatus, LDAPSStatusReason -> string LDAPSStatusReason ('Describes a state change for LDAPS'), LastUpdatedDateTime -> timestamp}. The recorded response for an enabled setting reports LDAPSStatusReason with the fixed sentence 'LDAPS is enabled successfully.' — all fixed text, no variable part. Recorded behavior only for the wording; the model states the member's purpose. LastUpdatedDateTime is awsJson1_1 epoch-seconds, shape-asserted.
Emulator: `$.LDAPSSettingsInfo[0].LDAPSStatusReason: missing (expected 'LDAPS is enabled successfully.', got None)` and `$.LDAPSSettingsInfo[0].LastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815576.4587643)`. LdapsSetting::to_info copies an Option status_reason that the enable path leaves unset.
Why: a client polling LDAPS activation reads only the enum and never the sentence AWS always supplies, so it cannot report WHY the setting is in its state (and cannot distinguish a clean enable from a state change it should surface); the last-updated instant is also in a form AWS does not emit.
Fix: the LDAPS enable/disable transition in the ds crate's state must record the status-reason sentence and LdapsSetting::to_info must report it; the timestamp belongs to the shared `as_timestamp` renderer.
Traces: ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#19 (representative) and #task#21.

--------------------------------------------------------------------
Cause 10 of 10: DescribeDomainControllers pages the directory's controllers in the opposite order to the recorded response.
Fixture ds-managed-directory-status-topic-controllers-and-data-access, step task#13.
AWS: Smithy DescribeDomainControllers input {DirectoryId @required, DomainControllerIds, NextToken, Limit @range 0..} / output {DomainControllers, NextToken}, paginated on DomainControllers; DomainController {DirectoryId, DomainControllerId @pattern ^dc-[0-9a-f]{10}$, DnsIpAddr, DnsIpv6Addr, VpcId, SubnetId, AvailabilityZone, Status, StatusReason, LaunchTime, StatusLastUpdatedDateTime}. Recorded behavior only for the ORDER: the recorded page lists the controller in the directory's second-zone subnet first (AvailabilityZone 'us-west-2b', the subnet whose id ends 08e) and the first-zone one second ('us-west-2a', subnet ending 08c); the ids, addresses, zone names, subnet ids and instants of any one run are not requirements — the requirement is that the two elements come back in the recorded relative order and that each element's subnet/zone/address stay together, which they do.
Emulator: the comparator reports `$.DomainControllers[0]: missing` / `$.DomainControllers[1]: missing` / `$.DomainControllers[0]: extra`, i.e. the two elements are present but TRANSPOSED — the emulator serves the us-west-2a/08c controller at index 0 and the us-west-2b/08e one at index 1, each with its own subnet, zone and DNS address correctly paired. DescribeDomainControllers pages over Directory::domain_controllers_in_placement_order(), sorted by the record's own placement rank `seq`, which is the order the create resolved the request's subnets in.
Why: a client that reads DomainControllers[0] as 'the directory's first/primary controller' — or that diffs the listing against a stored snapshot, or pages with Limit=1 — is handed a different controller than real ds hands it, so per-index assertions and single-item pages address the wrong server.
Fix: the placement rank DescribeDomainControllers pages over (the `seq` assigned when CreateMicrosoftAD places controllers, read back by Directory::domain_controllers_in_placement_order in the ds crate's state), so the listing's order matches the order ds reports its controllers in.
Traces: ds-managed-directory-status-topic-controllers-and-data-access#task#13.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against this checkout (emulator_up true; '/__admin/health answered 200 and the :34105 data listener accepts'; bootstrap_signal false): fixtures_replayed 21, steps_total 176, steps_passed 151, steps_mismatched 25, steps_errored 0, steps_blocked 0, score 85.8%, divergence_count 10. All 10 divergence clusters are service 'ds', verdict 'mismatch', expected and actual status both 200, every one with stub_path '' and owned_by [] — none blocked by an unimplemented operation and none owned by an open issue.

Cluster-by-cluster, expected (recorded AWS response) vs actual (emulator):

1. DescribeDirectories — ds-managed-ad-forwarder-and-computer-lifecycle#task#7 (+ ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#7, ds-managed-directory-status-topic-controllers-and-data-access#task#7)
   $.DirectoryDescriptions[0].DnsIpv6Addrs: missing (expected [], got None)
   $.DirectoryDescriptions[0].RegionsInfo.AdditionalRegions: missing (expected [], got None)
   $.DirectoryDescriptions[0].LaunchTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815589.4282782)
   $.DirectoryDescriptions[0].StageLastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815595.4282782)

2. DescribeConditionalForwarders — ds-managed-ad-forwarder-and-computer-lifecycle#task#10 (+ #task#12)
   $.ConditionalForwarders[0].DnsIpv6Addrs: missing (expected [], got None)

3. ListIpRoutes — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#9
   $.IpRoutesInfo[0].AddedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815546.359408)

4. RegisterEventTopic — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#12 (+ ds-managed-directory-status-topic-controllers-and-data-access#task#9)
   $: empty_body (expected {'RequestId': '<shaped-not-asserted>'}, got {})

5. DescribeEventTopics — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#13 (+ ds-managed-directory-status-topic-controllers-and-data-access#task#10)
   $.EventTopics[0].CreatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815566.4080975)
   $.RequestId: missing (expected '<shaped-not-asserted>', got None)

6. DeregisterEventTopic — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#14 (+ ds-managed-directory-status-topic-controllers-and-data-access#task#11)
   $: empty_body (expected {'RequestId': '<shaped-not-asserted>'}, got {})

7. DescribeEventTopics — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#15 (+ ds-managed-directory-status-topic-controllers-and-data-access#task#8, #task#12)
   $.RequestId: missing (expected '<shaped-not-asserted>', got None)

8. DescribeCertificate — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#17
   $.Certificate.StateReason: missing (expected 'Certificate registered successfully.', got None)
   $.Certificate.RegisteredDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815566.4326375)

9. DescribeLDAPSSettings — ds-managed-ad-ip-routes-event-topic-and-client-ldaps#task#19 (+ #task#21)
   $.LDAPSSettingsInfo[0].LDAPSStatusReason: missing (expected 'LDAPS is enabled successfully.', got None)
   $.LDAPSSettingsInfo[0].LastUpdatedDateTime: value_mismatch (expected '<shaped-not-asserted>', got 1796815576.4587643)

10. DescribeDomainControllers — ds-managed-directory-status-topic-controllers-and-data-access#task#13
    expected DomainControllers[0] = {AvailabilityZone 'us-west-2b', SubnetId <...08e>, DirectoryId <d-...>, DomainControllerId/DnsIpAddr/LaunchTime/StatusLastUpdatedDateTime shaped-not-asserted, Status 'Active', VpcId <vpc-...>}; DomainControllers[1] = the same structure with AvailabilityZone 'us-west-2a', SubnetId <...08c>.
    actual   DomainControllers[0] = AvailabilityZone 'us-west-2a', SubnetId <...08c>; DomainControllers[1] = AvailabilityZone 'us-west-2b', SubnetId <...08e> — the two elements transposed, each internally consistent (reported by the comparator as DomainControllers[0]/[1] missing plus DomainControllers[0] extra).

Where the behavior lives in this checkout (citations, not patches): state.rs:3641 `fn optional_list(values: &[String]) -> Option<Vec<String>>` returns None for an empty slice and is what renders DirectoryDescription.DnsIpv6Addrs, RegionsInfo.AdditionalRegions (state.rs:3150 `fn regions_info`) and ConditionalForwarder.DnsIpv6Addrs (state.rs:1844 `to_conditional_forwarder`), so an empty modelled list is always dropped from the body; state.rs:4646 `pub fn as_timestamp(at: SystemTime) -> DateTime` builds every ds timestamp with `DateTime::from_secs_f64(since_epoch.as_secs_f64())`, carrying the full sub-millisecond f64 of the wall clock; state.rs:1461/1492 keep CertificateRecord.state_reason an Option documented 'absent while nothing has changed the state but the clock' and copy it straight into Certificate.StateReason; state.rs:1409 LdapsSetting::to_info copies the same kind of unset Option into LDAPSStatusReason; state.rs:2789 `domain_controllers_in_placement_order` sorts by the record's `seq`, and ops/describe_domain_controllers.rs:265-284 pages that order.

Not filed as emulator defects and excluded from the ten causes: no step errored, none was blocked, none failed on a runner tool, TLS or name resolution, and no cause above rests on a per-run value — the request ids, generated d-/dc-/c- ids, subnet and VPC ids, DNS addresses and clock instants quoted here are the recording's fillers, not requirements.

## Steps to Reproduce
1. Clone this branch and boot the emulator built from it (health: GET /__admin/health -> 200).
2. Replay wire trace set simparity-wire-aws-v1. It reports 10 ds divergence clusters, all status 200->200, listed verbatim in the Evidence above.
3. Reproduce cause by cause with a botocore 'ds' client against the emulator:
   a. Create a Managed Microsoft AD in a VPC with one subnet in each of two Availability Zones, let it settle, then call describe_directories(DirectoryIds=[id]). Inspect the RAW JSON body (not the SDK-parsed dict): 'DnsIpv6Addrs' and 'RegionsInfo.AdditionalRegions' are ABSENT where AWS sends them present-and-empty, and 'LaunchTime'/'StageLastUpdatedDateTime' are epoch-seconds numbers carrying seven fractional digits.
   b. create_conditional_forwarder(DirectoryId=..., RemoteDomainName=..., DnsIpAddrs=[<ipv4>]) then describe_conditional_forwarders(...): 'DnsIpv6Addrs' is absent instead of [].
   c. add_ip_routes(...) then list_ip_routes(DirectoryId=...): 'AddedDateTime' has the same sub-millisecond form.
   d. register_event_topic(DirectoryId=..., TopicName=...): the 200 body is '{}' instead of '{"RequestId": "<id>"}'.
   e. describe_event_topics(DirectoryId=...): the body has no top-level 'RequestId', and 'EventTopics[0].CreatedDateTime' has the sub-millisecond form. Repeat on a listing with no topics registered for the id (cause 7): 'RequestId' is still absent.
   f. deregister_event_topic(DirectoryId=..., TopicName=...): the 200 body is '{}' instead of '{"RequestId": "<id>"}'.
   g. register_certificate(DirectoryId=..., CertificateData=<PEM>), let the registration settle, then describe_certificate(DirectoryId=..., CertificateId=...): 'Certificate.StateReason' is absent where AWS reports the fixed sentence 'Certificate registered successfully.'; 'RegisteredDateTime' has the sub-millisecond form.
   h. enable_ldaps(DirectoryId=..., Type='Client'), let it settle, then describe_ldaps_settings(DirectoryId=...): 'LDAPSSettingsInfo[0].LDAPSStatusReason' is absent where AWS reports the fixed sentence 'LDAPS is enabled successfully.'; 'LastUpdatedDateTime' has the sub-millisecond form.
   i. describe_domain_controllers(DirectoryId=...): the two controllers come back in the opposite order to the recording — index 0 is the controller in the first-listed subnet/zone, index 1 the second — each element otherwise internally consistent. Confirm with Limit=1 that the first page addresses the other controller than ds's first page does.
4. Fix all ten causes: report empty modelled lists as empty rather than dropping them (do not route them through the empty-collapsing list helper), serialize ds timestamps in the epoch-seconds form AWS emits, put the call's minted RequestId in the success body of RegisterEventTopic / DeregisterEventTopic / DescribeEventTopics, word StateReason and LDAPSStatusReason on the clock-driven registered/enabled transitions, and make the domain-controller listing order match the recorded one.
5. Re-replay simparity-wire-aws-v1 and confirm all ten clusters pass: fixtures ds-managed-ad-forwarder-and-computer-lifecycle (task#7, task#10, task#12), ds-managed-ad-ip-routes-event-topic-and-client-ldaps (task#7, task#9, task#12, task#13, task#14, task#15, task#17, task#19, task#21) and ds-managed-directory-status-topic-controllers-and-data-access (task#7, task#8, task#9, task#10, task#11, task#12, task#13).
