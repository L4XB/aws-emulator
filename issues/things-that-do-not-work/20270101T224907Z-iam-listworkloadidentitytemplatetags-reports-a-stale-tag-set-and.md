Issue-Source: trace-sweep-divergence
Issue-Trace: iam-workload-identity-template-tag-listing
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-workload-identity-template-tag-listing
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.IsTruncated
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Marker
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[*].Value
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="stage"].Value
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="team"]
Issue-Key: iam|ListWorkloadIdentityTemplateTags|2xx->2xx|$.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="tier"]
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e7cd9f03bd8a6687b67a33b2a64e3d69175b78d9

# iam: ListWorkloadIdentityTemplateTags reports a stale tag set and never truncates

> _Note: this issue was identified against the code base at commit `e7cd9f03bd8a6687b67a33b2a64e3d69175b78d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListWorkloadIdentityTemplateTags

## Description
2 causes. A workload identity template's tag set is never mutated by the tag/untag writers, so every ListWorkloadIdentityTemplateTags read of that template answers from the creation-time tag set — which both corrupts the reported tags and, because the set is smaller than it should be, silently collapses the operation's pagination contract.

Cause 1 of 2 — ListWorkloadIdentityTemplateTags answers IsTruncated=false with no Marker on a page that AWS truncates (fixture iam-workload-identity-template-tag-listing, step task#5).
AWS: Smithy: ListWorkloadIdentityTemplateTags input MaxItems (maxItemsType, @range min 1 max 1000), Marker (markerType, @length 1..320, @pattern ^[\u0020-\u00FF]+$); output Tags (tagListType, @length 0..50, required), IsTruncated (booleanType, @default false, required), Marker (responseMarkerType); @paginated inputToken=Marker outputToken=Marker items=Tags pageSize=MaxItems. The modelled docs state: "Use this only when paginating results to indicate the maximum number of tags you want in the response. If additional tags exist beyond the maximum you specify, the IsTruncated response element is true" and "When IsTruncated is true, this element is present and contains the value to use for the Marker parameter in a subsequent pagination request." So when the template carries more tags than the requested page size, AWS returns 200 with IsTruncated=true and a non-empty Marker, and the first page holds the lowest-keyed tags with their CURRENT values.
Emulator: HTTP 200, but IsTruncated is serialized as 'false', the Marker member is omitted entirely, and the first tag in the page carries the value the template was created with rather than the value the later tag write set (the recorded step shows Tags.member[0].Value as the pre-update value where AWS reports the updated one).
Why: a client that pages this listing takes IsTruncated=false as "that was the whole tag set" and stops after one page, so it never sees the tags beyond the page size and has no Marker to continue with. Combined with the stale values it reads, tag-driven logic (cost allocation, ABAC conditions on aws:ResourceTag, reconciliation loops that diff desired vs actual tags) concludes the template is tagged differently than it is and repeatedly re-applies writes that appear to have no effect.
Fix: the state writers behind the template tag set, not the reader — services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/tag_workload_identity_template.rs and .../untag_workload_identity_template.rs are both unmodified scaffolds that answer HTTP 501 and persist nothing, so the stored tag set that .../list_workload_identity_template_tags.rs pages is whatever CreateWorkloadIdentityTemplate seeded. Implementing those two writers against crate::state so the template's tags field actually changes is what makes the page size, the IsTruncated flag and the Marker this reader already computes come out right.
Traces: iam-workload-identity-template-tag-listing#task#5.

Cause 2 of 2 — the reported tag set is the creation-time one: an overwritten key keeps its old value, a newly added key is absent, and an untagged key is still present (fixture iam-workload-identity-template-tag-listing, step task#8).
AWS: Smithy: TagWorkloadIdentityTemplate input WorkloadIdentityTemplateArn (arnType, required) + Tags (tagListType, required), output Unit; UntagWorkloadIdentityTemplate input WorkloadIdentityTemplateArn (arnType, required) + TagKeys (tagKeyListType, required), output Unit. ListWorkloadIdentityTemplateTags docs: "Lists the tags that are attached to the specified workload identity template" and output Tags is "The tags that are currently attached to the workload identity template." AWS tag semantics for this resource are upsert-by-key for TagWorkloadIdentityTemplate and remove-by-key for UntagWorkloadIdentityTemplate, so after tagging an existing key with a new value, tagging a brand-new key, and untagging a third key, the listing reports exactly: the existing key at its NEW value, the new key present with its value, and the untagged key gone.
Emulator: HTTP 200, but the listing reports the key whose value was overwritten still at its ORIGINAL value, omits the key that was added entirely (member[Key="tier"] missing), and still returns the key that was untagged (member[Key="team"] extra). No modelled error is raised on the read; the read simply reflects state that was never written, because both writers answer 501 NotImplemented ("operation <Op> is scaffolded but not implemented in this emulator") and persist nothing.
Why: a client cannot tag, retag or untag a workload identity template at all, yet the read path reports success with plausible-looking content, so the failure is invisible unless the client diffs. ABAC policies conditioned on the template's resource tags evaluate against the wrong tag set, and any controller that tags then verifies sees its write silently reverted.
Fix: implement the two tag writers in the iam crate's state layer — services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/tag_workload_identity_template.rs (upsert each supplied key/value into the template's tags, honouring the 50-tag bound) and .../untag_workload_identity_template.rs (remove each supplied key, treating an absent key as a no-op), both resolving the template by ARN from store.workload_identity_templates and raising NoSuchEntityException (404 NoSuchEntity) for an ARN it holds no template under, as the reader already does. Related open issues: '20270101T220901Z-iam-tagworkloadidentitytemplate-stub.md' files the TagWorkloadIdentityTemplate scaffold from the behavioral corpus but does NOT cover this wire-visible read divergence and does not cover UntagWorkloadIdentityTemplate, whose scaffold marker is still in place and has no issue of its own.
Traces: iam-workload-identity-template-tag-listing#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 3385 steps, 94.8% pass).

Cause 1 — fixture iam-workload-identity-template-tag-listing, step task#5, ListWorkloadIdentityTemplateTags, expected status 200 / actual status 200:
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.IsTruncated: value_mismatch (expected 'true', got 'false')
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Marker: missing (expected '<shaped-not-asserted>', got None)
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[0].Value: value_mismatch (expected 'prod', got 'beta')
Expected: IsTruncated 'true' and a service-issued Marker whenever the template holds more tags than MaxItems; the first page's values are the current ones. Actual: IsTruncated 'false', Marker absent, first value still the creation-time one. ('prod'/'beta' are this recording's tag values filling the template; the requirement is that the value reported is the one last written, and that IsTruncated/Marker reflect the real tag count against the requested page size — not these literals.)

Cause 2 — fixture iam-workload-identity-template-tag-listing, step task#8, ListWorkloadIdentityTemplateTags, expected status 200 / actual status 200:
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="stage"].Value: value_mismatch (expected 'prod', got 'beta')
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="tier"]: missing (expected {'Value': 'gold', 'Key': 'tier'}, got None)
  $.ListWorkloadIdentityTemplateTagsResponse.ListWorkloadIdentityTemplateTagsResult.Tags.member[Key="team"]: extra (expected None, got {'Key': 'team', 'Value': 'payments'})
Expected: the overwritten key at its new value, the added key present, the untagged key absent. Actual: the overwritten key at its old value, the added key absent, the untagged key present. (The specific keys/values are this recording's; the requirement is upsert-by-key and remove-by-key semantics.)

Supporting state of the checkout: services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/tag_workload_identity_template.rs:4 and services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/untag_workload_identity_template.rs:4 both carry '//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented', while services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/list_workload_identity_template_tags.rs:246-258 already computes tags/is_truncated/marker from the stored set via crate::state::tag_page — so the reader is correct and the stored set is what is wrong.

## Steps to Reproduce
1. Boot the emulator built from this checkout (the iam service answers; bootstrap issue bootstrap-iam-2010-05-08 is resolved).
2. CreateWorkloadIdentityTemplate with an initial tag set (e.g. two keys, one of which a later step overwrites and one of which a later step removes).
3. Call TagWorkloadIdentityTemplate on that template's ARN to overwrite one existing key's value and to add a new key; observe HTTP 501 NotImplemented and that nothing is persisted.
4. Call UntagWorkloadIdentityTemplate on that ARN with the third key in TagKeys; observe HTTP 501 NotImplemented and that nothing is persisted.
5. Call ListWorkloadIdentityTemplateTags with MaxItems smaller than the number of tags AWS would then hold, and observe Cause 1: HTTP 200 with IsTruncated 'false' and no Marker, and the first tag still carrying its creation-time value.
6. Call ListWorkloadIdentityTemplateTags with no MaxItems and observe Cause 2: the overwritten key at its old value, the added key absent, and the untagged key still present.
7. Equivalently, replay iam-workload-identity-template-tag-listing#task#5 and iam-workload-identity-template-tag-listing#task#8 from trace set simparity-wire-aws-v1.
