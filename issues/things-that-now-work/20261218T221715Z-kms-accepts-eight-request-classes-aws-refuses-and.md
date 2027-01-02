Issue-Source: trace-sweep-divergence
Issue-Trace: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused kms-create-key-malformed-policy-documents-refused kms-create-key-spec-origin-and-usage-refusals kms-list-retirable-grants-limit-and-marker-length-bounds kms-list-aliases-marker-pattern-edge kms-create-key-policy-counted-size-limit
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|CreateAlias|4xx->2xx|$
Issue-Key: kms|CreateAlias|4xx->2xx|status
Issue-Key: kms|ListAliases|2xx->2xx|$.AliasCount
Issue-Key: kms|ListAliases|2xx->2xx|$.Aliases[*]
Issue-Key: kms|CreateKey|4xx->2xx|$.__type
Issue-Key: kms|CreateKey|4xx->2xx|$.message
Issue-Key: kms|CreateKey|4xx->2xx|status
Issue-Key: kms|ListRetirableGrants|4xx->2xx|$.__type
Issue-Key: kms|ListRetirableGrants|4xx->2xx|$.message
Issue-Key: kms|ListRetirableGrants|4xx->2xx|status
Issue-Key: kms|ListAliases|2xx->4xx|$.AliasCount
Issue-Key: kms|ListAliases|2xx->4xx|$.Aliases
Issue-Key: kms|ListAliases|2xx->4xx|$.Truncated
Issue-Key: kms|ListAliases|2xx->4xx|status
Issue-Key: kms|CreateKey|2xx->4xx|$.KeyMetadata
Issue-Key: kms|CreateKey|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: d2976183c127a7710ee3211ded2502360ec14819

# KMS accepts eight request classes AWS refuses and refuses two AWS accepts

> _Note: this issue was identified against the code base at commit `d2976183c127a7710ee3211ded2502360ec14819`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAlias

## Description
SEVEN net-new root causes where the emulator's ACCEPT/REFUSE decision itself diverges: five requests AWS refuses are served 200, and two requests AWS accepts are refused 400. Unlike a message-text divergence these change the state the client ends up with.

Cause 1 of 7: CreateAlias accepts alias names AWS refuses — the reserved alias/aws/ prefix (case-insensitively) and names containing ':'.
AWS: Smithy: CreateAlias.AliasName targets AliasNameType @length(1..256) @pattern(^[a-zA-Z0-9:/_-]+$) and the operation models InvalidAliasNameException (client, 400) and NotAuthorizedException. The modeled pattern admits ':', but the service refuses a customer alias in the AWS-managed namespace with 400 and body {"__type":"NotAuthorizedException","Message":"The alias name for a customer managed CMK cannot begin with alias/aws/."} — entirely fixed text — and the recorded run shows the refusal applies to the case variants alias/AWS/... and alias/Aws/... as well, and that an alias name containing ':' is likewise refused rather than created (recorded behavior only for the case-insensitivity and the ':' rule).
Emulator: answers 200 with an EMPTY body for all three and creates the aliases.
Why: a client probing for reserved-namespace protection is told its alias was created; the account then holds aliases in the alias/aws/ namespace that AWS would never let it create, and a later real deployment of the same code fails where the emulator succeeded.
Fix: the CreateAlias handler's alias-name admission — the reserved-prefix check must be case-insensitive and run before creation, and ':' must be refused for alias names.
Traces: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#2 (also #task#3, #task#4).

Cause 2 of 7: ListAliases then reports those illegally-created aliases, so the account's alias projection diverges.
AWS: ListAliases returns only the aliases that exist; after the refused creates above, the probe key carries exactly ONE alias and AliasCount is 1.
Emulator: returns AliasCount 4 and three extra Aliases entries (the alias/AWS/..., alias/Aws/... and ...:y names from cause 1), and the step's poll never converges to 1.
Why: every alias-driven lookup (key resolution by alias, alias uniqueness checks, console-style listings) sees phantom aliases; this is the state consequence of cause 1 and must be re-replayed separately after it is fixed, since a handler-only fix that leaves already-created rows behind still diverges here.
Fix: same handler as cause 1 — nothing must be written to the alias state for a refused name.
Traces: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#6.

