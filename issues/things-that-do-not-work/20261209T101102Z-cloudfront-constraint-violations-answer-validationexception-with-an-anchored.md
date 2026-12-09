Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-anycast-ip-list-create-name-pattern-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-anycast-ip-list-create-name-pattern-edge cloudfront-connection-function-name-and-code-length-edges cloudfront-connection-function-name-pattern-edge cloudfront-connection-function-publish-id-length-edge cloudfront-create-key-value-store-name-and-comment-length-edges kvs-create-name-pattern-edge cloudfront-delete-connection-function-id-length-edge cloudfront-test-connection-function-length-edges cloudfront-update-connection-function-length-edges kvs-update-argument-refusals kvs-update-length-edges
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateAnycastIpList|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|CreateConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|PublishConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|DeleteConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|TestConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|UpdateConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|UpdateKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront constraint violations answer ValidationException with an anchored pattern instead of MalformedXML

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnycastIpList

## Description
The emulator renders every CloudFront input-constraint violation (length / pattern on a request member) with the error code `ValidationException` and, inside the message, with the Smithy `pattern` trait copied verbatim including its `^`/`$` anchors. AWS renders the same class of refusal as `MalformedXML` and prints the pattern WITHOUT the anchors. The HTTP status (400) and the `1/2 validation error(s) detected: ...` envelope already agree, so this is purely the error code and the pattern rendering inside the message. 10 net-new causes, one per diverging operation/step; they share one serializer.

Message template for this error class (AWS wording): fixed text `N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>` and/or `... Member must satisfy regular expression pattern: <pattern>`, joined by `; `. The variable parts are N, `<value>` (from the request), `<member>` (the wire member name) and `<pattern>`/`<max>` (from the constraint). `<pattern>` is the UNANCHORED body of the constraint, e.g. `[a-zA-Z0-9-_]{1,64}` — never `^[a-zA-Z0-9-_]{1,64}$`. The quoted values below are one recording's fill-ins, not part of the template.

Cause 1 of 10: CreateAnycastIpList, Name with an illegal character.
AWS: 400 with `Error.Code` = `MalformedXML`, `Error.Type` = `Sender`; message prints `Member must satisfy regular expression pattern: [a-zA-Z0-9-_]{1,64}`. Smithy: `CreateAnycastIpList.Name` -> `AnycastIpListName` @length 1..64, @pattern `^[a-zA-Z0-9-_]{1,64}$`; the operation models no `ValidationException` at all (its 400s are InvalidArgument / EntityLimitExceeded / InvalidTagging / UnsupportedOperation), so the code is recorded behavior: `MalformedXML`.
Emulator: 400 with `Error.Code` = `ValidationException` and the message's pattern printed as `^[a-zA-Z0-9-_]{1,64}$`.
Why: a client that branches on `Error.Code` sees an unmodeled code and cannot match the `MalformedXML` arm the SDK exposes; a client that surfaces the message shows a pattern AWS never emits.
Fix: the shared REST-XML constraint-violation serializer for CloudFront — the code it stamps for length/pattern failures, and the pattern-to-text rendering that must strip the leading `^` and trailing `$`.
Traces: cloudfront-anycast-ip-list-create-name-pattern-edge#task#2.

Cause 2 of 10: CreateConnectionFunction, Name both over-long and illegal (two validation errors in one message).
AWS: 400 `MalformedXML`; `2 validation errors detected: ... Member must have length less than or equal to 64; ... Member must satisfy regular expression pattern: [a-zA-Z0-9-_]{1,64}`. Smithy: `CreateConnectionFunction.Name` -> `FunctionName` @length 1..64, @pattern `^[a-zA-Z0-9-_]{1,64}$`.
Emulator: `ValidationException`, pattern anchored.
Why/Fix: as Cause 1.
Traces: cloudfront-connection-function-name-and-code-length-edges#task#1 (also cloudfront-connection-function-name-pattern-edge#task#1).

Cause 3 of 10: CreateConnectionFunction, second length edge.
AWS: 400 `MalformedXML` (message already agrees).
Emulator: `ValidationException`.
Fix: as Cause 1 (code only).
Traces: cloudfront-connection-function-name-and-code-length-edges#task#2.

