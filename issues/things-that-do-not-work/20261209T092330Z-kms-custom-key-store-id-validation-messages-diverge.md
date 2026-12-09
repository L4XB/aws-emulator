Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms.connect-custom-key-store-id-length-bounds kms.create-custom-key-store-cluster-id-length-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms.connect-custom-key-store-id-length-bounds|run#9|AssertionError|assert empty == (
Issue-Key: kms.create-custom-key-store-cluster-id-length-bounds|run#8|AssertionError|assert got == ("ValidationException", _pattern_and_length(short, "greater than or equal to 19")), (
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# kms custom-key-store id validation messages diverge: the empty CustomKeyStoreId omits its pattern violation, and CloudHsmClusterId orders/spells its pattern violation wrongly (2 causes)

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ConnectCustomKeyStore

## Description
Two net-new root causes in how the custom-key-store operations word their constraint-violation messages. Both are `ValidationException` bodies whose code and status are right and whose TEXT diverges.

Cause 1 of 2: ConnectCustomKeyStore with an EMPTY `CustomKeyStoreId` reports only the minimum-length violation; AWS reports the pattern violation as well, as TWO errors.
AWS: Smithy — `ConnectCustomKeyStore.CustomKeyStoreId` targets `com.amazonaws.kms#CustomKeyStoreIdType`, `@length(min: 1, max: 64)`. The model carries no `@pattern`, so the pattern rule here is recorded behavior only: AWS's front door additionally enforces `^\p{ASCII}+$` on this member and reports BOTH violations for `""`, pattern first, in the standard aggregate form:
  `2 validation errors detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\p{ASCII}+$; Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1`