Cause 3 of 7: CreateKey accepts malformed policy documents and unsupported spec/origin/usage combinations.
AWS: Smithy: CreateKey.Policy targets PolicyType @length(1..131072) @pattern(^[\u0009\u000A\u000D\u0020-\u00FF]+$) and CreateKey models MalformedPolicyDocumentException (client, 400) and UnsupportedOperationException (client, 400). A policy whose statement omits a required element is refused 400 {"__type":"MalformedPolicyDocumentException","message":"Missing required field Resource"} — fixed text naming the missing policy element; the same cluster covers the spec/origin/usage refusals AWS returns for unsupported combinations.
Emulator: answers 200 and CREATES the key, with no __type and no message.
Why: a policy a real account would reject is stored and the key exists; the caller's error path is never exercised, and the key's effective policy is a document AWS would not accept.
Fix: the CreateKey handler's policy-document validation (structural required-element check before the key is created) and its key-spec/origin/usage admission.
Traces: kms-create-key-malformed-policy-documents-refused#task#3 (cluster also covers #task#6..#task#9 and kms-create-key-spec-origin-and-usage-refusals#task#1, #task#2).

Cause 4 of 7: a second malformed-policy shape is likewise accepted, reported only as the missing __type.
AWS: the same 400 MalformedPolicyDocumentException class as cause 3 for a differently-malformed document.
Emulator: 200, no __type.
Why/Fix: as cause 3, but a distinct malformation the structural check must also catch — a fix for cause 3's missing-field case alone leaves this step diverging.
Traces: kms-create-key-malformed-policy-documents-refused#task#4.

Cause 5 of 7: ListRetirableGrants accepts a RetiringPrincipal ARN that names no valid principal.
AWS: Smithy: ListRetirableGrants models InvalidArnException (client, 400); an ARN that is well-formed but does not refer to a valid principal is refused 400 {"__type":"InvalidArnException","message":"ARN does not refer to a valid principal: <the retiringPrincipal ARN from the request>"} — fixed text plus the ARN echoed from the request.
Emulator: answers 200 (an empty grant list), never consulting IAM for the principal.
Why: a caller cannot distinguish "this principal can retire nothing" from "this principal does not exist" — a typo in a role ARN silently yields an empty result instead of a refusal.
Fix: the ListRetirableGrants handler — resolve RetiringPrincipal before listing and raise InvalidArnException when it names no principal.
Traces: kms-list-retirable-grants-limit-and-marker-length-bounds#task#2.

Cause 6 of 7: ListAliases REFUSES a Marker value AWS accepts.
AWS: Smithy: ListAliases.Marker targets MarkerType @length(1..1024) @pattern(^[\u0020-\u00FF]*$); a marker at the edge of that pattern is accepted and the call answers 200 with {"Aliases": [], "AliasCount": 0, "Truncated": false} (an unknown-but-well-formed marker yields an empty page, not an error).
Emulator: answers 400 and serves no AliasCount/Aliases/Truncated at all.
Why: a paginating client that round-trips a legal marker is broken mid-pagination by a refusal AWS never gives.
Fix: the ListAliases marker validation/decoding — only reject markers outside the modeled length/pattern, and answer an empty page for a well-formed marker that matches nothing.
Traces: kms-list-aliases-marker-pattern-edge#task#4.

