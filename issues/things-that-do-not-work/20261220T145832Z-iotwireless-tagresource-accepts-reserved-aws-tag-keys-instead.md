Issue-Source: trace-sweep-divergence
Issue-Trace: multicast-group-tag-untag-round-trip
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: multicast-group-tag-untag-round-trip
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|TagResource|4xx->2xx|$
Issue-Key: iotwireless|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: iotwireless|TagResource|4xx->2xx|status
Issue-Key: iotwireless|ListTagsForResource|2xx->2xx|$.Tags[Key="aws:owner"]
Issue-Related: 20261218T023920Z-iotwireless-listtagsforresource-reports-only-create-time-tags-so.md
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: 16d1ae235169a787e6bb9b37abd7f02ea35d8e73

# iotwireless TagResource accepts reserved aws: tag keys instead of rejecting them with ValidationException

> _Note: this issue was identified against the code base at commit `16d1ae235169a787e6bb9b37abd7f02ea35d8e73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
2 causes. The iotwireless tag write path performs no validation of the reserved `aws:` tag-key namespace: TagResource stores any key it is given and answers its modeled success code, and the key then becomes part of the resource's tag state that ListTagsForResource reports. AWS reserves keys beginning with `aws:` for system use and refuses such a request outright, so no AWS-tagged resource can ever carry a customer-written `aws:`-prefixed key. (The pre-existing open issue 20261218T023920Z-iotwireless-listtagsforresource-reports-only-create-time-tags-so.md covers the separate fault that the tag read does not reflect tag mutations at all; it carries no replay key for either step below and does not cover reserved-prefix validation, so these are net-new.)

Cause 1 of 4 — wait, see numbering below.

Cause 1 of 2: TagResource does not reject a tag key in the reserved `aws:` namespace.
AWS: Smithy iotwireless#TagResource (POST /tags, httpQuery resourceArn, Tags: TagList length 0..200, modeled success code 204) rejects a request whose Tags contain any Key beginning with `aws:` — that prefix is reserved for system-generated tags — and answers the modeled iotwireless#ValidationException (errorKind client, httpError 400) with the restJson1 error shape: header `x-amzn-errortype: ValidationException` and body member `Message`. Recorded behavior for this error class: status 400 with Message `Tag keys beginning with aws: are reserved for system use`. That message is entirely fixed text — it names no request value — so it is reproduced verbatim; only the status (400) and error code (ValidationException) vary by error class, not by request. No resource mutation happens: the request is refused in full, including the non-reserved keys travelling with it.
Emulator: the request is accepted. The emulator answers HTTP 204 with an empty body and no `x-amzn-errortype` header, and stores the reserved key on the resource (replay: `status: expected 400, got 204`; `$: empty_body (expected {'Message': 'Tag keys beginning with aws: are reserved for system use'}, got {})`; `$headers.x-amzn-errortype: missing`).
Why: a client that relies on AWS refusing reserved keys gets the opposite outcome — a success for a call AWS fails. Tooling that probes for the reserved-prefix rejection (tag-policy linters, IaC drift checks, test suites asserting that `aws:` keys are refused) concludes the namespace is writable, and governance code that treats `aws:`-prefixed tags as trusted system metadata will later trust a customer-written value.
Fix: input validation for the TagResource handler — the reserved-prefix check must run over every Tags[].Key before any state write, and emit ValidationException/400 with the message above through the service's restJson1 error serializer (which must also set `x-amzn-errortype`). The request must be rejected atomically, with no partial tag write.
Traces: multicast-group-tag-untag-round-trip#task#8.

Cause 2 of 2: ListTagsForResource reports the reserved key the refused call should never have written.
AWS: iotwireless#ListTagsForResource (GET /tags, httpQuery resourceArn, output Tags: TagList, 200) reports exactly the resource's tag set — create-time keys plus every accepted TagResource write (last value wins) minus every UntagResource key. Because AWS refused the reserved-key request in cause 1, no `aws:`-prefixed key is ever part of that set for a customer-tagged resource.
Emulator: the read answers 200 but includes the reserved key the accepted call stored, alongside a key an earlier untag should have removed (replay: `$.Tags[Key="aws:owner"]: extra (expected None, got {'Key': 'aws:owner', 'Value': 'field-ops'})` and `$.Tags[Key="stage"]: extra (expected None, got {'Key': 'stage', 'Value': 'pilot'})`). The key names and values are this corpus's example values; the requirement is that the reported key set never contains a customer-written `aws:`-prefixed key.
Why: the reserved key is not merely accepted but durable and readable, so every downstream tag consumer — cost allocation, ABAC conditions on `aws:`-prefixed keys, inventory exports — sees a system-namespace tag that AWS would never surface.
Fix: once cause 1 refuses the write, this read returns the correct set; the state layer backing the per-resource tag list must additionally never admit a reserved-prefix key from a customer write path, so the invariant holds even for a write path added later.
Traces: multicast-group-tag-untag-round-trip#task#9.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (service iotwireless, fixture multicast-group-tag-untag-round-trip):

1) multicast-group-tag-untag-round-trip#task#8 — TagResource, expected HTTP 400, actual HTTP 204.
   - status: expected 400, got 204
   - $: empty_body (expected {'Message': 'Tag keys beginning with aws: are reserved for system use'}, got {})
   - $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
   Required response for this class: 400, error code ValidationException (header x-amzn-errortype: ValidationException), body {"Message": "Tag keys beginning with aws: are reserved for system use"} — the whole message is fixed text for this error class, with no variable part.

2) multicast-group-tag-untag-round-trip#task#9 — ListTagsForResource, expected HTTP 200, actual HTTP 200, body diverges:
   - $.Tags[Key="aws:owner"]: extra (expected None, got {'Key': 'aws:owner', 'Value': 'field-ops'})
   - $.Tags[Key="stage"]: extra (expected None, got {'Key': 'stage', 'Value': 'pilot'})

Model evidence (services/service-com-amazonaws-iotwireless-iotwireless/smithy-model/com-amazonaws-iotwireless-iotwireless.json): TagResource POST /tags, success code 204, errors include ValidationException (client, 400) and TooManyTagsException (client, 400); ValidationException has one member Message (length 0..2048), doc "The input did not meet the specified constraints." Tag.Key is a required TagKey of length 1..128 — the model states no pattern for the reserved prefix, so the reserved-namespace rule itself is recorded behavior (AWS-documented tag restriction), while the status and error shape are modeled.

## Steps to Reproduce
1. Boot the emulator and create an iotwireless multicast group (CreateMulticastGroup), noting its ARN.
2. Call TagResource with that resourceArn and Tags containing a reserved key, e.g. Tags=[{Key: "aws:owner", Value: "field-ops"}].
   - AWS: HTTP 400, x-amzn-errortype: ValidationException, body {"Message": "Tag keys beginning with aws: are reserved for system use"}, and no tag is written.
   - Emulator: HTTP 204 with an empty body and no x-amzn-errortype header.
3. Call ListTagsForResource with the same resourceArn.
   - AWS: the reported Tags contain no aws:-prefixed key.
   - Emulator: Tags include {Key: "aws:owner", Value: "field-ops"} (plus the stale "stage" key an earlier UntagResource should have removed).
4. Replay fixture multicast-group-tag-untag-round-trip, steps task#8 and task#9, from trace set simparity-wire-aws-v1.
