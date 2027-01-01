Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-untag-resource-tag-key-pattern
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-untag-resource-tag-key-pattern
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|UntagResource|4xx->2xx|$
Issue-Key: synthetics|UntagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: synthetics|UntagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# Synthetics UntagResource accepts reserved aws: tag keys with 200

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
Cause 1 of 1 - UntagResource does not reject tag keys in the reserved aws: namespace; it returns a success response instead of the 400.
AWS: Smithy: UntagResource http DELETE /tags/{ResourceArn}; TagKeys is a required @httpQuery("tagKeys") list targeting TagKeyList (@length 1..50) whose member TagKey carries @pattern "^(?!aws:)[a-zA-Z+-=._:/]+$" - the negative lookahead makes any key beginning with aws: invalid; the operation models BadRequestException (httpError 400). A request asking to remove such a key is refused with 400 and the body {"Message": "Invalid tag key. Customers cannot remove tag keys starting with aws: (case insensitive)"} with the error type on x-amzn-errortype. That message is entirely fixed text - it has no variable parts, and per its own wording the check is case-insensitive, so AWS:, Aws: and aws: are all refused.
Emulator: answers 200 with an empty JSON body ({}) and no x-amzn-errortype header; the reserved key is silently treated as an ordinary untag request.
Why: a caller that tries to strip an aws:-prefixed tag is told it succeeded. It then believes the reserved tag is gone while the service's tag state still carries it, so the next ListTagsForResource contradicts the 200 it just got - and the guard that stops a client from mutating the reserved namespace never fires anywhere in the emulator.
Fix: UntagResource's input validation in the synthetics service crate - apply the TagKey pattern (case-insensitive aws: prefix check) to every entry of the tagKeys query list before touching tag state, and raise the 400 with the fixed message above.
Traces: synthetics-untag-resource-tag-key-pattern#task#2, synthetics-untag-resource-tag-key-pattern#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 1 mismatch cluster covering 2 steps:

synthetics-untag-resource-tag-key-pattern#task#2 (UntagResource)
  status: expected 400, got 200
  $: empty_body - expected {'Message': 'Invalid tag key. Customers cannot remove tag keys starting with aws: (case insensitive)'}, got {}
  $headers.x-amzn-errortype: expected (shaped, BadRequestException), got None
  (also affects synthetics-untag-resource-tag-key-pattern#task#3)

Model evidence (services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json): TagKeyList member TagKey @pattern ^(?!aws:)[a-zA-Z+-=._:/]+$, @length 1..128; UntagResource errors include BadRequestException (httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Create a synthetics canary or group and call DELETE /tags/<its arn>?tagKeys=aws:anything (and a differently-cased variant such as AWS:anything).
3. The emulator answers 200 with an empty body; AWS answers 400 with Message 'Invalid tag key. Customers cannot remove tag keys starting with aws: (case insensitive)'.
