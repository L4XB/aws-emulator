Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-listing-and-tags
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-listing-and-tags amplifyuibuilder-metadata-flag-overwrite amplifyuibuilder-component-list-membership amplifyuibuilder-export-forms-reflects-environment-set amplifyuibuilder-form-create-list-export amplifyuibuilder-form-update-list-delete amplifyuibuilder-export-themes-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|TagResource|2xx->2xx|status
Issue-Key: amplifyuibuilder|UntagResource|2xx->2xx|status
Issue-Key: amplifyuibuilder|PutMetadataFlag|2xx->2xx|status
Issue-Key: amplifyuibuilder|DeleteComponent|2xx->2xx|$
Issue-Key: amplifyuibuilder|DeleteComponent|2xx->2xx|$headers.etag
Issue-Key: amplifyuibuilder|DeleteForm|2xx->2xx|$
Issue-Key: amplifyuibuilder|DeleteForm|2xx->2xx|$headers.etag
Issue-Key: amplifyuibuilder|DeleteTheme|2xx->2xx|$
Issue-Key: amplifyuibuilder|DeleteTheme|2xx->2xx|$headers.etag
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# Unit-output operations answer 200 with an empty body instead of the wire's 204 or deleted-id body

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
This bundle carries SIX causes that share one fault: every operation this service models with an EMPTY (Unit) output is rendered as a bare HTTP 200 with the JSON body {}, while the recorded wire answers three of them with 204 No Content and the other three with a 200 that echoes the deleted resource's id plus an etag response header. All six must be closed before this issue is submitted.

Shared root cause. For each of these operations the model's http trait carries no explicit response code - smithy_query reports http {method, uri, code: 200, codeDefaulted: true} - so 200 is the generator's default, not a modelled fact, and each handler hard-codes it (e.g. `const SUCCESS_STATUS: u16 = 200u16;` in src/ops/put_metadata_flag.rs:179, and the same line in the tag, untag and delete handlers). The recording is the only statement of the real status and body for all six. NOTE: open issue 20261208T011824Z-amplifyuibuilder-deletecomponent-wrong-behavior.md discusses the four Unit output schemas' `with_http` status claim, but it is a documentation finding that carries no replay key and does not cover any of the six wire divergences below.

Cause 1 of 6 - TagResource answers 200, not 204.
AWS: recorded behavior only - TagResource models an empty output and the recorded response is 204 with no body (model: output {}, httpError-free success, code defaulted).
Emulator: answers 200.
Why: a client branching on 204 (or asserting "no content") for a successful tagging call sees a 200 with a JSON body; strict SDK/HTTP assertions and conditional logic keyed on the status diverge.
Fix: the success status of the TagResource handler (src/ops/tag_resource.rs, SUCCESS_STATUS) and the Unit output rendering it shares.
Traces: amplifyuibuilder-form-listing-and-tags#task#4.

Cause 2 of 6 - UntagResource answers 200, not 204.
AWS: recorded behavior only - the successful UntagResource response is 204 with no body.
Emulator: answers 200.
Why: as cause 1.
Fix: src/ops/untag_resource.rs success status.
Traces: amplifyuibuilder-form-listing-and-tags#task#6.

Cause 3 of 6 - PutMetadataFlag answers 200, not 204.
AWS: recorded behavior only - the model gives PutMetadataFlag the Unit output and no explicit code; the recorded success is 204 with no body.
Emulator: answers 200 (src/ops/put_metadata_flag.rs:179).
Why: as cause 1, on the metadata write path.
Fix: src/ops/put_metadata_flag.rs success status.
Traces: amplifyuibuilder-metadata-flag-overwrite#task#3 (also amplifyuibuilder-metadata-flag-overwrite#task#5).

Cause 4 of 6 - DeleteComponent returns an empty body and no etag.
AWS: recorded behavior only - the model declares DeleteComponent's output as Unit, yet the recorded 200 carries a JSON body whose single member `id` is the component id named in the request path, and an `etag` response header (header value not asserted). The id is a value taken from the request, not a fixed literal.
Emulator: 200 with body {} and no etag header.
Why: a client that reads the deleted entity's id back from the delete response, or that uses the etag for optimistic concurrency, gets nothing; code that de-references response.id fails.
Fix: the DeleteComponent handler's output plus the serializer that renders it (body member id from the request's path id, and the etag response header).
Traces: amplifyuibuilder-component-list-membership#task#5.

Cause 5 of 6 - DeleteForm returns an empty body and no etag.
AWS: recorded behavior only - as cause 4, with `id` being the form id from the request path.
Emulator: 200 with {} and no etag.
Why: as cause 4.
Fix: as cause 4, on the DeleteForm handler and serializer.
Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#5 (also amplifyuibuilder-form-create-list-export#task#7, amplifyuibuilder-form-listing-and-tags#task#8, amplifyuibuilder-form-update-list-delete#task#9).

Cause 6 of 6 - DeleteTheme returns an empty body and no etag.
AWS: recorded behavior only - as cause 4, with `id` being the theme id from the request path.
Emulator: 200 with {} and no etag.
Why: as cause 4.
Fix: as cause 4, on the DeleteTheme handler and serializer.
Traces: amplifyuibuilder-export-themes-reflects-environment-set#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch:

- TagResource, amplifyuibuilder-form-listing-and-tags#task#4: "status: expected 204, got 200".
- UntagResource, amplifyuibuilder-form-listing-and-tags#task#6: "status: expected 204, got 200".
- PutMetadataFlag, amplifyuibuilder-metadata-flag-overwrite#task#3 (2 steps affected): "status: expected 204, got 200".
- DeleteComponent, amplifyuibuilder-component-list-membership#task#5: "$: empty_body (expected {'id': <the deleted component's id>}, got {})" and "$headers.etag: missing (expected '<shaped-not-asserted>', got None)".
- DeleteForm, amplifyuibuilder-export-forms-reflects-environment-set#task#5 (4 steps affected): "$: empty_body (expected {'id': <the deleted form's id>}, got {})" and "$headers.etag: missing".
- DeleteTheme, amplifyuibuilder-export-themes-reflects-environment-set#task#5: "$: empty_body (expected {'id': <the deleted theme's id>}, got {})" and "$headers.etag: missing".

(The recorded bodies contain the UUID that run's resource happened to carry; the requirement is the member `id` holding the id from the request path, not that recorded value.)

Model evidence: smithy_query query=operation for TagResource, UntagResource, PutMetadataFlag, DeleteComponent, DeleteForm - every one reports an empty/Unit output with http code 200 "codeDefaulted": true, so neither the 204 nor the delete body is modelled; the recording is the contract.

## Steps to Reproduce
1. POST /tags/{resourceArn} with a tags map for a live form -> emulator 200, recorded 204.
2. DELETE /tags/{resourceArn}?tagKeys=... -> emulator 200, recorded 204.
3. PUT /app/{appId}/environment/{env}/metadata/features/isGraphQLEnabled with {"newValue":"true"} -> emulator 200, recorded 204.
4. DELETE /app/{appId}/environment/{env}/components/{id} (and .../forms/{id}, .../themes/{id}) -> emulator 200 with {} and no etag; recorded 200 with {"id":"<the id in the path>"} and an etag header.
Replay fixtures amplifyuibuilder-form-listing-and-tags, amplifyuibuilder-metadata-flag-overwrite, amplifyuibuilder-component-list-membership, amplifyuibuilder-export-forms-reflects-environment-set and amplifyuibuilder-export-themes-reflects-environment-set.
