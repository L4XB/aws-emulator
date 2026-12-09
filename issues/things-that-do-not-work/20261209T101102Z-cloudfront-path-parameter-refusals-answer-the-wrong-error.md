Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-delete-connection-function-id-length-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-delete-connection-function-id-length-edge cloudfront-test-connection-function-length-edges cloudfront-update-connection-function-length-edges kvs-delete-name-length-edge kvs-delete-name-pattern-edge kvs-describe-name-length-edge kvs-describe-name-pattern-edge kvs-update-length-edges kvs-update-name-pattern-edge kvs-update-argument-refusals cloudfront-create-distribution-tenant-name-and-on-domain-takeover-edges
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|DeleteConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|DeleteConnectionFunction|4xx->4xx|status
Issue-Key: cloudfront|TestConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|TestConnectionFunction|4xx->4xx|status
Issue-Key: cloudfront|UpdateConnectionFunction|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateConnectionFunction|4xx->4xx|status
Issue-Key: cloudfront|DeleteKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|DeleteKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|DeleteKeyValueStore|4xx->4xx|status
Issue-Key: cloudfront|DescribeKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|DescribeKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|DescribeKeyValueStore|4xx->4xx|status
Issue-Key: cloudfront|UpdateKeyValueStore|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudfront|UpdateKeyValueStore|4xx->4xx|status
Issue-Key: cloudfront|CreateDistributionTenant|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: cloudfront|CreateDistributionTenant|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261209T101102Z-cloudfront-constraint-violations-answer-validationexception-with-an-anchored.md
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront path-parameter refusals answer the wrong error class for invalid identifiers and names

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteConnectionFunction

## Description
When a CloudFront request carries an identifier or name that is syntactically wrong, the emulator picks a different error class than AWS: for connection-function identifiers it answers 404 `EntityNotFound` where AWS answers 400 `InvalidArgument`; for KeyValueStore names it answers 400 `ValidationException` where AWS answers 404 `EntityNotFound` (reads/updates/deletes) or 400 `InvalidArgument` (argument refusals); for a distribution-tenant Name it answers the generic constraint envelope where AWS answers a dedicated `InvalidArgument` sentence. 8 net-new causes, one error-class decision each.

Cause 1 of 8: DeleteConnectionFunction with a malformed identifier.
AWS: 400, `Error.Code` = `InvalidArgument`, `Error.Type` = `Sender`, message `Invalid parameter received. identifier` — fixed text `Invalid parameter received.` plus the offending parameter name (`identifier`). Smithy: DeleteConnectionFunction models both `InvalidArgument` (400) and `EntityNotFound` (404), so the choice between them is the behavior; recorded behavior is that a malformed identifier is refused as a bad argument BEFORE any lookup.
Emulator: 404 with `Error.Code` = `EntityNotFound` and message `The specified connection function does not exist.`
Why: a client that distinguishes "you sent nonsense" from "it is gone" retries or creates the resource on a 404, and never surfaces the real argument error.
Fix: the operation's input validation / identifier parsing, which must refuse a malformed identifier before the state lookup.
Traces: cloudfront-delete-connection-function-id-length-edge#task#2.

Cause 2 of 8: TestConnectionFunction with a malformed identifier.
AWS: 400 `InvalidArgument`, `Invalid parameter received. identifier`.
Emulator: 404 `EntityNotFound`, `The specified connection function does not exist.`
Fix/Why: as Cause 1.
Traces: cloudfront-test-connection-function-length-edges#task#3.

Cause 3 of 8: UpdateConnectionFunction with a malformed identifier.
AWS: 400 `InvalidArgument`, `Invalid parameter received. identifier`.
Emulator: 404 `EntityNotFound`, `The specified connection function does not exist.`
Traces: cloudfront-update-connection-function-length-edges#task#3.

Cause 4 of 8: DeleteKeyValueStore with a Name longer than 64 characters.
AWS: 404, `Error.Code` = `EntityNotFound`, message `The specified KeyValueStore does not exist.` (fixed text, no variable part). Smithy: `DeleteKeyValueStore.Name` is an httpLabel with @length 1..64 / @pattern `^[a-zA-Z0-9-_]{1,64}$`, and the op models `EntityNotFound` (404); recorded behavior is that AWS does not apply the label constraint as a 400 here — an unusable name is simply an absent store.
Emulator: 400 `ValidationException` with the `2 validation errors detected: ...` envelope.
Why: a caller deleting a store it believes absent gets a client-validation failure instead of the modeled not-found, so idempotent teardown paths break.
Fix: the KeyValueStore path-label handling — drop the length/pattern pre-check on `{Name}` for read/update/delete and fall through to the not-found path.
Traces: kvs-delete-name-length-edge#task#1 (also kvs-delete-name-pattern-edge#task#1).

