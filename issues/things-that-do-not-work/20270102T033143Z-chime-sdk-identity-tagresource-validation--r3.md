Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 2d8c09f4685c70b11652c09067ac117d56af53d8

# The shared /tags routes never apply the family's ARN-FORM half, so a Chime ARN of a resource type no member tags is tagged instead of refused

_Filed: 2027-01-02T03:31:43Z_
_Operation: TagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `2d8c09f4685c70b11652c09067ac117d56af53d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This service is the Amazon Chime family's declared owner of the generic `/tags` space and serves `TagResource`, `UntagResource` and `ListTagsForResource` for EVERY member's resource. All three resolve whether a call may address the `ResourceARN` through the crate's one statement of that rule, `crate::state::tagging_arn_refusal`, which asks `ComAmazonawsChimesdkidentityChimeidentityserviceState::taggable`.

`taggable` applies only the EXISTENCE half of the family's decision (`::service_common::chime_tags::addresses_taggable_resource`), which is a vendor check plus `own_resource_exists.unwrap_or(true)`. It never applies the family's ARN-FORM half, `::service_common::chime_tags::names_taggable_family_resource`, whose own documentation states that an ARN naming a Chime resource TYPE no member tags addresses nothing taggable "whichever member serves the call" and is a malformed REQUEST.

Consequence: for an ARN whose resource type is in the `chime` namespace but is not one the family tags and is not a kind any member publishes in the shared directory — the Chime SDK Voice connector GROUP, whose ARN type is `vcg` (`services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state/resource_arn.rs:44`) and which appears in neither `CHIME_TAGGABLE_RESOURCE_TYPES` nor any `publish_resource_kind`/`publish_live_resource` call in the tree — `taggable` answers `true`, `ChimeTagDirectory::withdrawn_refusal` answers `None` (no kind `vcg` is published), `tagging_arn_refusal` returns `None`, and `TagResource` stores the tags and answers 204. `ListTagsForResource` then reports them. The very same ARN sent to the Chime SDK Voice endpoint is refused 400 `BadRequestException` / `BadRequest` / "Invalid resource", because that member DOES apply the form half.

So the same ARN earns two different answers depending on which member the client's endpoint resolved to — exactly what the shared module says cannot happen. The same code path makes `UntagResource` and `ListTagsForResource` answer it the same wrong way; one function (`taggable`) is the single fix for all three.

This is NOT the gap the two fixed `TagResource`/validation issues closed: those were about this service's OWN `app-instance` space (an empty id; a path deeper than an identity) and were fixed by widening `names_identity_resource`. That predicate is only consulted for ARNs of the `app-instance` type, so it cannot reach a `vcg` ARN at all.

## Evidence

This crate applies only the existence half — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:767-782:
```
    /// Whether a tagging call may address `arn`.
    ///
    /// The family's one rule for that question lives in
    /// [`::service_common::chime_tags::addresses_taggable_resource`]; this store answers
    /// the half of it only this service can — whether an ARN that names a resource THIS
    /// service mints ([`names_identity_resource`]) is one it still holds. ... `None` —
    /// "another member's resource, which this store cannot check" — is reserved for an ARN
    /// of a resource type this service does not mint.
    pub fn taggable(&self, arn: &str) -> bool {
        ::service_common::chime_tags::addresses_taggable_resource(
            arn,
            names_identity_resource(arn).then(|| self.resource_exists(arn)),
        )
    }
