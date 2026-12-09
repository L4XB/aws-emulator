Issue-Source: trace-sweep-divergence
Issue-Trace: efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted efs-secure-transport-deny-accepted-without-bypass efs-file-system-policy-over-20000-characters-refused efs-malformed-json-refused-unknown-client-action-stored
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: elasticfilesystem|PutFileSystemPolicy|2xx->4xx|$.FileSystemId
Issue-Key: elasticfilesystem|PutFileSystemPolicy|2xx->4xx|$.Policy
Issue-Key: elasticfilesystem|PutFileSystemPolicy|2xx->4xx|status
Issue-Key: elasticfilesystem|PutFileSystemPolicy|2xx->2xx|$.Policy
Issue-Key: elasticfilesystem|DescribeFileSystemPolicy|2xx->2xx|$.Policy
Issue-Key: elasticfilesystem|PutFileSystemPolicy|4xx->4xx|$.message
Issue-Key: elasticfilesystem|DescribeFileSystemPolicy|2xx->4xx|$.FileSystemId
Issue-Key: elasticfilesystem|DescribeFileSystemPolicy|2xx->4xx|$.Policy
Issue-Key: elasticfilesystem|DescribeFileSystemPolicy|2xx->4xx|status
Issue-Key: elasticfilesystem|PutFileSystemPolicy|4xx->4xx|$.Message
Issue-Commit: 2cd63db59895ffdbeaef7bb02e30f084dd3ca4df

# efs: the FileSystemPolicy surface diverges — lockout check refuses transport-conditioned Deny, policy document re-rendered, refusal messages non-AWS

