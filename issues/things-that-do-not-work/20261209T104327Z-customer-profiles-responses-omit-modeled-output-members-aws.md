Issue-Source: trace-sweep-divergence
Issue-Trace: cp-get-matches-matching-domain
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cp-get-matches-matching-domain customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds customer-profiles-profile-object-type-get-list-and-delete customer-profiles-object-types-and-recommenders-list-what-the-domain-holds customer-profiles-event-streams-listed-then-removed customer-profiles-get-profile-history-record-of-a-created-profile customer-profiles-profile-history-records-track-create-and-update customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile customer-profiles-calculated-attribute-definitions-listed-then-removed customer-profiles-rule-based-matches-listing
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetDomain|2xx->2xx|$.Matching.AutoMerging
Issue-Key: customer-profiles|PutProfileObjectType|2xx->2xx|$.MaxAvailableProfileObjectCount
Issue-Key: customer-profiles|PutProfileObjectType|2xx->2xx|$.Tags
Issue-Key: customer-profiles|GetProfileObjectType|2xx->2xx|$.MaxAvailableProfileObjectCount
Issue-Key: customer-profiles|GetProfileObjectType|2xx->2xx|$.Tags
Issue-Key: customer-profiles|ListEventStreams|2xx->2xx|$.Items[*].Tags
Issue-Key: customer-profiles|ListProfileHistoryRecords|2xx->2xx|$.ProfileHistoryRecords[*].ProfileObjectUniqueKey
Issue-Key: customer-profiles|BatchGetProfile|2xx->2xx|$.Profiles[*].Attributes
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|GetDomain|2xx->2xx|$.RuleBasedMatching.AttributeTypesSelector.Address
Issue-Key: customer-profiles|GetDomain|2xx->2xx|$.RuleBasedMatching.AttributeTypesSelector.PhoneNumber
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# Customer Profiles responses omit modeled output members AWS always serializes

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomain

## Description
Nine Customer Profiles operations answer with the right status but drop modeled output members that AWS always serializes, including empty collections and default-valued sub-structures. The shared fault is the response-shaping layer: members whose value is empty, false or a default are skipped instead of being emitted, so clients that dereference them get null. 9 causes.

Cause 1 of 9: GetDomain omits Matching.AutoMerging.
AWS: Smithy: GetDomain output member Matching targets MatchingResponse {Enabled, JobSchedule, AutoMerging, ExportingConfig}; AutoMerging is a structure {Enabled (@required boolean), Consolidation, ConflictResolution, MinAllowedConfidenceScoreForMerging}. For a matching-enabled domain with no auto-merging configured, AWS returns the AutoMerging structure present with Enabled false and the optional members null (recorded 200 with $.Matching.AutoMerging = {Enabled: false, Consolidation: null, ConflictResolution: null, MinAllowedConfidenceScoreForMerging: null}).
Emulator: 200, but $.Matching.AutoMerging is absent from the body entirely.
Why: a client that reads Matching.AutoMerging.Enabled to decide whether auto-merge is active dereferences a missing structure and either throws or silently treats auto-merging as unconfigured rather than disabled.
Fix: the GetDomain handler's MatchingResponse projection / its response serializer - AutoMerging must always be emitted for a matching-enabled domain, with Enabled defaulted to false.
Traces: cp-get-matches-matching-domain#task#2.

Cause 2 of 9: PutProfileObjectType omits MaxAvailableProfileObjectCount and Tags.
AWS: Smithy: PutProfileObjectTypeResponse carries MaxAvailableProfileObjectCount (target minSize0, @range min 0) and Tags (TagMap). AWS populates MaxAvailableProfileObjectCount on every response with the object-type's remaining available profile-object capacity (the account/type default when the request sets no MaxProfileObjectCount), and serializes Tags as an empty object {} for an object type created without tags (recorded behavior for the empty-map form).
Emulator: 200, but both members are missing from the body.
Why: a client that reads the returned capacity to decide whether it may ingest more objects, or that merges the returned Tags map, gets null for both and cannot distinguish "no tags" from "field not returned".
Fix: the PutProfileObjectType handler's response construction / the object-type state that must track available object count.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#2.

