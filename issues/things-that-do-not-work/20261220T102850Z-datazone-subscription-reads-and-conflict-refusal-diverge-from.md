Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-accepted-subscription-request-listed-and-held
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-accepted-subscription-request-listed-and-held datazone-approved-subscription-cancel datazone-subscription-approved-then-revoked
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|UpdateSubscriptionRequest|4xx->4xx|$.message
Issue-Key: datazone|ListSubscriptions|2xx->2xx|$.items[*].subscribedListing.item.assetListing.forms
Issue-Key: datazone|CancelSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Key: datazone|GetSubscription|2xx->2xx|$.subscribedListing.item.assetListing.forms
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: 27c770089797030b077d4ef32b61dbd457c80ccc

# datazone subscription reads and conflict refusal diverge from AWS

> _Note: this issue was identified against the code base at commit `27c770089797030b077d4ef32b61dbd457c80ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSubscriptionRequest

## Description
The DataZone subscription surface answers with the right HTTP statuses but the wrong bodies: the ConflictException that guards an already-decided subscription request is worded by the emulator rather than by AWS, and every read of a subscription (list, get, cancel) projects the subscribed listing's `forms` from the asset's live metadata forms instead of the snapshot AWS reports. 4 causes, all on service datazone, all replayed from simparity-wire-aws-v1 with an empty owned_by and an empty stub_path.

Cause 1 of 4: UpdateSubscriptionRequest on an ACCEPTED request is refused with emulator-authored wording.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models UpdateSubscriptionRequest as PATCH /v2/domains/{domainIdentifier}/subscription-requests/{identifier}, HTTP 200, with ConflictException (@httpError 409, required `message`) among its errors; the model fixes the error class only, so the text is recorded behavior only. The recording shows HTTP 409 with message "Unable to update SubscriptionRequest with status ACCEPTED." — fixed text "Unable to update SubscriptionRequest with status " plus the trailing ".", with the single variable part being the stored request's current SubscriptionRequestStatus taken from the emulator's state (ACCEPTED here; the same template covers the other terminal statuses). No id, timestamp or request id appears in the message.
  Emulator: answers 409 with the right class but the message "Cannot update a subscription request with status ACCEPTED" — different fixed text, the resource named in lowercase prose instead of by its modeled shape name SubscriptionRequest, and no terminating period.
  Why: DataZone returns one ConflictException class for every conflict, so clients distinguish "already decided" from other 409s by the message. A client branching, logging or alerting on AWS's sentence never matches, and operators see wording absent from AWS runbooks.
  Fix: the terminal-status guard in the UpdateSubscriptionRequest handler must build the ConflictException message from AWS's template, interpolating the stored request's current status, instead of its own phrasing.
  Traces: datazone-accepted-subscription-request-listed-and-held#task#12 (representative).

Cause 2 of 4: ListSubscriptions projects every metadata form attached to the asset into subscribedListing.item.assetListing.forms.
  AWS: Smithy models ListSubscriptions as GET /v2/domains/{domainIdentifier}/subscriptions, HTTP 200, items -> Subscriptions; SubscribedListing.item is the SubscribedListingItem union whose assetListing member is SubscribedAssetListing, whose `forms` targets the shape Forms (type: string — a JSON-encoded forms document, not a map). The model says nothing about which forms appear, so the content is recorded behavior only: the recording shows the subscription snapshot carrying ONLY the internal basic form entry (DZ_Internal_Basic_Form with the asset's name), not the custom metadata forms the asset itself was created with.
  Emulator: returns the same 200 but a forms document that additionally carries every custom form attached to the asset (the recorded run shows the asset's own custom form entry appended alongside DZ_Internal_Basic_Form).
  Why: a consumer reading its subscriptions receives producer-side metadata forms that AWS deliberately does not expose in the subscription projection, so clients that enumerate form keys, size the payload, or treat the snapshot as the governed subset see fields that do not exist on AWS.
  Fix: the subscription read projection (the code that builds SubscribedAssetListing from the stored asset/listing) must emit the recorded subscription-side forms document rather than copying the asset's formsInput.
  Traces: datazone-approved-subscription-cancel#task#12 (cluster also covers that fixture's task#15).

Cause 3 of 4: CancelSubscription's 200 carries the same wrong forms projection.
  AWS: Smithy models CancelSubscription as PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel, HTTP 200, with required subscribedListing -> SubscribedListing (item.assetListing.forms -> Forms, a string). Recorded behavior only for the content: the recorded cancel response's forms value matches the subscription snapshot shape, which the emulator's value fails.
  Emulator: 200 whose subscribedListing.item.assetListing.forms is the asset's full forms document (internal basic form plus the asset's custom forms), failing the recorded shape for that member.
  Why: as Cause 2 — the cancel response is the client's last view of the subscription, and it reports metadata AWS never returns there.
  Fix: same projection as Cause 2, shared by the CancelSubscription handler's output.
  Traces: datazone-approved-subscription-cancel#task#13 (cluster also covers that fixture's task#16).

Cause 4 of 4: GetSubscription's 200 carries the same wrong forms projection.
  AWS: Smithy models GetSubscription as GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}, HTTP 200, with required subscribedListing -> SubscribedListing (item.assetListing.forms -> Forms, a string). Recorded behavior only for the content, as in Cause 3.
  Emulator: 200 whose subscribedListing.item.assetListing.forms again carries the asset's custom forms in addition to the internal basic form.
  Why: as Cause 2.
  Fix: same projection as Cause 2, shared by the GetSubscription handler's output.
  Traces: datazone-approved-subscription-cancel#task#14 (cluster also covers datazone-subscription-approved-then-revoked#task#12).

Open issues that do NOT cover these clusters (the replay reports all four with an empty owned_by): 20261220T084924Z-datazone-updatesubscriptionrequest-on-a-rejected-request-is-refused.md is a BEHAVIORAL issue grounded in the check id datazone.rejected-subscription-request-update-rejected and carries no wire replay key, so the ACCEPTED-status fixture step in Cause 1 is not exercised by it; 20261215T073144Z-datazone-subscription-request-responses-project-the-asset-s.md owns the forms projection only on the CreateSubscriptionRequest cluster (the replay marks that cluster owned_by it) and does not cover the ListSubscriptions / CancelSubscription / GetSubscription read paths in Causes 2-4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 818 steps, 652 passed, 142 mismatched, 24 blocked, score 79.7%, 33 divergence clusters. All four clusters carry stub_path="" and owned_by=[].

Cause 1 — UpdateSubscriptionRequest, expected 409, actual 409 (cluster of 1 step):
  $.message: value_mismatch (expected 'Unable to update SubscriptionRequest with status ACCEPTED.', got 'Cannot update a subscription request with status ACCEPTED')
  Fixed text vs variable part: "Unable to update SubscriptionRequest with status " + <current SubscriptionRequestStatus from state> + ".". The status token ACCEPTED is the state-derived value; everything else is fixed.
  Member: datazone-accepted-subscription-request-listed-and-held#task#12.

Cause 2 — ListSubscriptions, expected 200, actual 200 (cluster of 2 steps):
  $.items[0].subscribedListing.item.assetListing.forms: value_mismatch (expected a forms document containing only the DZ_Internal_Basic_Form entry with the asset's name, got that entry PLUS the asset's own custom form entry)
  Members: datazone-approved-subscription-cancel#task#12, datazone-approved-subscription-cancel#task#15. The asset name and the custom form's key/values are per-run fixture values; the defect is the extra entries.

Cause 3 — CancelSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected the recorded subscription-side forms shape, got the asset's full forms document including its custom form)
  Members: datazone-approved-subscription-cancel#task#13, datazone-approved-subscription-cancel#task#16.

Cause 4 — GetSubscription, expected 200, actual 200 (cluster of 2 steps):
  $.subscribedListing.item.assetListing.forms: value_mismatch (expected the recorded subscription-side forms shape, got the asset's full forms document including its custom form)
  Members: datazone-approved-subscription-cancel#task#14, datazone-subscription-approved-then-revoked#task#12.

No HTTP status diverges for Causes 2-4; Cause 1's status and error class are correct and only the message text diverges.

Smithy cited: UpdateSubscriptionRequest PATCH /v2/domains/{domainIdentifier}/subscription-requests/{identifier} with ConflictException @httpError 409 (required message); ListSubscriptions GET /v2/domains/{domainIdentifier}/subscriptions; GetSubscription GET /v2/domains/{domainIdentifier}/subscriptions/{identifier}; CancelSubscription PUT /v2/domains/{domainIdentifier}/subscriptions/{identifier}/cancel; SubscribedListing.item -> SubscribedListingItem union -> SubscribedAssetListing.forms -> Forms (type string).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-accepted-subscription-request-listed-and-held, step task#12 — create a domain, producer and consumer projects, publish an asset listing, CreateSubscriptionRequest, AcceptSubscriptionRequest, then PATCH /v2/domains/{domainId}/subscription-requests/{id} with a new requestReason. The emulator answers 409 ConflictException with 'Cannot update a subscription request with status ACCEPTED'; AWS answers 409 with 'Unable to update SubscriptionRequest with status ACCEPTED.'.
4. Cause 2: fixture datazone-approved-subscription-cancel, step task#12 — create an asset that carries a custom metadata form in addition to the internal basic form, publish it, subscribe and accept, then GET /v2/domains/{domainId}/subscriptions. The item's subscribedListing.item.assetListing.forms carries the custom form as well as DZ_Internal_Basic_Form. Repeats at task#15.
5. Cause 3: same fixture, step task#13 — PUT /v2/domains/{domainId}/subscriptions/{id}/cancel and read subscribedListing.item.assetListing.forms. Repeats at task#16.
6. Cause 4: same fixture, step task#14 — GET /v2/domains/{domainId}/subscriptions/{id} and read subscribedListing.item.assetListing.forms. Repeats at datazone-subscription-approved-then-revoked#task#12.
7. Re-replay all four fixture steps to confirm the fix.