Cause 7 of 7: CreateKey REFUSES a policy that sits at the counted size limit.
AWS: Smithy: PolicyType @length(1..131072) — a policy document whose counted size is AT the limit is accepted; CreateKey answers 200 with full KeyMetadata (KeyManager CUSTOMER, KeySpec/CustomerMasterKeySpec SYMMETRIC_DEFAULT, Origin AWS_KMS, KeyState Enabled, KeyUsage ENCRYPT_DECRYPT, MultiRegion false, EncryptionAlgorithms [SYMMETRIC_DEFAULT], the request's Description).
Emulator: answers 400 and no KeyMetadata, so the boundary is enforced one character early (an off-by-one in how the policy's size is counted).
Why: policies generated at the documented maximum — the exact case tooling emits when it packs statements to the limit — cannot create a key at all.
Fix: the CreateKey policy size check — count the document the way the bound is defined so a value equal to the maximum is accepted.
Traces: kms-create-key-policy-counted-size-limit#task#1.

## Evidence
Cause 1 — kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#2 (verdict mismatch): status expected 400, got 200; body expected {'__type': 'NotAuthorizedException', 'Message': 'The alias name for a customer managed CMK cannot begin with alias/aws/.'}, got {} (empty). Cluster also covers #task#3 and #task#4.

Cause 2 — same fixture #task#6, ListAliases (verdict mismatch, 200 vs 200): $.AliasCount expected 1, got 4; $.Aliases carries three extra rows — alias/AWS/<probe-name>, alias/Aws/<probe-name> and alias/<probe-name>:y, each with a matching AliasArn and the same TargetKeyId — and the step's poll never reaches AliasCount 1 after 15 attempts.

Cause 3 — kms-create-key-malformed-policy-documents-refused#task#3: status expected 400, got 200; $.__type expected 'MalformedPolicyDocumentException', got None; $.message expected 'Missing required field Resource', got None. Cluster also covers #task#6, #task#7, #task#8, #task#9 and kms-create-key-spec-origin-and-usage-refusals#task#1, #task#2.

Cause 4 — kms-create-key-malformed-policy-documents-refused#task#4: status expected 400, got 200; $.__type expected 'MalformedPolicyDocumentException', got None.

Cause 5 — kms-list-retirable-grants-limit-and-marker-length-bounds#task#2: status expected 400, got 200; $.__type expected 'InvalidArnException', got None; $.message expected 'ARN does not refer to a valid principal: arn:aws:iam::<account>:role/<retiring-role-name>', got None (the account id and role name in the recorded message are values from the request, not part of the template).

Cause 6 — kms-list-aliases-marker-pattern-edge#task#4: status expected 200, got 400; $.AliasCount expected 0, $.Aliases expected [], $.Truncated expected False — all missing.

Cause 7 — kms-create-key-policy-counted-size-limit#task#1: status expected 200, got 400; $.KeyMetadata missing — AWS returns the full metadata block (AWSAccountId, Arn, CreationDate, CurrentKeyMaterialId, CustomerMasterKeySpec SYMMETRIC_DEFAULT, Description, Enabled true, EncryptionAlgorithms [SYMMETRIC_DEFAULT], KeyId, KeyManager CUSTOMER, KeySpec SYMMETRIC_DEFAULT, KeyState Enabled, KeyUsage ENCRYPT_DECRYPT, MultiRegion false, Origin AWS_KMS).

Model facts used (smithy_query, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): AliasNameType {length 1..256, pattern ^[a-zA-Z0-9:/_-]+$}; CreateAlias errors include InvalidAliasNameException (400); PolicyType {length 1..131072}; CreateKey errors include MalformedPolicyDocumentException (400) and UnsupportedOperationException (400); ListRetirableGrants errors include InvalidArnException (400); ListAliases.Marker MarkerType {length 1..1024, pattern ^[\u0020-\u00FF]*$}.

## Steps to Reproduce
1. kms:CreateKey(MultiRegion=True), then kms:CreateAlias(AliasName='alias/AWS/<name>', TargetKeyId=<key>) — the emulator answers 200 and creates it; AWS answers 400 NotAuthorizedException 'The alias name for a customer managed CMK cannot begin with alias/aws/.'. Repeat with 'alias/Aws/<name>' and with an alias name containing ':'. Fixture kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#2.
2. kms:ListAliases(KeyId=<that key>) — AliasCount is 4 instead of 1. Same fixture #task#6.
3. kms:CreateKey(Policy=<a policy whose statement omits Resource>) — 200 with a created key instead of 400 MalformedPolicyDocumentException 'Missing required field Resource'. Fixture kms-create-key-malformed-policy-documents-refused#task#3; repeat with the second malformed document of #task#4, and with the unsupported spec/origin/usage combinations of kms-create-key-spec-origin-and-usage-refusals#task#1.
4. kms:ListRetirableGrants(RetiringPrincipal='arn:aws:iam::<account>:role/<role that does not exist>') — 200 with an empty list instead of 400 InvalidArnException. Fixture kms-list-retirable-grants-limit-and-marker-length-bounds#task#2.
5. kms:ListAliases(Marker=<a marker at the edge of ^[\u0020-\u00FF]*$>) — 400 instead of 200 with an empty page. Fixture kms-list-aliases-marker-pattern-edge#task#4.
6. kms:CreateKey(Policy=<a valid policy padded to exactly the counted size limit>, Description='...') — 400 instead of 200 with KeyMetadata. Fixture kms-create-key-policy-counted-size-limit#task#1.
Re-replay the whole bundle: kms-create-alias-reserved-prefix-colon-and-replica-into-own-region-refused#task#2 plus the six fixture#step tokens listed in trace_ids.
