Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.patch-snapshot-for-a-node-off-node-session-rejected ssm.update-patch-baseline-rule-without-approval-timing-rejected ssm.ops-item-related-items-invalid-parameter-rejected ssm.resource-policy-update-replaces-document-and-hash ssm.describe-patch-baselines-unissued-next-token-rejected ssm.get-resource-policies-opsitem-arn-rejected ssm.update-maintenance-window-task-zero-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.patch-snapshot-for-a-node-off-node-session-rejected|_refusal#14|AssertionError|raise AssertionError(f"a session held off the node was served the snapshot: {result!r}")
Issue-Key: ssm.update-patch-baseline-rule-without-approval-timing-rejected|_code_and_message#8|AssertionError|raise AssertionError(f"the update was accepted when a refusal was expected: {answer!r}")
Issue-Key: ssm.ops-item-related-items-invalid-parameter-rejected|_refused#5|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ssm.resource-policy-update-replaces-document-and-hash|run#12|AssertionError|assert re.fullmatch(POLICY_HASH, first_hash), (
Issue-Key: ssm.describe-patch-baselines-unissued-next-token-rejected|run#12|AssertionError|assert got == ("ValidationException", "Invalid Token"), f"an unissued NextToken was answered {got!r}"
Issue-Key: ssm.get-resource-policies-opsitem-arn-rejected|run#19|AssertionError|assert got == want, f"an OpsItem ARN was refused with {got!r}, expected {want!r}"
Issue-Key: ssm.update-maintenance-window-task-zero-max-concurrency-rejected|run#26|AssertionError|assert got == (
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# ssm: 7 causes — a node's patch snapshot is served to off-node credentials, two patch/OpsItem requests AWS refuses are accepted, PolicyHash is the wrong width, and three refusal messages diverge

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePatchBaseline

## Description
Seven net-new causes across Patch Manager, OpsCenter, resource policies and maintenance-window task validation. Fixed issues 20261127T234429Z-ssm-patch-baseline-identity-group-mappings-and-patch-filter.md, 20261127T125407Z-ssm-8-causes-input-validation-refusal-messages-quote.md and 20261127T234429Z-ssm-maintenance-window-refusals-diverge-unanchored-patterns-inverted-error.md cover neighbouring refusal sets on other operations; none of them covers an operation below.

Cause 1 of 7: GetDeployablePatchSnapshotForInstance serves a node's snapshot to credentials held OFF that node.
AWS: the call is only served to the node's own agent — a session of the node's role that is not running on the node is refused HTTP 400 with code AccessDeniedException and message `Instance Id <instance-id> doesn't match the credentials` — fixed text `Instance Id ` and ` doesn't match the credentials`; the variable part is the InstanceId from the request. The refusal holds both before and after a legitimate on-node scan has used that snapshot id. Reference: AWS Systems Manager GetDeployablePatchSnapshotForInstance API reference and the AWS-RunPatchBaseline user guide.
Emulator: answers HTTP 200 and returns the full snapshot — InstanceId, SnapshotId, Product and a presigned SnapshotDownloadUrl — to the off-node session.
Why: this is an authorization bypass. Any holder of the node's role credentials, anywhere, is handed a presigned download URL for that node's patch snapshot; the credential-binding check that AWS enforces does not exist, so code written against the AccessDeniedException never sees it and a privilege-separation test passes against the emulator and fails against AWS.
Fix: GetDeployablePatchSnapshotForInstance's authorization check (that op's handler in the SSM crate) must bind the request to the calling node's identity before minting a snapshot URL.
Traces: ssm.patch-snapshot-for-a-node-off-node-session-rejected.

Cause 2 of 7: UpdatePatchBaseline accepts an approval rule carrying neither ApproveAfterDays nor ApproveUntilDate.
AWS: a PatchRule must carry exactly one of the two approval-timing fields. A rule with neither is refused HTTP 400 with code ValidationException and message `Approval time fields of PatchRule cannot be null` — fixed text, no variable part. The stored rules are left unchanged. Reference: AWS Systems Manager PatchRule API reference.
Emulator: answers HTTP 200 and stores the timing-less rule — the returned ApprovalRules.PatchRules entry carries only PatchFilterGroup, ComplianceLevel and EnableNonSecurity, with no approval timing at all.
Why: a baseline is stored in a state AWS cannot hold, so its patch-approval semantics are undefined; the caller never learns the rule is incomplete, and a later patch run approves (or fails to approve) differently from AWS.
Fix: UpdatePatchBaseline's ApprovalRules validation (that op's handler in the SSM crate) must require one of ApproveAfterDays / ApproveUntilDate per PatchRule.
Traces: ssm.update-patch-baseline-rule-without-approval-timing-rejected.

