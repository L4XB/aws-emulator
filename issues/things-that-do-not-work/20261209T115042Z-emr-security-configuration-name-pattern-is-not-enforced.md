Issue-Source: trace-sweep-divergence
Issue-Trace: emr-security-configuration-name-character-range
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: emr-security-configuration-name-character-range
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr|CreateSecurityConfiguration|4xx->2xx|$.Message
Issue-Key: emr|CreateSecurityConfiguration|4xx->2xx|$.__type
Issue-Key: emr|CreateSecurityConfiguration|4xx->2xx|status
Issue-Key: emr|DescribeSecurityConfiguration|4xx->2xx|$.Message
Issue-Key: emr|DescribeSecurityConfiguration|4xx->2xx|$.__type
Issue-Key: emr|DescribeSecurityConfiguration|4xx->2xx|status
Issue-Commit: a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955

# EMR security-configuration name pattern is not enforced, so a control-character name is created and readable

> _Note: this issue was identified against the code base at commit `a13a75f09820eb6ccd8cb7fc3559c3b9fcad6955`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSecurityConfiguration

## Description
This issue bundles 2 net-new root causes reported under service token `emr` that share ONE fault: the `Name` member's character-range pattern is never enforced on the security-configuration plane, so a name containing a control character is accepted on the write path and then served on the read path, where AWS refuses both calls with HTTP 400.

Cause 1 of 2: CreateSecurityConfiguration accepts a Name outside the member's character range.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) CreateSecurityConfiguration(Name required, target XmlString, @length 0..10280, @pattern ^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$; SecurityConfiguration required) -> errors InternalServerException (500), InvalidRequestException (400). Recorded behavior: HTTP 400 with `__type` = `InvalidRequestException` and `Message` = `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*` — fixed text whose variable parts are the rejected name (as supplied in the request) and the lowercase member path `name`; note AWS reports the pattern WITHOUT the `^`/`$` anchors the model carries.
Emulator: HTTP 200 with no error members — the configuration is created under a name whose bytes AWS forbids (the probe's name carries U+001F).
Why: the name is the resource's identifier; admitting one outside the allowed character range creates a resource that cannot exist in AWS, so any client that attaches it to a cluster or stores it in configuration is building on state AWS would have refused, and the client never learns its name is malformed.
Fix: CreateSecurityConfiguration's `Name` pattern validation in the EMR crate's handler, before the configuration is inserted into state.
Traces: emr-security-configuration-name-character-range#task#3.

Cause 2 of 2: DescribeSecurityConfiguration serves the same out-of-range name instead of refusing it.
AWS: Smithy: DescribeSecurityConfiguration(Name required, same XmlString @pattern) -> InvalidRequestException (400). Recorded behavior: the read is refused with exactly the same HTTP 400 / `InvalidRequestException` / `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [...]` body — the member check runs on the read path too, before any lookup.
Emulator: HTTP 200 with no error members, returning the configuration it should never have stored.
Why: a caller can read back a resource AWS says cannot be named, so a probe that uses the read to confirm the write was rejected concludes the opposite; the pattern check is a request-level contract, not a storage-level one, and must hold even when nothing matching is stored.
Fix: DescribeSecurityConfiguration's `Name` validation in the EMR crate's handler, before the state lookup.
Traces: emr-security-configuration-name-character-range#task#4.

The same missing pattern check also appears for CreateSecurityConfiguration under the service token `elasticmapreduce` (fixture emr-security-configuration-name-charset); because an issue carries ONE service token, that cause is filed in the companion `elasticmapreduce` issue "EMR accepts four inputs AWS refuses with 400". Fixing the shared validation should close both.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (759 steps, 705 passed, 53 mismatched, score 92.9%, emulator_up true, bootstrap_signal false). Both clusters are net-new: empty `stub_path`, empty `owned_by`, and both carry `service` = `emr`.

1. emr-security-configuration-name-character-range#task#3 CreateSecurityConfiguration, expected 400 / actual 200: `status: expected 400, got 200`, `$.__type: missing (expected 'InvalidRequestException', got None)`, `$.Message: missing (expected "1 validation error detected: Value 'sim2real-probe-emr-sc-716cebb7\u001fb' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0020-\\uD7FF\\uE000-\\uFFFD\\uD800\\uDC00-\\uDBFF\\uDFFF\\r\\n\\t]*", got None)`; divergence_key service=emr|CreateSecurityConfiguration|status=400->200|keys=$.Message,$.__type,status.
2. emr-security-configuration-name-character-range#task#4 DescribeSecurityConfiguration, expected 400 / actual 200: identical body expectation and the same three diverging keys; divergence_key service=emr|DescribeSecurityConfiguration|status=400->200|keys=$.Message,$.__type,status.

`sim2real-probe-emr-sc-716cebb7\u001fb` is this run's probe name and fills the template's variable part; the requirement is that a `Name` containing a character outside the modeled range is refused with that sentence on both operations.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `emr`):
1. emr-security-configuration-name-character-range#task#3 — CreateSecurityConfiguration whose `Name` contains a control character (U+001F); assert HTTP 400, `__type` == `InvalidRequestException`, and `Message` == `1 validation error detected: Value '<name>' at 'name' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*` (unanchored pattern, lowercase `name`), and that no configuration is stored.
2. emr-security-configuration-name-character-range#task#4 — DescribeSecurityConfiguration for that same name; assert the identical HTTP 400 body rather than a 200 carrying the configuration.
