Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-domain-tags-added-overwritten-and-removed
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-domain-tags-added-overwritten-and-removed
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|TagResource|2xx->2xx|status
Issue-Key: datazone|UntagResource|2xx->2xx|status
Issue-Key: datazone|TagResource|4xx->4xx|$.message
Issue-Key: datazone|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 744953589f5915c04c9653917abcd2087aa01c72

# datazone TagResource and UntagResource return 200 instead of 204 and reword tag errors

> _Note: this issue was identified against the code base at commit `744953589f5915c04c9653917abcd2087aa01c72`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
The datazone tagging operations answer with the wrong success status and with error messages built from a different template than the recorded service's. 4 net-new causes are bundled here.

Cause 1 of 4 — TagResource returns 200 where AWS returns 204.
AWS: Smithy TagResource -> POST /tags/{resourceArn} with an empty output and NO @http code in the model (the digest reports code 200 as defaulted). The recorded service answers 204 No Content with an empty body on success — recorded behavior is the wire requirement here.
Emulator: 200 (empty body).
Why: clients and HTTP intermediaries that treat 204 as "no entity" vs 200 as "entity follows" disagree with AWS, and status-code assertions in client test suites fail.
Fix: the TagResource handler's success status.
Traces: datazone-domain-tags-added-overwritten-and-removed#task#5 (also #task#7).

Cause 2 of 4 — UntagResource returns 200 where AWS returns 204.
AWS: Smithy UntagResource -> DELETE /tags/{resourceArn} (tagKeys @httpQuery), empty output, code defaulted in the model; the recording answers 204 with an empty body.
Emulator: 200.
Why/Fix: as cause 1 (UntagResource handler's success status).
Traces: datazone-domain-tags-added-overwritten-and-removed#task#8.

Cause 3 of 4 — the reserved-prefix tag error message does not match AWS.
AWS: tagging with a key beginning "aws:" is rejected 400 with message "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)" — entirely fixed text; the offending key does NOT appear in it.
Emulator: 400 with "tag key aws:owner uses the reserved prefix aws:" (the key inlined), and its x-amzn-errortype header value does not match the recorded header's shape.
Why: clients matching AWS's wording do not recognise the error; the status is right but the payload is not AWS's.
Fix: the TagResource validation's error message (and the x-amzn-errortype header value it emits).
Traces: datazone-domain-tags-added-overwritten-and-removed#task#11.

Cause 4 of 4 — the unknown-resource tag error message interpolates the ARN.
AWS: tagging a non-existent resource is rejected 404 with message "Resource was not found" — entirely fixed text, no variable parts (the ARN is not echoed).
Emulator: 404 with "Resource arn:aws:datazone:<region>:<account>:domain/<domainId> was not found", and an x-amzn-errortype header whose value does not match the recorded header's shape.
Why: as cause 3 — message-sensitive clients see a different error body than AWS sends.
Fix: the ResourceNotFoundException message raised by the TagResource handler.
Traces: datazone-domain-tags-added-overwritten-and-removed#task#12.

## Evidence
Replay of simparity-wire-aws-v1.
- datazone-domain-tags-added-overwritten-and-removed#task#5 (TagResource, 2 affected): "status: expected 204, got 200".
- #task#8 (UntagResource): "status: expected 204, got 200".
- #task#11 (TagResource 400/400): "$.message: value_mismatch (expected 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)', got 'tag key aws:owner uses the reserved prefix aws:')" and "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')".
- #task#12 (TagResource 404/404): expected 'Resource was not found', got 'Resource arn:aws:datazone:us-west-2:000000000000:domain/dzd_a7a731ca3f32ce was not found'; same errortype shape mismatch.
Model: TagResource POST /tags/{resourceArn} and UntagResource DELETE /tags/{resourceArn}, both with empty output and no declared @http code (defaulted 200); ResourceNotFoundException 404, ValidationException 400.

## Steps to Reproduce
1. POST /tags/{domainArn} with a tag map — 200 instead of 204.
2. DELETE /tags/{domainArn}?tagKeys=... — 200 instead of 204.
3. POST /tags/{domainArn} with a key starting 'aws:' — compare $.message with 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'.
4. POST /tags/{arn of a non-existent domain} — compare $.message with 'Resource was not found'.
5. Replay datazone-domain-tags-added-overwritten-and-removed step task#5 and the steps in trace_ids.
