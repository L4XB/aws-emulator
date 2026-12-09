Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-tag-listing
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-tag-listing chime-sdk-voice-voice-connector-tag-round-trip
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|$.Code
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|$.Message
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|$.RequestId
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|ListTagsForResource|4xx->2xx|status
Issue-Key: chime-sdk-voice|TagResource|4xx->2xx|$
Issue-Key: chime-sdk-voice|TagResource|4xx->2xx|$headers.content-length
Issue-Key: chime-sdk-voice|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: chime-sdk-voice|TagResource|4xx->2xx|status
Issue-Commit: dc88739b64736e2bdccc32f4085b65cdca4fb9de

# chime-sdk-voice tagging routes accept an ARN AWS refuses as Invalid resource

> _Note: this issue was identified against the code base at commit `dc88739b64736e2bdccc32f4085b65cdca4fb9de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two root causes, one per tagging route: an ARN that does not address a resource this service can tag is served instead of refused. They are numbered; each must be closed before this issue is submitted. Both routes reach the same taggable-ARN decision, so the two are closed together but are separate call sites and separate wire answers.

=== Cause 1 of 2: ListTagsForResource serves a tag listing for an ARN that names no taggable resource ===
AWS: Smithy: ListTagsForResource (GET /tags, modelled success 200) takes @required ResourceARN bound @httpQuery("arn"), target Arn with @length(1..1024) and pattern ^arn[\/\:\-\_\.a-zA-Z0-9]+$ (sensitive), and models BadRequestException @httpError 400 (Code + Message) as well as NotFoundException @httpError 404. The model's pattern admits any ARN-shaped string, so the rule is recorded behavior only: an ARN that satisfies the pattern but does not address a resource of this service's taggable type is a MALFORMED-REQUEST refusal, not a lookup miss -- HTTP 400 with Code "BadRequest" and Message "Invalid resource" (the whole sentence is fixed text; it names no value), plus the RequestId and x-amzn-errortype header every 400 of this service carries. Nothing is listed.
Emulator: answers HTTP 200 with a Tags member for that ARN. src/ops/list_tags_for_resource.rs lines 150-201 asks state.rs taggable() (lines 728-735), which delegates to the family's shared ::service_common::chime_tags::addresses_taggable_resource rule; that rule treats the ARN as addressable, so the handler falls through to tags_of() and reports a list. The only refusal it can produce for an unknown ARN is a 404 NotFoundException ("resource <arn> does not exist"), never the 400 the wire states, so the ARN-FORM check is missing entirely.
Why: a client that passes an ARN of the wrong resource type (a typo, an ARN of another service, a group ARN where a connector ARN is required) is told the resource has no tags instead of being told the request is invalid. It cannot distinguish "this resource genuinely has no tags" from "you asked about something untaggable", so tag-reconciliation logic silently treats an untaggable target as an untagged one.
Fix: validate the ResourceARN's resource type in the ListTagsForResource handler (via the shared taggable-ARN rule the state module delegates to) and refuse an ARN that addresses no taggable resource type of this service with the modelled BadRequestException -- Code "BadRequest", Message "Invalid resource" -- keeping the existing 404 for an ARN of the RIGHT type whose resource is gone.
Traces: chime-sdk-voice-voice-connector-tag-listing#task#10.

=== Cause 2 of 2: TagResource writes tags against an ARN that names no taggable resource ===
AWS: Smithy: TagResource (POST /tags?operation=tag-resource, modelled success 204, no output) takes @required ResourceARN (same Arn constraints) and @required Tags: TagList @length(1..50), and models BadRequestException @httpError 400 plus NotFoundException @httpError 404 and ResourceLimitExceededException @httpError 400. Recorded behavior, same rule as Cause 1: an ARN that does not address a taggable resource of this service is refused with HTTP 400, Code "BadRequest", Message "Invalid resource" (fixed text, no variable part) and the usual RequestId plus x-amzn-errortype header; no tag is stored.
Emulator: the call is ACCEPTED -- it answers the modelled 204 with an empty body and no error headers, and the tags are written into the family's shared ARN-keyed directory under that ARN (src/ops/tag_resource.rs lines 184-238: taggable() passes, so tag_within() stores the pairs).
Why: a client that mis-addresses a tagging call gets a success and believes the resource is tagged; the tags land under an ARN that names nothing, so they are invisible to every read of the intended resource and the shared tag directory accumulates entries AWS would never hold. Cost-allocation or policy tooling driven by those tags then disagrees with production.
Fix: the same ARN-form validation at the TagResource call site, before anything is written to the shared tag directory, raising the modelled BadRequestException with Code "BadRequest" and Message "Invalid resource".
Traces: chime-sdk-voice-voice-connector-tag-round-trip#task#8.

No open issue covers either: the open chime-sdk-voice issues concern a group's 404 wording, two scaffold stubs and the behavioral group/termination refusals -- none of them the tagging routes.

## Evidence
Cause 1 -- chime-sdk-voice-voice-connector-tag-listing#task#10 [mismatch, expected 400 / actual 200]
  detail: status: expected 400, got 200
          $.Code: missing (expected 'BadRequest', got None)
          $.Message: missing (expected 'Invalid resource', got None)
          $.RequestId: missing (expected '<shaped-not-asserted>', got None)
          $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  Expected (AWS): HTTP 400 { "Code": "BadRequest", "Message": "Invalid resource", "RequestId": "<per-run id>" } with an x-amzn-errortype header.
  Actual (emulator): HTTP 200 with a Tags member.

Cause 2 -- chime-sdk-voice-voice-connector-tag-round-trip#task#8 [mismatch, expected 400 / actual 204]
  detail: status: expected 400, got 204
          $: empty_body (expected {'Code': 'BadRequest', 'Message': 'Invalid resource', 'RequestId': '<shaped-not-asserted>'}, got {})
          $headers.content-length: missing; $headers.x-amzn-errortype: missing

Code: services/service-com-amazonaws-chimesdkvoice-chimesdktelephonyservice/src/state.rs taggable() (lines 728-735, delegating to service_common::chime_tags::addresses_taggable_resource), src/ops/list_tags_for_resource.rs lines 156-201 and src/ops/tag_resource.rs lines 184-238 -- the only refusal either site can raise for an unknown ARN is the 404 tagged_resource_not_found(), never the modelled 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: fixture chime-sdk-voice-voice-connector-tag-listing, step task#10 -- GET /tags?arn=<ARN that satisfies the modelled Arn pattern but addresses no taggable resource of this service>. AWS: 400 Code "BadRequest", Message "Invalid resource". Emulator: 200 with a Tags member.
3. Cause 2: fixture chime-sdk-voice-voice-connector-tag-round-trip, step task#8 -- POST /tags?operation=tag-resource with that same ARN and one or more Tags. AWS: 400 Code "BadRequest", Message "Invalid resource", nothing stored. Emulator: 204 and the tags are written into the shared tag directory under that ARN (a following ListTagsForResource for the ARN reports them).