```
and that predicate is a vendor check alone — services/common/src/chime_tags.rs:726-730:
```
pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
    crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
        && own_resource_exists.unwrap_or(true)
}
```

The rule it does not apply — services/common/src/chime_tags.rs:168-190:
```
/// The ARN-FORM half of a tagging call's decision, and the half that is settled before any
/// store is read: a value that is no ARN, one of another vendor, one whose resource type no
/// member of the family tags, and one that spells a taggable type with NO id — which is the
/// id of no resource, however it is spelled — all address nothing taggable, whichever member
/// serves the call. So each is a malformed REQUEST ([`INVALID_TAGGED_RESOURCE`]) rather than
/// a resource that happens to be missing.
...
pub fn names_taggable_family_resource(resource_arn: &str) -> bool {
```
with the type list that excludes `vcg` — services/common/src/chime_tags.rs:73-80:
```
pub const CHIME_TAGGABLE_RESOURCE_TYPES: &[&str] = &[
    "app-instance",
    "media-insights-pipeline-configuration",
    "media-pipeline",
    "media-pipeline-kinesis-video-stream-pool",
    "meeting",
    "vc",
];
```
and the stated guarantee the divergence breaks — services/common/src/chime_tags.rs:724-725:
```
/// Every member reads THIS predicate, so the five cannot disagree about which ARNs the
/// shared routes serve.
```

The other side of the repo inconsistency — the sibling family member that DOES apply the form half, naming the Voice Connector GROUP as the example — services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs:940-965:
```
    /// Whether a tagging call may address `arn` at all.
    ///
    /// The question is in two halves. The FIRST is about the ARN's FORM, and is settled
    /// before any store is read: an ARN addresses something taggable only when it NAMES a
    /// resource of a type the family tags
    /// ([`::service_common::chime_tags::names_taggable_family_resource`]), so a value that is
    /// no ARN, one of another vendor, one naming a Chime resource type no member tags — a
    /// Voice Connector GROUP, whose create declares no `Tags` member at all, or a mis-spelled
    /// type — and one spelling a taggable type with no id under it all address nothing,
    /// whichever member serves the call.
...
    pub fn taggable(&self, arn: &str) -> bool {
        if !::service_common::chime_tags::names_taggable_family_resource(arn) {
            return false;
        }
```
and the group's ARN type — services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state/resource_arn.rs:44:
```
pub const VOICE_CONNECTOR_GROUP_RESOURCE_TYPE: &str = "vcg";
```

The three routes of this crate that go through the gap: src/ops/tag_resource.rs:208-210, src/ops/untag_resource.rs:199-201, src/ops/list_tags_for_resource.rs:180-182 (each `crate::state::tagging_arn_refusal(&store, &tags, &input.resource_arn)`).

Test coverage: tests/all/tagging_arn_refusal.rs:224 `every_chime_identity_tagging_route_refuses_an_unaddressable_arn_the_same_way` covers app-instance ARNs and a non-chime (`arn:aws:sqs:…`) ARN, and tests/all/voice_connector_tagging_by_any_member.rs:248 covers the `vc` type from both members — but NO row in either suite sends a chime-namespace ARN of a type the family does not tag, so nothing pins the answer for `vcg`.

## Steps to Reproduce

1. Mount Chime SDK Identity and Chime SDK Voice on one engine, as tests/all/voice_connector_tagging_by_any_member.rs:72-79 does
2. Create a Voice Connector Group through the Chime SDK Voice endpoint and take its ARN, of the form `arn:aws:chime:us-east-1:000000000000:vcg/<id>` (src/state/resource_arn.rs:44 of that crate)
3. POST `/tags?operation=tag-resource` with `{"ResourceARN": "<that vcg ARN>", "Tags": [{"Key":"env","Value":"dev"}]}` to a host that names no family endpoint (the emulator's own address), so Chime SDK Identity serves it. Expected, per services/common/src/chime_tags.rs:168-175 ("whichever member serves the call … a malformed REQUEST"): 400 BadRequestException, `Code` `BadRequest`, `Message` "Invalid resource". Actual: 204, tags stored
4. GET `/tags?arn=<that vcg ARN>` from the same host: 200 with `Tags: [{"Key":"env","Value":"dev"}]` — a resource type no family member tags reported as a tagged resource
5. Send the identical tag request to the Chime SDK Voice endpoint host (`voice-chime.us-east-1.amazonaws.com`): 400 BadRequestException / `BadRequest` / "Invalid resource", because services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs:963 applies the form half — the two members disagree about one ARN
6. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:777-782: `taggable` never calls `names_taggable_family_resource`, so the form half is absent from every one of the three shared tagging routes this service owns
