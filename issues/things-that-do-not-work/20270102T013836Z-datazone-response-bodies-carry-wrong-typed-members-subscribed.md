Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-approved-subscription-cancel
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked datazone-asset-filter-update-and-list datazone-custom-asset-type-revisions-read-back datazone-domain-tags-added-overwritten-and-removed datazone-form-type-create-read-delete datazone-glossary-term-create-and-glossary-delete datazone-iam-role-user-profile-register-and-get datazone-lineage-event-read-and-delete datazone-search-types-managed-catalog-in-new-domain
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateSubscriptionRequest|2xx->2xx|$.subscribedListings[*].item.assetListing.forms
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|CreateDomain|2xx->2xx|$.portalUrl
Issue-Key: datazone|GetDomain|2xx->2xx|$.portalUrl
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 1dd0424b040370acb01f7ae7f3639e24d14389c1

# datazone response bodies carry wrong-typed members: subscribed-listing forms as a JSON object and domain portalUrl as an emulator URL

> _Note: this issue was identified against the code base at commit `1dd0424b040370acb01f7ae7f3639e24d14389c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSubscriptionRequest

## Description
Five net-new wire divergences in the datazone emulator, all of them an output member serialized with the wrong TYPE or the wrong FORM. This issue bundles 5 causes; each must be closed before submitting.

Cause 1 of 5: CreateSubscriptionRequest serializes subscribedListings[].item.assetListing.forms as a JSON object.
AWS: Smithy: SubscribedAssetListing.forms targets com.amazonaws.datazone#Forms, which is a STRING shape ("The forms attached to the published asset for which the subscription grant is created"). On the wire AWS therefore emits forms as a JSON STRING whose contents are the serialized form payload, never a JSON object. The recorded response shape-asserts the member as a string.
Emulator: returns 201 (status matches) but emits forms as a nested JSON OBJECT keyed by form-type name, e.g. {"<FormTypeName>":{"name":"<asset name>"}} — an object where a string is modeled. The key and the inner values are per-run generated names and are NOT the requirement; the TYPE is.
Why: a typed AWS SDK deserializes SubscribedAssetListing.forms into a string field, so an object there is a deserialization failure — the whole CreateSubscriptionRequest response is rejected by the client, not just the member. A client that parses the forms payload itself (JSON-decoding the string) also breaks.
Fix: the subscribed-listing projection shared by the subscription operations in service-com-amazonaws-datazone-datazone — the serializer/projection that builds SubscribedAssetListing must render forms as a string (the serialized form document), not as a structured map.
Traces: datazone-approved-subscription-cancel#task#11 (representative), datazone-subscription-approved-then-revoked#task#10.

Cause 2 of 5: CancelSubscription serializes subscribedListing.item.assetListing.forms as a JSON object.
AWS: same model basis — Smithy: CancelSubscriptionOutput.subscribedListing -> SubscribedListing -> item -> SubscribedListingItem.assetListing -> SubscribedAssetListing.forms, target Forms (string). HTTP 200.
Emulator: 200 with $.subscribedListing.item.assetListing.forms emitted as a JSON object ({"<FormTypeName>":{"name":"<asset name>"}}) instead of a string.
Why: same as Cause 1 — the cancel response cannot be deserialized by a typed client, so a subscription-cancel workflow fails at the point it is confirming the cancel.
Fix: same projection as Cause 1; the cancel handler's output serialization reuses it.
Traces: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16.

Cause 3 of 5: GetSubscription serializes subscribedListing.item.assetListing.forms as a JSON object.
AWS: Smithy: GetSubscriptionOutput.subscribedListing -> ... -> SubscribedAssetListing.forms, target Forms (string). HTTP 200.
Emulator: 200 with the same object-valued forms member.
Why: every read-back of a subscription is undeserializable for a typed client, so polling a subscription's state is impossible even though the status values themselves are right.
Fix: same projection as Cause 1.
Traces: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#12.

Cause 4 of 5: CreateDomain returns a portalUrl that is not a DataZone data-portal URL.
AWS: Smithy: CreateDomainOutput.portalUrl targets String, documented as "The URL of the data portal for this Amazon DataZone domain" — a per-domain data-portal endpoint derived from the domain id. The recorded response asserts the member's shape as such a URL; the recording's own host is not the requirement.
Emulator: 201 with portalUrl pointing at the emulator's internal portal path under an ephemeral loopback listener, of the form https://<host>:<ephemeral-port>/_aws/datazone-portal/<domainId>. Recorded example: https://127.0.0.1:34523/_aws/datazone-portal/dzd_0mydqfpzn00001 — the host, the port and the domain id in it are per-run values; what diverges is the URL's FORM (an emulator-internal `/_aws/...` path) rather than a domain data-portal URL keyed by the domain id.
Why: a client that hands portalUrl to a user or asserts on its form gets an emulator-internal address, and anything that derives the domain's portal host from it derives the wrong thing.
Fix: the CreateDomain handler's output construction / the shared domain projection in service-com-amazonaws-datazone-datazone that mints portalUrl.
Traces: datazone-asset-filter-update-and-list#setup#2 plus 8 further setup steps in the same cluster (datazone-custom-asset-type-revisions-read-back#setup#2, datazone-domain-tags-added-overwritten-and-removed#setup#2, datazone-form-type-create-read-delete#setup#2, datazone-glossary-term-create-and-glossary-delete#setup#2, datazone-iam-role-user-profile-register-and-get#setup#3, datazone-lineage-event-read-and-delete#setup#2, datazone-search-types-managed-catalog-in-new-domain#setup#2, datazone-subscription-approved-then-revoked#setup#2).

Cause 5 of 5: GetDomain returns the same non-portal portalUrl.
AWS: Smithy: GetDomainOutput.portalUrl, target String, "The URL of the data portal for this Amazon DataZone domain". HTTP 200.
Emulator: 200 with the same https://<host>:<ephemeral-port>/_aws/datazone-portal/<domainId> form (recorded example https://127.0.0.1:45207/_aws/datazone-portal/dzd_0mydquth800001).
Why: reading a domain back reports an emulator-internal portal address, so the create and the read agree with each other but neither agrees with AWS.
Fix: same domain projection as Cause 4 — the create and the read must both be fixed by it.
Traces: datazone-domain-tags-added-overwritten-and-removed#task#10.

Note: the open issue 20261229T171946Z-datazone-acceptsubscriptionrequest-refuses-the-approval-with-400-instead.md owns the AcceptSubscriptionRequest 400 on the same fixtures; it does not cover the forms typing above, which reproduces on the create, the get and the cancel independently.

## Evidence
Replay of trace set simparity-wire-aws-v1 (50 fixtures, 818 steps, 718 passed, score 87.8%).

Cause 1 — fixture datazone-approved-subscription-cancel step task#11, CreateSubscriptionRequest: expected 201, got 201; $.subscribedListings[0].item.assetListing.forms: value_mismatch (expected a string per the shape assertion, got '{"DZ_Internal_Basic_Form":{"name":"sim2real-probe-dzsub-asset-1d835973"}}'). Cluster also covers datazone-subscription-approved-then-revoked#task#10.

Cause 2 — datazone-approved-subscription-cancel#task#13, CancelSubscription: expected 200, got 200; $.subscribedListing.item.assetListing.forms: value_mismatch (got the same JSON object). Also datazone-approved-subscription-cancel#task#16.

Cause 3 — datazone-approved-subscription-cancel#task#14, GetSubscription: expected 200, got 200; $.subscribedListing.item.assetListing.forms: value_mismatch (same object). Also datazone-subscription-approved-then-revoked#task#12.

Model check: smithy_query(query="shape", shape="Forms") -> {"type": "string"}; smithy_query(query="shape", shape="SubscribedAssetListing") -> member forms targets Forms. So the wire type is string and the emulator emits an object.

Cause 4 — datazone-asset-filter-update-and-list#setup#2, CreateDomain: expected 201, got 201; $.portalUrl: value_mismatch (expected a data-portal URL per the shape assertion, got 'https://127.0.0.1:34523/_aws/datazone-portal/dzd_0mydqfpzn00001'); 9 steps affected.

Cause 5 — datazone-domain-tags-added-overwritten-and-removed#task#10, GetDomain: expected 200, got 200; $.portalUrl: value_mismatch (got 'https://127.0.0.1:45207/_aws/datazone-portal/dzd_0mydquth800001').

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay datazone-approved-subscription-cancel step task#11 — CreateSubscriptionRequest on a domain with a published asset listing; inspect $.subscribedListings[0].item.assetListing.forms in the 201 body and observe a JSON object where the model declares a string.
3. Causes 2 and 3: continue the same fixture to task#13 (CancelSubscription) and task#14 (GetSubscription) and inspect $.subscribedListing.item.assetListing.forms.
4. Causes 4 and 5: replay datazone-asset-filter-update-and-list setup#2 (CreateDomain) and datazone-domain-tags-added-overwritten-and-removed task#10 (GetDomain) and inspect $.portalUrl — it is an emulator-internal https://<host>:<port>/_aws/datazone-portal/<domainId> path rather than the domain's data-portal URL.
