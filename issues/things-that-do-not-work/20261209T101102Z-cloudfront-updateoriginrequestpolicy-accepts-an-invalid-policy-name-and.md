Issue-Source: trace-sweep-divergence
Issue-Trace: origin-request-policy-update-invalid-name-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: origin-request-policy-update-invalid-name-refused
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|UpdateOriginRequestPolicy|4xx->2xx|$.ErrorResponse
Issue-Key: cloudfront|UpdateOriginRequestPolicy|4xx->2xx|status
Issue-Key: cloudfront|GetOriginRequestPolicyConfig|2xx->2xx|$.OriginRequestPolicyConfig.Name
Issue-Key: cloudfront|UpdateOriginRequestPolicy|2xx->4xx|$.OriginRequestPolicy
Issue-Key: cloudfront|UpdateOriginRequestPolicy|2xx->4xx|$headers.etag
Issue-Key: cloudfront|UpdateOriginRequestPolicy|2xx->4xx|status
Issue-Key: cloudfront|GetOriginRequestPolicyConfig|2xx->2xx|$.OriginRequestPolicyConfig.Comment
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# CloudFront UpdateOriginRequestPolicy accepts an invalid policy name and corrupts the policy

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateOriginRequestPolicy

## Description
UpdateOriginRequestPolicy does not validate the policy Name, so a rename AWS refuses is committed instead. The committed bad name then poisons the rest of the fixture: the readback shows it, the next conditional update fails its precondition because the version moved on, and the final readback shows neither the original nor the intended config. One missing validation plus its three state knock-ons. 4 net-new causes.

Cause 1 of 4: the invalid rename is accepted.
AWS: 400 with `Error.Type` = `Sender`, `Error.Code` = `InvalidArgument`, message `The parameter Name contains characters other than alphanumericals, dashes, and underscores.` — entirely fixed text naming the parameter. Smithy: `OriginRequestPolicyConfig.Name` is required (doc "A unique name to identify the origin request policy") and `UpdateOriginRequestPolicy` models `InvalidArgument` @httpError 400; the admissible character set is recorded behavior.
Emulator: 200 — the rename is applied with a name containing spaces and punctuation.
Why: a client gets a false success and the account now holds a policy with a name AWS would never have accepted; any later round trip through a real AWS endpoint, or any consumer that assumes the documented character set, breaks.
Fix: UpdateOriginRequestPolicy's input validation — reject a Name outside the alphanumeric/dash/underscore set before writing state (CreateOriginRequestPolicy's equivalent check is the model).
Traces: origin-request-policy-update-invalid-name-refused#task#2.

Cause 2 of 4: the readback shows the rejected name.
AWS: 200 with `OriginRequestPolicyConfig.Name` still the last accepted name.
Emulator: 200 with the invalid name that Cause 1 committed.
Why: a client confirming that its bad rename was refused sees it in place.
Fix: follows from Cause 1 (reject before mutating state).
Traces: origin-request-policy-update-invalid-name-refused#task#3.

Cause 3 of 4: the next, valid conditional update is refused.
AWS: 200 with the renamed `OriginRequestPolicy` payload and a fresh `ETag`.
Emulator: 412 with no payload and no ETag — the ETag the client holds was invalidated by the write of Cause 1.
Why: the client's legitimate read-modify-write cycle cannot complete.
Fix: follows from Cause 1.
Traces: origin-request-policy-update-invalid-name-refused#task#4.

Cause 4 of 4: the final readback shows neither the intended nor the original config.
AWS: 200 with the Comment and Name of the accepted update.
Emulator: 200 with the original Comment and the invalid Name — the state diverged two steps earlier and never recovers.
Fix: follows from Cause 1.
Traces: origin-request-policy-update-invalid-name-refused#task#5.

## Evidence
Replay of simparity-wire-aws-v1, fixture origin-request-policy-update-invalid-name-refused (expected -> actual):
- task#2 UpdateOriginRequestPolicy: status 400 -> 200; ErrorResponse {Error:{Type:'Sender',Code:'InvalidArgument',Message:'The parameter Name contains characters other than alphanumericals, dashes, and underscores.'}} -> absent.
- task#3 GetOriginRequestPolicyConfig: $.OriginRequestPolicyConfig.Name <valid name> -> '<valid name> bad name!' (the refused value, committed).
- task#4 UpdateOriginRequestPolicy: status 200 -> 412; $.OriginRequestPolicy and $headers.etag missing.
- task#5 GetOriginRequestPolicyConfig: Comment 'renamed' -> 'first'; Name <renamed> -> '<valid name> bad name!'.
Smithy: UpdateOriginRequestPolicy models InvalidArgument @400; OriginRequestPolicyConfig.Name required.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Create an origin request policy, then PUT /2020-05-31/origin-request-policy/{Id} with a Name containing a space and an exclamation mark: emulator answers 200; AWS answers 400 InvalidArgument 'The parameter Name contains characters other than alphanumericals, dashes, and underscores.'
3. GET /2020-05-31/origin-request-policy/{Id}/config: the invalid name is present.
4. PUT again with a valid rename using the ETag read before step 2: emulator answers 412.
5. Re-replay the fixture steps under Traces.