Cause 5 of 8: DescribeKeyValueStore with an over-long / illegal Name.
AWS: 404 `EntityNotFound`, `The specified KeyValueStore does not exist.`
Emulator: 400 `ValidationException`.
Traces: kvs-describe-name-length-edge#task#1 (also kvs-describe-name-pattern-edge#task#1).

Cause 6 of 8: UpdateKeyValueStore with an over-long / illegal Name.
AWS: 404 `EntityNotFound`, `The specified KeyValueStore does not exist.`
Emulator: 400 `ValidationException`.
Traces: kvs-update-length-edges#task#3 (also kvs-update-name-pattern-edge#task#1).

Cause 7 of 8: UpdateKeyValueStore argument refusal for a Name containing an illegal character.
AWS: 400, `Error.Code` = `InvalidArgument`, message `Invalid parameter received.` (fixed text only). Smithy: `UpdateKeyValueStore` models `InvalidArgument` (400); it models no `ValidationException`.
Emulator: 400 `ValidationException` with the `1 validation error detected: ... regular expression pattern: ^[a-zA-Z0-9-_]{1,64}$` envelope.
Traces: kvs-update-argument-refusals#task#3.

Cause 8 of 8: CreateDistributionTenant with a Name whose form is invalid.
AWS: 400, `Error.Code` = `InvalidArgument`, message `Name format is invalid` (fixed text, no variable part). Smithy: CreateDistributionTenant models `InvalidArgument` (400) and no `ValidationException`.
Emulator: 400 `ValidationException` with `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9-.]{1,126}[a-zA-Z0-9]$`.
Why: the modeled error a tenant-provisioning client catches never arrives.
Fix: CreateDistributionTenant's name validation — raise `InvalidArgument`/`Name format is invalid` instead of the generic constraint envelope.
Traces: cloudfront-create-distribution-tenant-name-and-on-domain-takeover-edges#task#2 (also #task#3, #task#4).

## Evidence
Replay of simparity-wire-aws-v1. Clusters (expected -> actual):
- cloudfront-delete-connection-function-id-length-edge#task#2: status 400 -> 404; Code 'InvalidArgument' -> 'EntityNotFound'; Message 'Invalid parameter received. identifier' -> 'The specified connection function does not exist.'
- cloudfront-test-connection-function-length-edges#task#3: identical shape (TestConnectionFunction).
- cloudfront-update-connection-function-length-edges#task#3: identical shape (UpdateConnectionFunction).
- kvs-delete-name-length-edge#task#1: status 404 -> 400; Code 'EntityNotFound' -> 'ValidationException'; Message 'The specified KeyValueStore does not exist.' -> "2 validation errors detected: ... pattern: ^[a-zA-Z0-9-_]{1,64}$".
- kvs-describe-name-length-edge#task#1 and kvs-update-length-edges#task#3: identical shape (DescribeKeyValueStore / UpdateKeyValueStore).
- kvs-update-argument-refusals#task#3: Code 'InvalidArgument' -> 'ValidationException'; Message 'Invalid parameter received.' -> validation envelope.
- cloudfront-create-distribution-tenant-name-and-on-domain-takeover-edges#task#2: Code 'InvalidArgument' -> 'ValidationException'; Message 'Name format is invalid' -> validation envelope.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. DELETE /2020-05-31/connection-function/<65-char id> with an If-Match: emulator answers 404 EntityNotFound; AWS answers 400 InvalidArgument 'Invalid parameter received. identifier'.
3. GET /2020-05-31/key-value-store/<65-char name>: emulator answers 400 ValidationException; AWS answers 404 EntityNotFound 'The specified KeyValueStore does not exist.'
4. POST /2020-05-31/distribution-tenant with Name='-sim2real-probe-cfdt-a91e7f82': emulator answers the validation envelope; AWS answers 400 InvalidArgument 'Name format is invalid'.
5. Compare against the fixture steps listed under Traces.
