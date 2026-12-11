Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.describe-certificate-invalid-arn-rejected acm.describe-certificate-malformed-arn-rejected acm.op-contract-describeCertificate acm.op-contract-listTagsForCertificate acm.tag-resource-invalid-key-on-acme-resource-rejected acm.tag-resource-unicode-value-round-trip
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|DescribeCertificate|ValidationException
Issue-Key: acm.describe-certificate-malformed-arn-rejected|run#11|AssertionError|assert message == expected_message, f"expected message {expected_message!r}, got {message!r}"
Issue-Key: acm.op-contract-describeCertificate|run#27|AssertionError|assert message == "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression patt
Issue-Key: acm.op-contract-listTagsForCertificate|run#13|AssertionError|assert message == "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression patt
Issue-Key: acm.tag-resource-invalid-key-on-acme-resource-rejected|run#7|AssertionError|assert message == expected, f"expected {expected!r}, got {message!r}"
Issue-Key: acm|TagResource|ValidationException
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 31137a6510753b1cb8ab276d2f7d77b0696be59c

# ACM constraint-violation ValidationException still echoes the rejected value: "Value '<v>' at '<path>'" instead of AWS's "Value of the input at '<path>'" (1 cause)

> _Note: this issue was identified against the code base at commit `31137a6510753b1cb8ab276d2f7d77b0696be59c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificate

## Description
Cause 1 of 1: ACM's shared constraint-violation ValidationException message interpolates the rejected request value into the message, where real ACM redacts it and says "Value of the input at '<member path>'". The divergence is in the one shared message builder, so it shows up on every member whose @pattern is enforced — the top-level `certificateArn` (DescribeCertificate, ListTagsForCertificate) and the nested tag members `tags.N.member.key` / `tags.N.member.value` (TagResource).

AWS: Smithy `com.amazonaws.acm#Arn` — @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$ ; `com.amazonaws.acm#TagKey` @length 1..128 and `com.amazonaws.acm#TagValue` @length 0..256, both @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ ; DescribeCertificateRequest.CertificateArn targets Arn (required). The error class is the service-common ValidationException at HTTP 400. Recorded behavior (the message rule, not one run's values): the body is exactly
  `N validation error detected: Value of the input at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern WITHOUT the model's ^...$ anchors>`
Fixed text: "<N> validation error detected: Value of the input at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts taken from the REQUEST SHAPE (not from the submitted value): the violation count N, the lowerCamel member path (`certificateArn`, `tags.1.member.key`, `tags.1.member.value` — the list index is 1-based) and the member's modeled pattern with the anchors stripped. The submitted value appears NOWHERE in the message.

Emulator: the same four paths answer 400 ValidationException (status and code are correct) with the submitted value spliced in and the "of the input" clause dropped:
  - `1 validation error detected: Value 'not-a-valid-certificate-arn-value-00000000000000' at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*`
  - same shape for `this-is-definitely-not-an-arn` and `not-an-acm-arn-0123456789` on DescribeCertificate and ListTagsForCertificate,
  - `1 validation error detected: Value 'invalid#key!' at 'tags.1.member.key' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)`,
  - `1 validation error detected: Value 'rocket-\U0001F680-emoji' at 'tags.1.member.value' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)`.
The pattern is now quoted unanchored (correct) and the member paths and counts are correct — only the value-echo / "of the input" clause still diverges. Open issue 20261022T143245Z-acm-certificate-representation-dns-validation-and-error-message.md, Cause 7, records the same rule from three OTHER members (idempotencyToken, resourceArn, tags length) and is still open; it does not carry these six checks' replay keys, and its anchored-pattern half now passes while the value-echo half does not, so this cause is filed on its own evidence.

Why: a client or test that matches ACM's validation envelope byte-for-byte (the documented and recorded text) never matches, so ARN-format and tag-charset refusals are misclassified or reported as unknown errors; and echoing the submitted value leaks request content — a tag value or an identifier a caller considers private — into error bodies and into every log that captures them, which real ACM deliberately does not do.