Cause 3 of 7: ListOpsItemRelatedItems accepts calls AWS refuses, and emits no OpsItemInvalidParameterException at all.
AWS: ListOpsItemRelatedItems refuses three request classes with HTTP 400, code OpsItemInvalidParameterException, ParameterNames naming the offending member, and a message of the form `<reason> (Service: AmazonSSM; Status Code: 400; Error Code: OpsItemInvalidParameterException; Request ID: <request id>; Proxy: null)` — the fixed parts are the reason clause and the whole `(Service: AmazonSSM; Status Code: 400; Error Code: OpsItemInvalidParameterException; Request ID: ` … `; Proxy: null)` frame; the only variable part is the request id (a lowercase UUID, per-run and not itself a requirement). The three reasons are `OpsItemId is required.` (no OpsItemId; ParameterNames ['OpsItemId']), `OpsItemId should only be used in combination of ResourceType filter key.` (OpsItemId paired with an AssociationId filter; ParameterNames ['OpsItemId']) and `NextToken is invalid.` (an unissued NextToken; ParameterNames ['NextToken']).
Emulator: ListOpsItemRelatedItems(MaxResults=10) with NO OpsItemId answers HTTP 200 with {'Summaries': []}.
Why: the required member is not required, so a caller that omits OpsItemId is served an empty page instead of a refusal and concludes the OpsItem has no related items; the ParameterNames field AWS uses to point at the bad member is never populated.
Fix: ListOpsItemRelatedItems' input validation (that op's handler in the SSM crate) must enforce the required OpsItemId, the filter-key combination rule and the token check, and emit OpsItemInvalidParameterException with ParameterNames and the framed message.
Traces: ssm.ops-item-related-items-invalid-parameter-rejected.

Cause 4 of 7: PutResourcePolicy returns a PolicyHash of the wrong width.
AWS: PutResourcePolicy returns a PolicyHash that is 32 lowercase hex characters, and GetResourcePolicies/DeleteResourcePolicy round-trip that same value. Smithy: PolicyHash is an unconstrained string, so the width is recorded behavior only — the recording shows 32 lowercase hex characters.
Emulator: returns a 64-character lowercase-hex-and-digit hash (a SHA-256-width digest).
Why: a client that stores, compares or length-validates the optimistic-concurrency hash against AWS's width rejects the emulator's value, and a fixture carrying a real 32-character hash cannot be replayed against the emulator.
Fix: the resource-policy hash computation shared by PutResourcePolicy / GetResourcePolicies / DeleteResourcePolicy in the SSM crate.
Traces: ssm.resource-policy-update-replaces-document-and-hash.

Cause 5 of 7: DescribePatchBaselines refuses an unissued NextToken with an empty message.
AWS: an unissued NextToken on DescribePatchBaselines is refused HTTP 400 with code ValidationException and message `Invalid Token` — fixed text, no variable part.
Emulator: the correct code but an EMPTY message. Note the fixed issue 20261127T125407Z-ssm-8-causes-input-validation-refusal-messages-quote.md required an empty message for the unissued-token refusal on a DIFFERENT set of list/describe operations; DescribePatchBaselines is not in that set and AWS does send text here, so the shared token decoder must not blanket-empty this one.
Why: the caller is given no diagnosis at all for a bad continuation token, and message assertions against AWS fail.
Fix: the shared pagination-token error mapping used by the SSM describe handlers, for DescribePatchBaselines specifically.
Traces: ssm.describe-patch-baselines-unissued-next-token-rejected.

Cause 6 of 7: GetResourcePolicies returns a generic message for an ARN of an unsupported resource kind.
AWS: GetResourcePolicies with an OpsItem ARN as ResourceArn is refused HTTP 400 with code ResourcePolicyInvalidParameterException and message `ResourceArn is invalid` — fixed text, no variable part; it names the offending member.
Emulator: the correct code and status, but the generic message `One or more parameters specified for the call aren't valid. Verify the parameters and their values and try again.`, which names no member.
Why: the caller is not told which parameter was rejected, so a multi-parameter call cannot be corrected from the refusal, and the text differs from AWS's.
Fix: GetResourcePolicies' ResourceArn validation (that op's handler in the SSM crate) must emit the member-naming message instead of the generic fallback.
Traces: ssm.get-resource-policies-opsitem-arn-rejected.

Cause 7 of 7: UpdateMaintenanceWindowTask's MaxConcurrency ValidationException quotes the refused value AWS omits.
AWS: SSM renders a constraint failure as `1 validation error detected: Value at '<member>' failed to satisfy constraint: <constraint>` — for MaxConcurrency='0' that is `1 validation error detected: Value at 'maxConcurrency' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([1-9][0-9]*|[1-9][0-9]%|[1-9]%|100%)$` (Smithy: MaxConcurrency @length 1..7 @pattern ^([1-9][0-9]*|[1-9][0-9]%|[1-9]%|100%)$). The fixed parts are `1 validation error detected: Value at '`, `' failed to satisfy constraint: ` and the constraint clause; the variable parts are the member path and the pattern, both from the model — the submitted value is NOT present.
Emulator: emits `1 validation error detected: Value '0' at 'maxConcurrency' failed to satisfy constraint: ...`, interpolating the refused value. This is the same defect class the fixed issue 20261127T125407Z-ssm-8-causes-input-validation-refusal-messages-quote.md closed for tag/filter/parameter members; UpdateMaintenanceWindowTask was not in its trace set and still echoes the value.
Why: message-matching clients see a different message per value, and a refused member's value is echoed back to the caller.
Fix: UpdateMaintenanceWindowTask must format its constraint failures through the shared SSM validation-message builder that omits the value.
Traces: ssm.update-maintenance-window-task-zero-max-concurrency-rejected.