Cause 3 of 9: PutProfileObjectType omits MaxAvailableProfileObjectCount (second shape of the same response, no Tags asserted).
AWS: as Cause 2 - MaxAvailableProfileObjectCount is part of PutProfileObjectTypeResponse and is always populated.
Emulator: 200 with $.MaxAvailableProfileObjectCount missing.
Why: same as Cause 2 - the remaining-capacity signal is unavailable to the client.
Fix: same component as Cause 2 (PutProfileObjectType response construction).
Traces: customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#3.

Cause 4 of 9: GetProfileObjectType omits MaxAvailableProfileObjectCount and Tags.
AWS: Smithy: GetProfileObjectTypeResponse carries MaxAvailableProfileObjectCount (minSize0) and Tags (TagMap); both are returned for a stored object type, Tags as {} when untagged.
Emulator: 200 with both members missing.
Why: a read-back of an object type does not round-trip the capacity and tag state written by PutProfileObjectType, so get-then-compare flows diverge.
Fix: the GetProfileObjectType handler's response construction, reading the same object-type state as Cause 2.
Traces: customer-profiles-profile-object-type-get-list-and-delete#task#3.

Cause 5 of 9: ListEventStreams omits Tags on each item.
AWS: Smithy: ListEventStreams returns Items of EventStreamSummary, which carries Tags (TagMap). AWS serializes Tags as an empty object {} for an untagged event stream (recorded behavior for the empty-map form).
Emulator: 200, item present, but $.Items[*].Tags missing.
Why: a caller iterating event streams to filter or report by tag sees null and must special-case it; tag-driven listings behave as though the service never returns tags.
Fix: the ListEventStreams item serializer / the event-stream state's tag projection.
Traces: customer-profiles-event-streams-listed-then-removed#task#5.

Cause 6 of 9: ListProfileHistoryRecords omits ProfileObjectUniqueKey on each record.
AWS: Smithy: ProfileHistoryRecord.ProfileObjectUniqueKey (string1To255) is documented as "The unique identifier of the profile object generated by the service"; AWS populates it on every history record (the recording asserts its shape, not a literal value).
Emulator: 200, record present, but $.ProfileHistoryRecords[*].ProfileObjectUniqueKey missing.
Why: the unique key is the only handle that ties a history record back to the profile object it describes, so a client cannot correlate history entries with objects.
Fix: the ListProfileHistoryRecords handler / the profile-history state, which must record and emit the generated profile-object unique key.
Traces: customer-profiles-get-profile-history-record-of-a-created-profile#task#3.

Cause 7 of 9: BatchGetProfile omits Profiles[*].Attributes when a profile has no custom attributes.
AWS: Smithy: BatchGetProfile returns Profiles of Profile, whose Attributes member is an Attributes map. AWS serializes it as an empty object {} for a profile with no custom attributes (recorded behavior for the empty-map form).
Emulator: 200, profile present, but $.Profiles[*].Attributes missing.
Why: a client merging or iterating profile.Attributes must guard against null where AWS guarantees a map, and cannot tell "profile has no attributes" from "attributes not returned".
Fix: the BatchGetProfile response serializer / the profile state's attribute projection - emit an empty map rather than skipping the member.
Traces: customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#5.

Cause 8 of 9: ListCalculatedAttributeDefinitions omits Tags on each item.
AWS: Smithy: ListCalculatedAttributeDefinitionItem carries Tags (TagMap); AWS serializes it as {} for an untagged definition (recorded behavior for the empty-map form). Every other member of the item is returned correctly by the emulator.
Emulator: 200, item present with name/display name/description/timestamps/status, but no Tags member.
Why: same tag-visibility gap as Cause 5, on the calculated-attribute listing.
Fix: the ListCalculatedAttributeDefinitions item serializer.
Traces: customer-profiles-calculated-attribute-definitions-listed-then-removed#task#5.

Cause 9 of 9: GetDomain omits the empty Address and PhoneNumber lists inside RuleBasedMatching.AttributeTypesSelector.
AWS: Smithy: RuleBasedMatchingResponse.AttributeTypesSelector targets AttributeTypesSelector {AttributeMatchingModel (@required), Address, PhoneNumber, EmailAddress}. When the domain's selector configures only one attribute type, AWS still serializes the unused list members as empty arrays [] (recorded: Address: [], PhoneNumber: []).
Emulator: 200, AttributeTypesSelector present, but the unconfigured list members are absent instead of empty arrays.
Why: a client that iterates selector.Address / selector.PhoneNumber to render or re-submit the matching configuration gets null, so a read-modify-write of the domain drops or crashes on those types.
Fix: the GetDomain RuleBasedMatching/AttributeTypesSelector serializer - emit unconfigured attribute-type lists as [].
Traces: customer-profiles-rule-based-matches-listing#task#3.