Fix: the shared constraint-violation message builder for this service's ValidationException in the ACM service crate (the request-validation layer that formats @pattern failures for both top-level members and nested map/list members) — render "Value of the input at '<path>'" and never interpolate the submitted value. The call sites are DescribeCertificate's and ListTagsForCertificate's CertificateArn validation and TagResource's Tags key/value validation.

Traces: acm.describe-certificate-invalid-arn-rejected, acm.describe-certificate-malformed-arn-rejected, acm.op-contract-describeCertificate, acm.op-contract-listTagsForCertificate (certificateArn); acm.tag-resource-invalid-key-on-acme-resource-rejected (tags.1.member.key); acm.tag-resource-unicode-value-round-trip (tags.1.member.value).

## Evidence
Cause 1 — all six checks assert the exact ACM ValidationException message and fail only on the value-echo clause:
- acm.describe-certificate-invalid-arn-rejected: expected "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\\w+=/,.@-]+:acm:[\\w+=/,.@-]*:[0-9]+:[\\w+=,.@-]+(/[\\w+=,.@-]+)*", got "1 validation error detected: Value 'not-a-valid-certificate-arn-value-00000000000000' at 'certificateArn' failed to satisfy constraint: ..." (code ValidationException, correct).
- acm.describe-certificate-malformed-arn-rejected: same expected string; got "... Value 'this-is-definitely-not-an-arn' at 'certificateArn' ...".
- acm.op-contract-describeCertificate: same expected string; got "... Value 'not-an-acm-arn-0123456789' at 'certificateArn' ...".
- acm.op-contract-listTagsForCertificate: same expected string on list_tags_for_certificate(CertificateArn='not-an-acm-arn-0123456789'); got "... Value 'not-an-acm-arn-0123456789' at 'certificateArn' ...".
- acm.tag-resource-invalid-key-on-acme-resource-rejected: expected "1 validation error detected: Value of the input at 'tags.1.member.key' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)", got "... Value 'invalid#key!' at 'tags.1.member.key' ...".
- acm.tag-resource-unicode-value-round-trip: expected the same envelope on 'tags.1.member.value', got "... Value 'rocket-\U0001F680-emoji' at 'tags.1.member.value' ...".
In every case the HTTP status (400) and the error code (ValidationException) match, the unanchored pattern text matches, the member path and the count match; only the "Value of the input at" clause diverges. The emulator also correctly persists nothing for the rejected tag calls (the post-reject ListTagsForResource assertions passed before the message assertion was reached in the unicode check, and the value-echo assertion is the sole failure in the invalid-key check).
Smithy citations (com-amazonaws-acm-certificatemanager): Arn @length 20..2048 @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$ ; TagKey @length 1..128 @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$ ; TagValue @length ..256 same pattern; DescribeCertificateRequest.CertificateArn -> Arn, required.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. acm.describe_certificate(CertificateArn='not-an-acm-arn-0123456789') — a 20+ char non-ARN so botocore's client-side length check lets it reach the service. Read Error.Message: it contains "Value 'not-an-acm-arn-0123456789' at 'certificateArn'" where AWS returns "Value of the input at 'certificateArn'".
3. acm.list_tags_for_certificate(CertificateArn='not-an-acm-arn-0123456789') — same divergence.
4. acm.create_acme_endpoint(AuthorizationBehavior='PRE_APPROVED', CertificateAuthority={'PublicCertificateAuthority': {}}, Contact='NOT_REQUIRED'), wait for ACTIVE, then acm.tag_resource(ResourceArn=<endpoint arn>, Tags=[{'Key': 'invalid#key!', 'Value': 'x'}]) — Error.Message echoes the key at 'tags.1.member.key'.
5. acm.tag_resource(ResourceArn=<endpoint arn>, Tags=[{'Key': 'sim2real-bad-tag', 'Value': 'rocket-\U0001F680-emoji'}]) — Error.Message echoes the value at 'tags.1.member.value'.
6. Re-replay the six checks in trace_ids.
