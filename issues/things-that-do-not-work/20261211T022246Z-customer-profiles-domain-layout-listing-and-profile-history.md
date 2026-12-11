Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-domain-layout-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-domain-layout-lifecycle domain-layout-create-read-list-delete customer-profiles-get-profile-history-record-of-a-created-profile customer-profiles-profile-history-records-track-create-and-update
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListDomainLayouts|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|GetProfileHistoryRecord|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: eb5811af5e1ecd02f1027d800202bf487c34d355

# Customer Profiles domain-layout listing and profile-history-record not-found diverge (2 causes)

> _Note: this issue was identified against the code base at commit `eb5811af5e1ecd02f1027d800202bf487c34d355`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDomainLayouts

## Description
Two net-new Customer Profiles read divergences, both of which answer the right HTTP status and so are silent to a client that only checks status codes: a domain layout that has already been deleted is still listed, and GetProfileHistoryRecord's 404 carries the emulator's own sentence instead of AWS's. The shared fault is that a per-resource read path does not reproduce AWS's observable result — one in what the store still contains, one in the refusal sentence the handler builds. Neither is carried by any open issue (the replay report attributes no owner to either cluster). 2 causes.

Cause 1 of 2: ListDomainLayouts still reports a layout after the layout has been deleted.
AWS: Smithy: ListDomainLayouts (GET /domains/{DomainName}/layouts) returns ListDomainLayoutsResponse.Items (LayoutList) + NextToken; DeleteDomainLayout (DELETE /domains/{DomainName}/layouts/{LayoutDefinitionName}) returns a @required Message 'A message that indicates the delete request is done.' Recorded behavior: in the layout lifecycle recording, the listing taken AFTER the layout is deleted answers 200 with NO Items entry at all — the deleted layout is gone from the domain's layout collection, so a layout is listed if and only if it still exists.
Emulator: the same listing answers 200 but still contains the full layout record (LayoutDefinitionName/Description/DisplayName/IsDefault/LayoutType/Tags/CreatedAt/LastUpdatedAt), i.e. the record is never removed from the domain's layout store. The delete that should have removed it is answered by the unimplemented DeleteDomainLayout scaffold (501 NotImplemented), so nothing ever mutates the collection ListDomainLayouts walks.
Why: a client that deletes a layout and then lists (the only way the API exposes that a delete took effect — DeleteDomainLayout's whole payload is a Message) is told the layout is still there forever. Lifecycle drivers loop or fail, re-creating by name hits a name that is reported taken, and a console-style listing shows a resource the account no longer has.
Fix: the DeleteDomainLayout handler (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/delete_domain_layout.rs is still the scaffold stub) must remove the named layout from the domain's domain_layouts store (404 ResourceNotFoundException when it is absent) and return the acknowledgement Message; the ListDomainLayouts handler, which reads domain.domain_layouts directly, then reports only extant layouts. Note this cluster is distinct from the auto-filed 'implement the stub' work item: the requirement being asserted here is the post-delete listing result, which must be re-replayed once the delete mutates state.
Traces: customer-profiles-domain-layout-lifecycle#task#8, domain-layout-create-read-list-delete#task#8.

Cause 2 of 2: GetProfileHistoryRecord's not-found Message is emulator-authored, not AWS's sentence.
AWS: Smithy: GetProfileHistoryRecord (GET /domains/{DomainName}/profiles/{ProfileId}/history-records/{Id}) models ResourceNotFoundException (httpError 404) carrying a Message member. Recorded behavior: for a history-record id that is not stored under the profile, AWS answers 404 whose Message is the fixed text 'The profile history record not found for profileId: ' <ProfileId> ' and profileHistoryRecordId: ' <Id> — fixed parts 'The profile history record not found for profileId: ' and ' and profileHistoryRecordId: ', variable parts the ProfileId and Id taken verbatim from the request URI, in that order (profile first, record second).
Emulator: 404 with the right error type but its own sentence 'ProfileHistoryRecord with Id <Id> not found for profile <ProfileId>' — different fixed text, the shape name used as a noun, and the two variable parts in the opposite order.
Why: the status and x-amzn-errortype are correct, so the divergence is invisible until a client matches or parses the message — error-classifying wrappers, log assertions and anything extracting the profile id from the sentence do not recognise the refusal, and the text differs from the sibling history-record operations' wording.
Fix: the GetProfileHistoryRecord handler's record-lookup-miss branch, where the ResourceNotFoundException message is constructed — emit AWS's fixed text with ProfileId and Id interpolated from the request in AWS's order. The adjacent open issue 'Customer Profiles handlers return their own prose instead of AWS response messages' (20261209T104327Z-customer-profiles-handlers-return-their-own-prose-instead.md) covers DeleteDomain/DeleteProfileObjectType/MergeProfiles/CreateRecommenderSchema/ListRecommenderSchemas only and does NOT carry this operation.
Traces: customer-profiles-get-profile-history-record-of-a-created-profile#task#5, customer-profiles-profile-history-records-track-create-and-update#task#7.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (score 73.4%, 32 divergence clusters; these are the only two with no owning issue and no blocking stub path).

Cause 1 — fixture customer-profiles-domain-layout-lifecycle, step task#8, ListDomainLayouts: status expected 200, got 200; '$.Items[0]: extra (expected None, got {LayoutDefinitionName: <layout name>, Description: <description from the create>, DisplayName: <display name>, IsDefault: false, LayoutType: PROFILE_EXPLORER, Tags: {}, CreatedAt: <epoch>, LastUpdatedAt: <epoch>})'. The recorded response has no Items member; the emulator's has the deleted layout. Same cluster: domain-layout-create-read-list-delete#task#8. Divergence key service=customer-profiles|ListDomainLayouts|status=200->200|keys=$.Items[0]. Model basis: ListDomainLayoutsResponse.Items (LayoutList), DeleteDomainLayoutResponse @required Message.

Cause 2 — fixture customer-profiles-get-profile-history-record-of-a-created-profile, step task#5, GetProfileHistoryRecord: status expected 404, got 404; '$.Message: value_mismatch (expected "The profile history record not found for profileId: <profileId> and profileHistoryRecordId: <recordId>", got "ProfileHistoryRecord with Id <recordId> not found for profile <profileId>")'. Same cluster: customer-profiles-profile-history-records-track-create-and-update#task#7. Divergence key service=customer-profiles|GetProfileHistoryRecord|status=404->404|keys=$.Message. Model basis: GetProfileHistoryRecord errors include ResourceNotFoundException (httpError 404) with a Message member; ProfileId and Id are @required httpLabel members (pattern ^[a-f0-9]{32}$).

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay the wire corpus (replay_wire_corpus) for trace set simparity-wire-aws-v1.
2. Cause 1: CreateDomain, then CreateDomainLayout for that domain, then DELETE /domains/{DomainName}/layouts/{LayoutDefinitionName}, then GET /domains/{DomainName}/layouts. The 200 body still contains the deleted layout in Items instead of returning no Items. Fixture customer-profiles-domain-layout-lifecycle, step task#8 (also domain-layout-create-read-list-delete, step task#8).
3. Cause 2: create a profile and ingest an object so a history record exists, then GET /domains/{DomainName}/profiles/{ProfileId}/history-records/{Id} with an Id that is not a stored record for that profile. The 404 Message is 'ProfileHistoryRecord with Id <Id> not found for profile <ProfileId>' instead of 'The profile history record not found for profileId: <ProfileId> and profileHistoryRecordId: <Id>'. Fixture customer-profiles-get-profile-history-record-of-a-created-profile, step task#5 (also customer-profiles-profile-history-records-track-create-and-update, step task#7).