## Evidence
Cause 1: GetDeployablePatchSnapshotForInstance(InstanceId=<node>, SnapshotId=<uuid>) called with an assumed-role session of the node's role held off the node answered 200 with {'InstanceId': 'i-...', 'SnapshotId': '...', 'SnapshotDownloadUrl': 'https://.../patch-baseline-snapshot-<region>/<account>/i-.../...?X-Amz-Algorithm=AWS4-HMAC-SHA256&...', 'Product': 'AmazonLinux2023'}; expected ('AccessDeniedException', "Instance Id i-<id> doesn't match the credentials"), both before and after the on-node scan.
Cause 2: UpdatePatchBaseline(BaselineId=..., ApprovalRules={'PatchRules': [{'PatchFilterGroup': {...}}]}) answered 200 with ApprovalRules.PatchRules [{'PatchFilterGroup': ..., 'ComplianceLevel': 'UNSPECIFIED', 'EnableNonSecurity': False}] and no approval timing; expected ('ValidationException', 'Approval time fields of PatchRule cannot be null') with the stored rule timing unchanged at ApproveAfterDays 7.
Cause 3: ListOpsItemRelatedItems(MaxResults=10) answered 200 with {'Summaries': []}; expected (400, 'OpsItemInvalidParameterException', ParameterNames ['OpsItemId']) and message 'OpsItemId is required. (Service: AmazonSSM; Status Code: 400; Error Code: OpsItemInvalidParameterException; Request ID: <uuid>; Proxy: null)'.
Cause 4: PutResourcePolicy returned a PolicyHash of length 64 (lower+digit, no other characters); expected 32 lowercase hex characters.
Cause 5: expected ('ValidationException', 'Invalid Token'); got ('ValidationException', '').
Cause 6: expected ('ResourcePolicyInvalidParameterException', 400, 'ResourceArn is invalid'); got ('ResourcePolicyInvalidParameterException', 400, "One or more parameters specified for the call aren't valid. Verify the parameters and their values and try again.").
Cause 7: expected ('ValidationException', "1 validation error detected: Value at 'maxConcurrency' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([1-9][0-9]*|[1-9][0-9]%|[1-9]%|100%)$"); got the same with "Value '0' at 'maxConcurrency'".

## Steps to Reproduce
1. Launch a managed node with an instance profile role; AssumeRole that role OFF the node (a plain STS session, optionally named for the node) and call GetDeployablePatchSnapshotForInstance(InstanceId=<node>, SnapshotId=<uuid>) with it — expect AccessDeniedException. Repeat after an on-node AWS-RunPatchBaseline Scan has used that snapshot id (Cause 1).
2. CreatePatchBaseline(OperatingSystem='AMAZON_LINUX_2', ApprovalRules={'PatchRules': [{PatchFilterGroup, ApproveAfterDays: 7}]}), then UpdatePatchBaseline with the same rule minus both ApproveAfterDays and ApproveUntilDate — expect ValidationException and unchanged stored timing (Cause 2).
3. ListOpsItemRelatedItems(MaxResults=10) with no OpsItemId; ListOpsItemRelatedItems(OpsItemId=<id>, Filters=[{Key:'AssociationId', Values:[<id>], Operator:'Equal'}]); ListOpsItemRelatedItems(OpsItemId=<id>, NextToken='not-a-continuation-token') — expect 400 OpsItemInvalidParameterException with ParameterNames and the framed message each time (Cause 3).
4. PutParameter, then PutResourcePolicy(ResourceArn=<parameter arn>, Policy=<doc>) and inspect PolicyHash's width (Cause 4).
5. DescribePatchBaselines(NextToken=<a token never issued>) — compare the ValidationException message against 'Invalid Token' (Cause 5).
6. GetResourcePolicies(ResourceArn=<an OpsItem ARN>) — compare the ResourcePolicyInvalidParameterException message against 'ResourceArn is invalid' (Cause 6).
7. CreateMaintenanceWindow, RegisterTaskWithMaintenanceWindow(TaskType='RUN_COMMAND', MaxConcurrency='2', MaxErrors='1'), then UpdateMaintenanceWindowTask(WindowId, WindowTaskId, MaxConcurrency='0') — compare the ValidationException message (Cause 7).