Cause 4 of 10: PublishConnectionFunction, Id past its length bound.
AWS: 400 `MalformedXML`. Smithy: `PublishConnectionFunction.Id` -> `ResourceId` @length 1..64, httpLabel.
Emulator: `ValidationException`.
Traces: cloudfront-connection-function-publish-id-length-edge#task#1.

Cause 5 of 10: CreateKeyValueStore, Name over-long and illegal.
AWS: 400 `MalformedXML` with the unanchored pattern. Smithy: `CreateKeyValueStore.Name` -> `KeyValueStoreName` @length 1..64, @pattern `^[a-zA-Z0-9-_]{1,64}$`.
Emulator: `ValidationException`, anchored pattern.
Traces: cloudfront-create-key-value-store-name-and-comment-length-edges#task#1 (also kvs-create-name-pattern-edge#task#1).

Cause 6 of 10: CreateKeyValueStore, Comment length edge.
AWS: 400 `MalformedXML`. Smithy: `Comment` -> `KeyValueStoreComment` @length 0..128.
Emulator: `ValidationException`.
Traces: cloudfront-create-key-value-store-name-and-comment-length-edges#task#2.

Cause 7 of 10: DeleteConnectionFunction, Id past its length bound.
AWS: 400 `MalformedXML`.
Emulator: `ValidationException`.
Traces: cloudfront-delete-connection-function-id-length-edge#task#1.

Cause 8 of 10: TestConnectionFunction, Id / ConnectionObject length edges.
AWS: 400 `MalformedXML`. Smithy: `Id` @length 1..64; `ConnectionObject` -> `FunctionEventObject` @length 0..40960.
Emulator: `ValidationException`.
Traces: cloudfront-test-connection-function-length-edges#task#2 (also #task#4).

Cause 9 of 10: UpdateConnectionFunction, Id length edge.
AWS: 400 `MalformedXML`.
Emulator: `ValidationException`.
Traces: cloudfront-update-connection-function-length-edges#task#2 (also #task#4).

Cause 10 of 10: UpdateKeyValueStore, Comment length edge.
AWS: 400 `MalformedXML`. Smithy: `UpdateKeyValueStore.Comment` @length 0..128.
Emulator: `ValidationException`.
Traces: kvs-update-argument-refusals#task#4 (also kvs-update-length-edges#task#4).

Related but not the same defect: open issue 20261023T150809Z-cloudfront-keyvaluestore-keyvaluestore-refusals-answer-unknownservice-instead-of-resourcenotfoundexception-and.md concerns the cloudfront-keyvaluestore DATA plane, not these control-plane refusals.

## Evidence
Replay of trace set simparity-wire-aws-v1 (260 fixtures, 1829 steps). Representative cluster: service=cloudfront|CreateAnycastIpList|status=400->400 at cloudfront-anycast-ip-list-create-name-pattern-edge#task#2 —
  expected $.ErrorResponse.Error.Code = 'MalformedXML', actual 'ValidationException'
  expected $.ErrorResponse.Error.Message = "1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9-_]{1,64}"
  actual   "... Member must satisfy regular expression pattern: ^[a-zA-Z0-9-_]{1,64}$"
Status matches (400) in every cluster; only Error.Code (all 10 causes) and the pattern text (causes 1, 2, 5) diverge.
Other clusters, same shape: CreateConnectionFunction (x2), PublishConnectionFunction, CreateKeyValueStore (x2), DeleteConnectionFunction, TestConnectionFunction, UpdateConnectionFunction, UpdateKeyValueStore.
Smithy model: services/service-com-amazonaws-cloudfront-cloudfront2020-05-31 — none of these operations model a `ValidationException`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay the wire corpus (replay_wire_corpus) and inspect the clusters keyed service=cloudfront|<op>|status=400->400|keys=$.ErrorResponse.Error.Code[,$.ErrorResponse.Error.Message].
3. Or directly: POST /2020-05-31/anycast-ip-list with Name='sim2real-probe-cf-aipname-acb525f7.bad' and IpCount=3. Observe 400 with Error.Code=ValidationException and an anchored pattern in Error.Message; AWS answers Error.Code=MalformedXML with the pattern printed unanchored.
4. Repeat for the fixture steps named under Traces (e.g. PUT /2020-05-31/key-value-store/{Name} with an over-long Comment).