## Evidence
All nine clusters replayed with the expected HTTP status and diverged only on missing members.
Cause 1 cp-get-matches-matching-domain#task#2 GetDomain: 200/200, $.Matching.AutoMerging expected {ConflictResolution: null, Consolidation: null, Enabled: false, MinAllowedConfidenceScoreForMerging: null}, got None.
Cause 2 customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#2 PutProfileObjectType: 200/200, $.MaxAvailableProfileObjectCount missing (expected the available-count integer, 1000 in the recording), $.Tags missing (expected {}). Also affects customer-profiles-profile-object-type-get-list-and-delete#task#2.
Cause 3 customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#3 PutProfileObjectType: 200/200, $.MaxAvailableProfileObjectCount missing.
Cause 4 customer-profiles-profile-object-type-get-list-and-delete#task#3 GetProfileObjectType: 200/200, $.MaxAvailableProfileObjectCount and $.Tags missing.
Cause 5 customer-profiles-event-streams-listed-then-removed#task#5 ListEventStreams: 200/200, $.Items[0].Tags missing (expected {}).
Cause 6 customer-profiles-get-profile-history-record-of-a-created-profile#task#3 ListProfileHistoryRecords: 200/200, $.ProfileHistoryRecords[0].ProfileObjectUniqueKey missing. Also affects customer-profiles-profile-history-records-track-create-and-update#task#4 and #task#5.
Cause 7 customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile#task#5 BatchGetProfile: 200/200, $.Profiles[0].Attributes missing (expected {}).
Cause 8 customer-profiles-calculated-attribute-definitions-listed-then-removed#task#5 ListCalculatedAttributeDefinitions: 200/200, $.Items[0] expected to include Tags {}, got the item without Tags.
Cause 9 customer-profiles-rule-based-matches-listing#task#3 GetDomain: 200/200, $.RuleBasedMatching.AttributeTypesSelector.Address and .PhoneNumber missing (expected [] each).
Model basis: Smithy MatchingResponse.AutoMerging / AutoMerging.Enabled @required; PutProfileObjectTypeResponse + GetProfileObjectTypeResponse MaxAvailableProfileObjectCount (minSize0) and Tags (TagMap); ProfileHistoryRecord.ProfileObjectUniqueKey (string1To255); ListCalculatedAttributeDefinitionItem.Tags; AttributeTypesSelector.Address/PhoneNumber (AddressList/PhoneNumberList).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateDomain with Matching.Enabled true, then GET /domains/{DomainName}; observe Matching has no AutoMerging member. Fixture cp-get-matches-matching-domain, step task#2.
3. Causes 2-4: PUT /domains/{d}/object-types/{t} then GET the same path; observe neither response carries MaxAvailableProfileObjectCount, and Tags is absent for an untagged type. Fixtures customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#2, customer-profiles-object-types-and-recommenders-list-what-the-domain-holds#task#3, customer-profiles-profile-object-type-get-list-and-delete#task#3.
4. Cause 5: create an event stream without tags and GET /domains/{d}/event-streams; items have no Tags member. Fixture customer-profiles-event-streams-listed-then-removed, step task#5.
5. Cause 6: create a profile, then list its profile history records; records have no ProfileObjectUniqueKey. Fixture customer-profiles-get-profile-history-record-of-a-created-profile, step task#3.
6. Cause 7: BatchGetProfile for a profile with no custom attributes; the profile has no Attributes member. Fixture customer-profiles-merge-profiles-folds-a-duplicate-into-the-main-profile, step task#5.
7. Cause 8: create a calculated attribute definition without tags and list definitions; the item has no Tags member. Fixture customer-profiles-calculated-attribute-definitions-listed-then-removed, step task#5.
8. Cause 9: create a rule-based-matching domain whose AttributeTypesSelector sets only EmailAddress, then GET the domain; Address and PhoneNumber are absent instead of []. Fixture customer-profiles-rule-based-matches-listing, step task#3.