> _Note: this issue was identified against the code base at commit `2cd63db59895ffdbeaef7bb02e30f084dd3ca4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutFileSystemPolicy

## Description
The EFS file-system-policy resource (PUT/GET /2015-02-01/file-systems/{FileSystemId}/policy) diverges from AWS on every axis the corpus exercises: a legitimate document is refused outright, an accepted document is reported back in the wrong text by both the write and the read, and both refusal messages are locally worded rather than AWS's. 5 causes, all on the elasticfilesystem service, all in the two policy handlers and the shared policy helper they call.

=== Cause 1 of 5: the policy-lockout safety check refuses a Deny that is conditioned on insecure transport — PutFileSystemPolicy answers 400 where AWS answers 200, and the following DescribeFileSystemPolicy then answers 404 ===
Fixture efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted, step task#3 (the issue's representative binding); same cluster also covers that fixture's task#5 and efs-secure-transport-deny-accepted-without-bypass#task#3. The dependent read cluster is efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#4 (with task#6 and efs-secure-transport-deny-accepted-without-bypass#task#4/#task#6).

AWS: Smithy: PutFileSystemPolicy, PUT /2015-02-01/file-systems/{FileSystemId}/policy, code 200; input {FileSystemId @required @httpLabel, Policy @required @length 1..20000 @pattern ^[\s\S]+$, BypassPolicyLockoutSafetyCheck boolean @default false}; output FileSystemPolicyDescription {FileSystemId, Policy}; errors BadRequest(400), FileSystemNotFound(404), IncorrectFileSystemLifeCycleState(409), InvalidPolicyException(400), InternalServerError(500). InvalidPolicyException is documented "Returned if the FileSystemPolicy is malformed or contains an error such as a parameter value that is not valid or a missing required parameter. Returned in the case of a policy lockout safety check error." BypassPolicyLockoutSafetyCheck is documented as bypassing the check that "determines whether the policy in the request will lock out, or prevent, the IAM principal that is making the request from making future PutFileSystemPolicy requests on this file system". The lockout question is asked about the REQUEST BEING MADE, so the candidate document is evaluated in that request's own condition context — and an EFS API request is made over TLS, so aws:SecureTransport is true for it. A statement that denies under Condition Bool aws:SecureTransport false therefore demonstrably does not apply to a PutFileSystemPolicy call and locks nobody out. The recording confirms it: a Deny with Principal arn:aws:iam::<account>:root, Action "*", Resource the file system's ARN and Condition {"Bool":{"aws:SecureTransport":"false"}} is ACCEPTED with 200 and no BypassPolicyLockoutSafetyCheck — and accepted identically whether the condition value is written as the JSON string "false" or as the JSON boolean false. Response: 200 with FileSystemId and Policy.

Emulator: answers 400. The replay reports `status: expected 200, got 400` with `$.FileSystemId: missing` and `$.Policy: missing` for all three affected steps. The cause is in the handler's lockout check: it builds the authorization request with the action, the file-system ARN and the caller's principal spellings and NO condition context at all (services/service-com-amazonaws-efs-magnolioapiservice-v20150201/src/ops/put_file_system_policy.rs, fn locks_out_policy_updates, `iam::Request::new(POLICY_MANAGEMENT_ACTION, file_system_arn, &principals)`), and the shared evaluator's documented fail-closed rule (services/common/src/iam_authorization.rs, module doc "Conditions") makes a clause whose key the request context does not carry UNDECIDED, and "an undecided statement never grants while it still refuses". So the transport-conditioned Deny counts as a deny, the check fires, and the request is refused with InvalidPolicyException and the handler's POLICY_LOCKOUT_MESSAGE instead of being stored. Because nothing is stored, the fixtures' following DescribeFileSystemPolicy diverges too: `status: expected 200, got 404` with $.FileSystemId and $.Policy missing — the read answers PolicyNotFound ("Returned if the specified IAM policy or resource policy cannot be located or accessed", httpError 404) for a policy AWS has.

Why: the single most common EFS resource policy there is — "deny everything that does not arrive over TLS" — cannot be applied at all. A client gets a 400 InvalidPolicyException telling it the document would lock it out, so infrastructure code (Terraform/CloudFormation/CDK aws_efs_file_system_policy, and every hardening runbook that attaches an aws:SecureTransport deny) fails on a document AWS accepts, and the only way past it is to set BypassPolicyLockoutSafetyCheck, which AWS does not require here and which silently disables the real check. The follow-on 404 makes the file system look policy-less to every reader.

Fix: PutFileSystemPolicy's lockout check must evaluate the candidate document in the condition context of the PutFileSystemPolicy request itself rather than in an empty one — populate the request context with the global condition keys this request carries (aws:SecureTransport true, since the API is reached over TLS) and declare them modeled, so a clause keyed on them is DECIDED instead of undecided and a Deny that demonstrably does not hold for this request stops counting as a lockout. The condition value must be read under the Bool operator whether the document writes it as the JSON string "false" or the JSON boolean false. Belongs in the PutFileSystemPolicy handler's lockout check (its request construction), not in the shared evaluator's fail-closed rule, which is correct for a key nothing models. No separate fix is needed for the DescribeFileSystemPolicy 404: it is the downstream effect of nothing having been stored, and it must be re-replayed with cause 1.

Traces: efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#3 (Put, expected 200, actual 400), #task#5, efs-secure-transport-deny-accepted-without-bypass#task#3; dependent read cluster efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#4 (Describe, expected 200, actual 404), #task#6, efs-secure-transport-deny-accepted-without-bypass#task#4 and #task#6.

=== Cause 2 of 5: PutFileSystemPolicy returns a re-rendered policy document instead of the document the request submitted ===
Fixture efs-file-system-policy-over-20000-characters-refused, step task#3.

AWS: Smithy: PutFileSystemPolicy output FileSystemPolicyDescription.Policy (-> Policy, @length 1..20000, pattern ^[\s\S]+$), documented "The JSON formatted FileSystemPolicy for the EFS file system". The model does not state a layout, so for the layout: recorded behavior only — the write's response ECHOES the document as the request wrote it. The recording shows a client submitting a compact (whitespace-free) document and PutFileSystemPolicy answering 200 with Policy byte-identical to it, e.g. `{"Version":"2012-10-17","Statement":[{"Sid":"DenyMountForTaggedPrincipals","Effect":"Deny","Principal":{"AWS":"*"},"Action":"elasticfilesystem:ClientMount","Resource":"arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>","Condition":{"StringEquals":{"aws:PrincipalTag/mount-group":"<value>"}}}]}` — the same shape appears in the secure-transport fixture's Put response. The fixed part of the requirement is the rule (the write echoes the submitted text); the element values, ARN, region, account, file-system id and tag value are the request's own and are not part of it. The reformatted rendering appears only on the READ (cause 3).

Emulator: answers 200 but with a Policy that is not the submitted text — the replay reports `$.Policy: value_mismatch` against the compact expected document. The handler deliberately re-serializes before replying: `let stored = ::service_common::iam_policy::canonical_document(&input.policy);` and then returns `policy: Some(stored)` (put_file_system_policy.rs, around the "What is stored is the document's canonical rendering rather than the caller's bytes" comment), where canonical_document is a pretty-printing renderer (services/common/src/iam_policy.rs — newline/indent per depth and a CANONICAL_KEY_SEPARATOR between key and value). So the write's response carries the reformatted document, not the caller's.

Why: a client that round-trips its own policy text through PutFileSystemPolicy and compares the response to what it sent sees a difference AWS never reports. Terraform-style resources that store the API response as the resource's state and diff it against the configured document record a permanent drift (and a perpetual "policy changed" plan) for a policy nobody changed; code that hashes the submitted and returned documents to confirm the write landed concludes the service rewrote its policy.

Fix: the PutFileSystemPolicy handler must return the Policy exactly as the request supplied it, keeping the canonical rendering for what is STORED and reported by the read. Belongs in the handler's response construction (echo input.policy) rather than in the shared renderer.

Traces: efs-file-system-policy-over-20000-characters-refused#task#3 (PutFileSystemPolicy, expected 200, actual 200, $.Policy mismatch).

=== Cause 3 of 5: DescribeFileSystemPolicy's rendering of the stored document is not AWS's ===
Fixture efs-file-system-policy-over-20000-characters-refused, step task#4 (same cluster: task#6).

AWS: Smithy: DescribeFileSystemPolicy, GET /2015-02-01/file-systems/{FileSystemId}/policy, code 200, output FileSystemPolicyDescription {FileSystemId, Policy}; errors BadRequest(400), FileSystemNotFound(404), PolicyNotFound(404), InternalServerError(500). The model fixes no layout, so: recorded behavior only — the read does NOT echo the caller's bytes, it reports the parsed document re-serialized in one fixed layout: two-space indentation per nesting level, a space on BOTH sides of the key/value colon (`"Version" : "2012-10-17"`), an array opened inline after its key and its single object element opened on the same line (`"Statement" : [ {`) and closed as `} ]`, nested objects broken over lines (`"Principal" : {` / `  "AWS" : "*"` / `}`), and condition values reported as JSON strings even where the submitted document wrote them as JSON booleans (the secure-transport fixture reads back `"aws:SecureTransport" : "false"`). Only that layout is the requirement; the element values in any one recording are the request's.

Emulator: answers 200 with a Policy whose text differs from that rendering — the replay reports `$.Policy: value_mismatch` against the pretty-printed expected document on both reads of the stored policy. The read returns the stored string verbatim (describe_file_system_policy.rs returns `policy: Some(policy)` straight from file_system.file_system_policy), so the divergence is in the stored rendering produced by ::service_common::iam_policy::canonical_document, whose layout does not reproduce AWS's for this document. Note this is a SECOND defect, independent of cause 2: a single stored string cannot satisfy both the write's verbatim echo and the read's reformatting, and the replay shows the read diverging too, so the renderer itself is off, not just where it is used.

Why: clients compare the read-back policy against the document they attached — drift detectors, policy linters, and CloudFormation/Terraform refresh paths all do — and a layout that is neither the submitted text nor AWS's canonical text makes every such comparison report a change. Anything that pins the policy by hashing the DescribeFileSystemPolicy output disagrees with the same check run against AWS.

Fix: bring the canonical renderer in services/common/src/iam_policy.rs (canonical_document and its object/array/newline/separator rendering) in line with the layout AWS reports an attached policy in, for the whole document including nested Principal and Condition objects, and keep DescribeFileSystemPolicy reporting the stored rendering unchanged.

Traces: efs-file-system-policy-over-20000-characters-refused#task#4 and #task#6 (DescribeFileSystemPolicy, expected 200, actual 200, $.Policy mismatch).

=== Cause 4 of 5: the over-20000-character refusal carries a message that is not AWS's constraint-violation text ===
Fixture efs-file-system-policy-over-20000-characters-refused, step task#5.

AWS: Smithy: PutFileSystemPolicyRequest.Policy -> Policy @length min 1 max 20000, and the operation's own doc says twice "EFS file system policies have a 20,000 character limit". A document longer than that is refused at the request-validation layer, before the operation's own policy reading, with HTTP 400 and a lowercase `message` member (not the modeled InvalidPolicyException `Message`) — the recording's expected body is keyed `message` and its text begins `1 validation error detected: Value '<the submitted policy document>'`, i.e. AWS's standard constraint-violation template: the fixed opening "1 validation error detected: Value '", the offending value taken verbatim from the request, then the clause naming the member and the constraint it failed. Hypothesis (the report clipped the expected string after the embedded 20000-character value): the remainder is AWS's standard clause for a @length max on this member, "' at 'policy' failed to satisfy constraint: Member must have length less than or equal to 20000" — fixed text apart from the member path and the limit, both of which come from the model.

Emulator: answers the right status (400) and the right body key (the replay reports `$.message: value_mismatch`, so the member matches and only its text differs), with a locally worded message instead of AWS's "N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: ..." template.

Why: the message is the only machine-readable part of a pre-dispatch validation failure (there is no error code member on this body), so SDK users, log scrapers and test suites that match AWS's "validation error detected ... failed to satisfy constraint" text to distinguish a too-long policy from a semantically invalid one do not match, and a caller cannot tell from the response which member and which constraint it broke.

Fix: the request-validation path that enforces the modeled @length on PutFileSystemPolicyRequest.Policy must render its 400 with AWS's constraint-violation template — the count of violations, the offending value from the request, the member path 'policy' and the constraint sentence derived from the model's max 20000 — rather than its own phrasing. Belongs in the input-validation/error-rendering layer, not in the handler (the handler is never reached).

Traces: efs-file-system-policy-over-20000-characters-refused#task#5 (PutFileSystemPolicy, expected 400, actual 400, $.message mismatch).

=== Cause 5 of 5: the malformed-JSON refusal carries the emulator's own sentence instead of AWS's ===
Fixture efs-malformed-json-refused-unknown-client-action-stored, step task#4.

AWS: Smithy: PutFileSystemPolicy error InvalidPolicyException (client, httpError 400, members ErrorCode @length min 1, Message), documented "Returned if the FileSystemPolicy is malformed or contains an error such as a parameter value that is not valid or a missing required parameter." For a Policy whose text is not JSON at all, the recording shows 400 with Message exactly "Invalid policy JSON structure." — wholly fixed text for this error class, with no part substituted from the request or from state (it quotes neither the document, nor a parse position, nor the member name).

Emulator: returns the correct 400 and the correct Message member, with the text "The FileSystemPolicy is not a valid IAM resource-based policy document: the document is not JSON." The replay reports `$.Message: value_mismatch (expected 'Invalid policy JSON structure.', got 'The FileSystemPolicy is not a valid IAM resource-based policy document: the document is not JSON.')`. The sentence is composed in the handler (put_file_system_policy.rs, the `invalid_policy(format!("The FileSystemPolicy is not a valid IAM resource-based policy document: {defect}."))` branch) from the shared grammar's defect phrase (services/common/src/iam_policy.rs, PolicyDefect::as_str, "the document is not JSON").

Why: an error message is part of the contract. Clients, test assertions and runbooks written against AWS match "Invalid policy JSON structure." to recognise a malformed policy document, and they do not match here; the emulator's sentence also leaks an internal defect vocabulary AWS never emits, so a user cannot map the response to anything AWS documents.

Fix: the PutFileSystemPolicy handler's policy-validation branch must word its InvalidPolicyException with AWS's fixed sentence for a malformed policy document, "Invalid policy JSON structure.", rather than rendering the shared grammar's defect phrase into a message of its own. The status (400), the error class and the absence of ErrorCode are already right; only the text must come from the AWS template.

Traces: efs-malformed-json-refused-unknown-client-action-stored#task#4 (PutFileSystemPolicy, expected 400, actual 400, $.Message mismatch).

No open issue covers this surface. The one other open elasticfilesystem issue, 20261209T003224Z-elasticfilesystem-efs-the-account-preferences-resource-is-not-implemented.md, owns the account-preferences clusters only (efs-account-preferences#task#1 and #task#4) and touches neither handler above; 20261208T140720Z-service-quotas-default-quota-catalog-group-ad-ebs.md is a service-quotas catalog issue that merely mentions elasticfilesystem as a quota namespace.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 17 fixtures replayed, 166 steps, 152 passed, 14 mismatched, 0 errored, 0 blocked, score 91.6%, emulator_up true (/__admin/health 200), bootstrap_signal false. 8 divergence clusters, all on service elasticfilesystem; 2 of them carry owned_by (the account-preferences clusters) and are excluded. The 6 remaining clusters are bundled here as 5 causes (the Describe 404 cluster is the downstream half of cause 1). No cluster carried a stub_path.

Cause 1 — PutFileSystemPolicy, verdict mismatch, expected 200 / actual 400
  divergence_key: service=elasticfilesystem|PutFileSystemPolicy|status=200->400|keys=$.FileSystemId,$.Policy,status
  representative: efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#3
  affected (3): that fixture's task#3 and task#5, and efs-secure-transport-deny-accepted-without-bypass#task#3
  detail: status: expected 200, got 400
          $.FileSystemId: missing (expected the file system's id, got None)
          $.Policy: missing (expected '{"Version":"2012-10-17","Statement":[{"Sid":"DenyUnencryptedTransport","Effect":"Deny","Principal":{"AWS":"arn:aws:iam::<account>:root"},"Action":"*","Resource":"arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>","Condition":{"Bool":{"aws:SecureTransport":"false"}}}]}', got None)
  dependent read cluster — DescribeFileSystemPolicy, expected 200 / actual 404
  divergence_key: service=elasticfilesystem|DescribeFileSystemPolicy|status=200->404|keys=$.FileSystemId,$.Policy,status
  representative: efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#4
  affected (4): that fixture's task#4 and task#6, efs-secure-transport-deny-accepted-without-bypass#task#4 and #task#6
  detail: status: expected 200, got 404; $.FileSystemId missing; $.Policy missing (expected the stored document in AWS's pretty-printed layout, got None)
  Code: services/service-com-amazonaws-efs-magnolioapiservice-v20150201/src/ops/put_file_system_policy.rs — fn locks_out_policy_updates builds iam::Request::new(POLICY_MANAGEMENT_ACTION, file_system_arn, &principals) with no condition context; services/common/src/iam_authorization.rs module doc ("Conditions"): a clause whose key the request context does not carry is UNDECIDED and "an undecided statement never grants ... while it still refuses".

Cause 2 — PutFileSystemPolicy, verdict mismatch, expected 200 / actual 200
  divergence_key: service=elasticfilesystem|PutFileSystemPolicy|status=200->200|keys=$.Policy
  representative: efs-file-system-policy-over-20000-characters-refused#task#3 (affected_count 1)
  detail: $.Policy: value_mismatch — expected the compact, whitespace-free document the request submitted ('{"Version":"2012-10-17","Statement":[{"Sid":"DenyMountForTaggedPrincipals","Effect":"Deny","Principal":{"AWS":"*"},"Action":"elasticfilesystem:ClientMount","Resource":"arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>","Condition":{"StringEquals":{"aws:PrincipalTag/mount-group":"<long value>"}}}]}'); the emulator returned the re-serialized document instead. Code: put_file_system_policy.rs — `let stored = ::service_common::iam_policy::canonical_document(&input.policy);` then `policy: Some(stored)`.

Cause 3 — DescribeFileSystemPolicy, verdict mismatch, expected 200 / actual 200
  divergence_key: service=elasticfilesystem|DescribeFileSystemPolicy|status=200->200|keys=$.Policy
  representative: efs-file-system-policy-over-20000-characters-refused#task#4; affected (2): task#4, task#6
  detail: $.Policy: value_mismatch — expected the stored document rendered as '{\n  "Version" : "2012-10-17",\n  "Statement" : [ {\n    "Sid" : "DenyMountForTaggedPrincipals",\n    "Effect" : "Deny",\n    "Principal" : {\n      "AWS" : "*"\n    },\n    "Action" : "elasticfilesystem:ClientMount",\n    "Resource" : "arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>",\n    "Condition" : {\n      "StringEquals" : {\n        "aws:PrincipalTag/mount-group" : "<long value>"\n      }\n    }\n  } ]\n}' (two-space indent, " : " key separator, "[ {" / "} ]" array framing); the emulator returned a differently rendered text. The secure-transport fixture shows the same layout with a boolean condition value reported as the string "false". Code: describe_file_system_policy.rs returns the stored string verbatim; the rendering comes from services/common/src/iam_policy.rs canonical_document.

Cause 4 — PutFileSystemPolicy, verdict mismatch, expected 400 / actual 400
  divergence_key: service=elasticfilesystem|PutFileSystemPolicy|status=400->400|keys=$.message
  representative: efs-file-system-policy-over-20000-characters-refused#task#5 (affected_count 1)
  detail: $.message: value_mismatch — expected a body keyed lowercase `message` whose text begins "1 validation error detected: Value '<the submitted policy document>'" and continues with AWS's constraint clause for PutFileSystemPolicyRequest.Policy (@length 1..20000); the emulator's 400 carries the same `message` member with different text. The report line for this cluster was clipped inside the embedded 20000-character policy value, so the tail of the expected sentence and the emulator's own sentence are not quoted here — the status and the body member are confirmed identical, the text is confirmed different.

Cause 5 — PutFileSystemPolicy, verdict mismatch, expected 400 / actual 400
  divergence_key: service=elasticfilesystem|PutFileSystemPolicy|status=400->400|keys=$.Message
  representative: efs-malformed-json-refused-unknown-client-action-stored#task#4 (affected_count 1)
  detail: $.Message: value_mismatch (expected 'Invalid policy JSON structure.', got 'The FileSystemPolicy is not a valid IAM resource-based policy document: the document is not JSON.')
  Code: put_file_system_policy.rs invalid_policy(format!("The FileSystemPolicy is not a valid IAM resource-based policy document: {defect}.")) over services/common/src/iam_policy.rs PolicyDefect::NotJson ("the document is not JSON").

Model evidence (services/service-com-amazonaws-efs-magnolioapiservice-v20150201/smithy-model/com-amazonaws-efs-magnolioapiservice-v20150201.json):
  PutFileSystemPolicy: PUT /2015-02-01/file-systems/{FileSystemId}/policy, code 200; input {FileSystemId @required @httpLabel @length 0..128, Policy @required @length 1..20000 @pattern ^[\s\S]+$, BypassPolicyLockoutSafetyCheck boolean @default false}; output FileSystemPolicyDescription {FileSystemId, Policy}; errors [BadRequest 400, FileSystemNotFound 404, IncorrectFileSystemLifeCycleState 409, InvalidPolicyException 400, InternalServerError 500].
  DescribeFileSystemPolicy: GET same URI, code 200; output FileSystemPolicyDescription; errors [BadRequest 400, FileSystemNotFound 404, PolicyNotFound 404, InternalServerError 500].
  InvalidPolicyException: client, httpError 400, members {ErrorCode @length min 1, Message}; doc "Returned if the FileSystemPolicy is malformed or contains an error such as a parameter value that is not valid or a missing required parameter. Returned in the case of a policy lockout safety check error."
  PolicyNotFound: client, httpError 404. Policy: string @length 1..20000 @pattern ^[\s\S]+$.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay these fixtures from trace set simparity-wire-aws-v1 (service elasticfilesystem): efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted, efs-secure-transport-deny-accepted-without-bypass, efs-file-system-policy-over-20000-characters-refused, efs-malformed-json-refused-unknown-client-action-stored.

Cause 1 — steps efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#3 (and #task#5, efs-secure-transport-deny-accepted-without-bypass#task#3), with the dependent reads #task#4/#task#6 of both fixtures:
  Create an available file system, then attach a TLS-only policy WITHOUT BypassPolicyLockoutSafetyCheck:
    PUT /2015-02-01/file-systems/<fs-id>/policy
    {"Policy":"{\"Version\":\"2012-10-17\",\"Statement\":[{\"Sid\":\"DenyUnencryptedTransport\",\"Effect\":\"Deny\",\"Principal\":{\"AWS\":\"arn:aws:iam::<account>:root\"},\"Action\":\"*\",\"Resource\":\"arn:aws:elasticfilesystem:<region>:<account>:file-system/<fs-id>\",\"Condition\":{\"Bool\":{\"aws:SecureTransport\":\"false\"}}}]}"}
  Repeat with the condition value written as the JSON boolean false.
  Observe: HTTP 400 (InvalidPolicyException, policy-lockout refusal) and no FileSystemId/Policy in the body; the following GET /2015-02-01/file-systems/<fs-id>/policy then answers 404 PolicyNotFound.
  Expect:  HTTP 200 with FileSystemId and Policy for both spellings of the condition value, and the following GET answering 200 with the stored policy.

Cause 2 — step efs-file-system-policy-over-20000-characters-refused#task#3:
  PUT a valid, compact (whitespace-free) policy document under 20000 characters.
  Observe: HTTP 200 whose Policy is the re-serialized document.
  Expect:  HTTP 200 whose Policy is byte-identical to the document the request submitted.

Cause 3 — steps efs-file-system-policy-over-20000-characters-refused#task#4 and #task#6:
  GET /2015-02-01/file-systems/<fs-id>/policy after that successful PUT.
  Observe: HTTP 200 with a Policy text that is neither the submitted document nor AWS's rendering of it.
  Expect:  HTTP 200 with the stored document rendered in AWS's layout: two-space indent per level, " : " between key and value, an array opened inline after its key with its object element on the same line ("[ {") and closed "} ]", nested objects broken over lines, and condition values reported as JSON strings even when submitted as JSON booleans.

Cause 4 — step efs-file-system-policy-over-20000-characters-refused#task#5:
  PUT a policy document longer than 20000 characters.
  Observe: HTTP 400 with a lowercase `message` whose text is the emulator's own phrasing.
  Expect:  HTTP 400 with `message` following AWS's constraint-violation template — "1 validation error detected: Value '<the submitted document>' at 'policy' failed to satisfy constraint: Member must have length less than or equal to 20000" — the value taken from the request and the member path and limit from the model.

Cause 5 — step efs-malformed-json-refused-unknown-client-action-stored#task#4:
  PUT a Policy whose text is not JSON at all.
  Observe: HTTP 400 InvalidPolicyException with Message "The FileSystemPolicy is not a valid IAM resource-based policy document: the document is not JSON."
  Expect:  HTTP 400 InvalidPolicyException with Message "Invalid policy JSON structure."

3. Re-replay all six clusters (the five trace tokens on this issue plus the representative efs-file-system-policy-secure-transport-false-as-string-and-boolean-accepted#task#3) to confirm every cause is closed.