The fixed text is `<n> validation error(s) detected: `, `Value '`, `' at '`, `' failed to satisfy constraint: Member must satisfy regular expression pattern: `, `Member must have length greater than or equal to `, and the `; ` separator; the variable parts are the count, the offending value, the member name `customKeyStoreId`, the pattern and the bound. (The same request's sibling cases are served correctly: a 64-character id reaches the lookup and is answered `CustomKeyStoreNotFoundException` with an empty message, and a 65-character id is refused with the single `Member must have length less than or equal to 64` violation — both asserted and passing.)
Emulator: one violation only — `1 validation error detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1`. The pattern rule is not applied to this member at all, so the count is `1` instead of `2` and the pattern clause is absent.
Why: a client that parses the aggregate message (counting violations, or matching on the pattern clause to report which rule a value broke) is told the value broke one rule when it broke two, and is never told the ASCII rule exists.
Fix: the input validation for this member — `CustomKeyStoreId` needs the ASCII pattern rule beside its length rule, and the aggregate-message builder must emit the violations in AWS's order (pattern before length) with the correct count.
Traces: kms.connect-custom-key-store-id-length-bounds (fails at line 53 of the check). Component: the ConnectCustomKeyStore handler's input validation in services/service-com-amazonaws-kms-trentservice/src/ops/connect_custom_key_store.rs and the shared constraint-message builder it uses.

Cause 2 of 2: CreateCustomKeyStore's `CloudHsmClusterId` aggregate message puts the LENGTH violation before the PATTERN violation and quotes the pattern with its `^`/`$` anchors.
AWS: Smithy — `CreateCustomKeyStore.CloudHsmClusterId` targets `com.amazonaws.kms#CloudHsmClusterIdType`, `@length(min: 19, max: 24)` and `@pattern("^cluster-[2-7a-zA-Z]{11,16}$")`. For an 18-character value AWS reports both violations, PATTERN FIRST, and quotes the pattern WITHOUT the anchors:
  `2 validation errors detected: Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}; Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19`
and for a 25-character value the same ordering with `Member must have length less than or equal to 24`. Fixed text as in cause 1; variable parts are the offending value, the member name `cloudHsmClusterId`, and the bound. (The in-range cases pass: 19- and 24-character ids reach the cluster lookup and are answered `CloudHsmClusterNotFoundException` with an empty message.)
Emulator: the two violations are emitted in the opposite order and the pattern is quoted with its anchors:
  `2 validation errors detected: Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19; Value '<value>' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^cluster-[2-7a-zA-Z]{11,16}$`
Why: both the ordering and the pattern spelling are part of the message a client reads. A client that reports the first violation to a user names the wrong rule, and one that echoes or compares the quoted pattern sees `^cluster-...$` where AWS prints `cluster-...` — so the ASCII text of the refusal does not match AWS's for any value that breaks both rules.
Fix: the shared constraint-violation message builder — violations must be ordered pattern-then-length, and the pattern must be rendered with the leading `^` and trailing `$` stripped, the way AWS prints it. This is a cross-cutting formatter, not a per-operation fix: the ordering and the anchor-stripping belong wherever the aggregate `N validation errors detected: ...` text is composed.
Traces: kms.create-custom-key-store-cluster-id-length-bounds (fails at line 68 of the check). Component: the CreateCustomKeyStore handler's input validation in services/service-com-amazonaws-kms-trentservice/src/ops/create_custom_key_store.rs and the shared constraint-message builder.

## Evidence
Cause 1 — ConnectCustomKeyStore(CustomKeyStoreId="") with client-side parameter validation disabled:
  expected: ("ValidationException",
    "2 validation errors detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\p{ASCII}+$; Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1")
  actual:   ("ValidationException",
    "1 validation error detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1")
  Failing assertion (line 53): "an empty id must fail the pattern and the minimum length, got ('ValidationException', \"1 validation error detected: Value '' at 'customKeyStoreId' failed to satisfy constraint: Member must have length greater than or equal to 1\")"
  Sibling cases in the same check that PASS: a 64-char id -> ("CustomKeyStoreNotFoundException", ""); a 65-char id -> the single "Member must have length less than or equal to 64" violation.

Cause 2 — CreateCustomKeyStore(CustomKeyStoreName=<name>, CloudHsmClusterId="cluster-bcdefghjkm" (18 chars), TrustAnchorCertificate=<pem>, KeyStorePassword=<pw>):
  expected: ("ValidationException",
    "2 validation errors detected: Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: cluster-[2-7a-zA-Z]{11,16}; Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19")
  actual:   ("ValidationException",
    "2 validation errors detected: Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must have length greater than or equal to 19; Value 'cluster-bcdefghjkm' at 'cloudHsmClusterId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^cluster-[2-7a-zA-Z]{11,16}$")
  Two divergences in one message: the clause ORDER is reversed, and the pattern is printed as ^cluster-[2-7a-zA-Z]{11,16}$ where AWS prints cluster-[2-7a-zA-Z]{11,16}.
  Failing assertion (line 68) as quoted above. The same inversion applies to the 25-character case ("less than or equal to 24"), which the check reaches next.
  Sibling cases in the same check that PASS: 19- and 24-character ids -> ("CloudHsmClusterNotFoundException", "").
Model facts used: smithy_query shape CustomKeyStoreIdType -> {length: {min: 1, max: 64}} (no pattern in the model); CloudHsmClusterIdType -> {length: {min: 19, max: 24}, pattern: "^cluster-[2-7a-zA-Z]{11,16}$"}.

## Steps to Reproduce
Cause 1:
1. Build a KMS client with botocore parameter_validation disabled (so the empty string reaches the wire).
2. kms:ConnectCustomKeyStore(CustomKeyStoreId="").
3. Read Error.Code/Error.Message: the message says "1 validation error detected" and names only the minimum-length constraint; AWS says "2 validation errors detected" and names the pattern ^\p{ASCII}+$ first.

Cause 2:
1. Same client (parameter validation disabled).
2. kms:CreateCustomKeyStore(CustomKeyStoreName=<any unused name>, CloudHsmClusterId="cluster-bcdefghjkm" (18 chars), TrustAnchorCertificate=<any PEM>, KeyStorePassword="kmsuser7pw").
3. Read Error.Message: the length clause comes first and the pattern is quoted with ^...$; AWS puts the pattern clause first and quotes it without the anchors.
4. Repeat with CloudHsmClusterId="cluster-bcdefghjkmnpqrstu" (25 chars) for the maximum-length variant of the same inversion.
