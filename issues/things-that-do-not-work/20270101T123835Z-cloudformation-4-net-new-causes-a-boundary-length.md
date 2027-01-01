Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-continue-update-rollback-member-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-continue-update-rollback-member-length-bounds cloudformation-cfnuf-wrong-recovery-verbs-then-fix-forward cfn-output-name-length-limit cloudformation-generated-template-workflow cloudformation-template-validation-and-account-limits
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ContinueUpdateRollback|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|CreateStack|2xx->4xx|$.CreateStackResponse
Issue-Key: cloudformation|CreateStack|2xx->4xx|status
Issue-Key: cloudformation|ListGeneratedTemplates|2xx->2xx|$.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[Arn="arn:aws:cloudformation:us-west-2:000000000000:generatedtemplate/1d52c7d5-9e75-e18f-5f6e-040ae4123990"].StatusReason
Issue-Key: cloudformation|EstimateTemplateCost|2xx->2xx|$.EstimateTemplateCostResponse.EstimateTemplateCostResult.Url
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: dc1cffbe56e1dc39249ef721360be615391b85af

# cloudformation: 4 net-new causes — a boundary-length Output name is refused, ContinueUpdateRollback's missing-stack refusal is replaced by a role refusal, generated-template StatusReason, EstimateTemplateCost Url host

> _Note: this issue was identified against the code base at commit `dc1cffbe56e1dc39249ef721360be615391b85af`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ContinueUpdateRollback

## Description
Four independent CloudFormation wire divergences found by replaying the wire corpus. They are bundled as one work item because they all belong to the cloudformation service; each has its own root cause and its own fixture/step, and ALL FOUR must be closed before this issue is resubmitted.

Cause 1 of 4 — ContinueUpdateRollback on a nonexistent stack answers a role refusal instead of the stack-does-not-exist refusal (operation ContinueUpdateRollback; fixture cfn-continue-update-rollback-member-length-bounds, step task#2; same cluster also covers cloudformation-cfnuf-wrong-recovery-verbs-then-fix-forward#task#5).
AWS: Smithy: ContinueUpdateRollback.RoleARN is @length min 20 / max 2048 and carries no pattern; a RoleARN inside that window is therefore NOT a constraint violation, and the modeled errors for the operation are only TokenAlreadyExistsException, so every other refusal is the service-common ValidationError (HTTP 400, query-protocol Sender/ValidationError). The recording shows AWS resolving the stack FIRST and answering HTTP 400 ValidationError with the message 'Stack: <StackName> does not exist' — fixed text 'Stack: ' + ' does not exist', with the stack name taken verbatim from the request's StackName member (the recording's value is sim2real-probe-cfn-curb-558ccae0; that value is an example, not part of the requirement). The supplied RoleARN is never mentioned, because a stack that does not exist has no rollback to continue and no role to assume.
Emulator: also HTTP 400, but the message body is a role complaint that begins 'Role arn:aws:iam::000000000000:role/<long role name>' (the request's long-but-legal RoleARN echoed back) — i.e. it validates/assumes the RoleARN before it looks the stack up, so the client is told the role is the problem for a stack that simply is not there.
Why: a client doing recovery (ContinueUpdateRollback with an explicit service role) cannot distinguish 'wrong/typo'd stack name' from 'bad role'. SDK/CLI error handling keyed on the 'does not exist' wording retries or recreates the stack on AWS and instead goes down a credentials/IAM path here, and the role ARN it was told to fix is in fact valid.
Fix: the ContinueUpdateRollback handler's precondition ordering — resolve StackName against the stack store and emit the not-found ValidationError before any RoleARN resolution/assume-role check; RoleARN should only be length-validated (20..2048) at the request-validation layer.
Traces: cfn-continue-update-rollback-member-length-bounds#task#2, cloudformation-cfnuf-wrong-recovery-verbs-then-fix-forward#task#5.

Cause 2 of 4 — CreateStack refuses a template whose Output logical name sits at the length limit (operation CreateStack; fixture cfn-output-name-length-limit, step task#4).
AWS: Smithy: CreateStack declares only AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException; nothing in the model bounds an Output's logical name, so the template-format limit is recorded behavior only. The recording shows AWS ACCEPTING the template at the boundary: HTTP 200 with CreateStackResponse/CreateStackResult carrying StackId (the stack ARN) and OperationId, plus ResponseMetadata.RequestId. The boundary case is the longest Output logical name AWS still admits; only names past the limit are refused.
Emulator: HTTP 400 with no CreateStackResponse at all — the create is rejected outright, so the probe's boundary-length Output name is treated as over the limit.
Why: the emulator's accepted-template window is narrower than AWS's by one boundary value. A template that deploys on AWS fails to deploy here, and the stack, its StackId and every downstream step of the deployment are unreachable — an off-by-one in a limit check silently makes legitimate templates undeployable.
Fix: the CreateStack template-parse/validation path's Output logical-name length check — the limit must be inclusive (a name AT the maximum is valid; only a longer one is refused), and a refusal past the limit must still be a 400 ValidationError with AWS's template-format wording rather than a bare rejection.
Traces: cfn-output-name-length-limit#task#4.

Cause 3 of 4 — a completed generated template reports StatusReason 'Template complete' instead of 'All resources complete' (operation ListGeneratedTemplates; fixture cloudformation-generated-template-workflow, step task#6).
AWS: recorded behavior only — the model types TemplateSummary.StatusReason as a free string and documents no value list. The recording shows that once a generated template finishes, each ListGeneratedTemplates summary carries the fixed text StatusReason 'All resources complete' (no variable part) alongside its Status and Arn.
Emulator: the same summary carries StatusReason 'Template complete'.
Why: StatusReason is the only human/automation-readable explanation of a generated template's terminal state. A client that waits for, asserts on, or logs the completion reason sees a string AWS never emits, so completion detection built on the documented reason text never fires.
Fix: the generated-template state machine's terminal-state reason string (the value stored when a template generation completes and projected into ListGeneratedTemplates / DescribeGeneratedTemplate summaries).
Traces: cloudformation-generated-template-workflow#task#6.

Cause 4 of 4 — EstimateTemplateCost returns a Url on a host the emulator does not serve (operation EstimateTemplateCost; fixture cloudformation-template-validation-and-account-limits, step task#6).
AWS: Smithy: EstimateTemplateCost returns a single output member Url and declares no errors; AWS answers HTTP 200 with a Url pointing at the cost-calculator endpoint that the caller's own control plane serves. Recorded behavior: the Url's host must be an address the responding endpoint actually owns (the replay verdict for this step is host_not_own).
Emulator: HTTP 200 with Url 'https://calculator.aws/#/estimate?id=cloudformation/<digest>' — a third-party public host that this emulator neither serves nor can be reached on, so the announced address is not its own.
Why: a client that follows the returned Url leaves the emulator entirely: it attempts egress to a public AWS host, which in a sealed test environment fails name resolution or is refused, and in a connected one silently exercises real AWS. Either way the estimate the API promised is unreachable, and tooling that asserts the URL belongs to the endpoint it called sees a foreign host.
Fix: the EstimateTemplateCost handler's response serializer — build Url from the request's own endpoint (the host/port the emulator is reached on) plus the estimate's generated id, instead of hard-coding the public calculator host. The generated id/digest itself is a per-run value and is not part of the requirement.
Traces: cloudformation-template-validation-and-account-limits#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; /__admin/health 200, data listener accepting; 3955 steps, 1635 passed, score 41.3%). Four clusters came back net-new (no stub_path, no owning issue); every other cluster is owned by an already-open issue.

Cause 1 — service=cloudformation|ContinueUpdateRollback|status=400->400|keys=$.ErrorResponse.Error.Message
  expected status 400, actual 400
  $.ErrorResponse.Error.Message: expected 'Stack: sim2real-probe-cfn-curb-558ccae0 does not exist'
  got 'Role arn:aws:iam::000000000000:role/wwwwww...<boundary-length role name echoed back>'
  cluster members: cfn-continue-update-rollback-member-length-bounds#task#2, cloudformation-cfnuf-wrong-recovery-verbs-then-fix-forward#task#5

Cause 2 — service=cloudformation|CreateStack|status=200->400|keys=$.CreateStackResponse,status
  expected status 200, actual 400
  $.CreateStackResponse: missing (expected {'CreateStackResult': {'StackId': '<stack ARN>', 'OperationId': '<shaped-not-asserted>'}, 'ResponseMetadata': {'RequestId': '<shaped-not-asserted>'}}, got None)
  cluster member: cfn-output-name-length-limit#task#4

Cause 3 — service=cloudformation|ListGeneratedTemplates|status=200->200|keys=$.ListGeneratedTemplatesResponse.ListGeneratedTemplatesResult.Summaries.member[Arn=...].StatusReason
  expected 'All resources complete', got 'Template complete'
  cluster member: cloudformation-generated-template-workflow#task#6

Cause 4 — service=cloudformation|EstimateTemplateCost|status=200->200|keys=$.EstimateTemplateCostResponse.EstimateTemplateCostResult.Url
  verdict host_not_own: expected '<shaped-not-asserted>' (a Url on the responding endpoint's own host), got 'https://calculator.aws/#/estimate?id=cloudformation/40880237f1e4e5536e335ab3eaf6f97b8a6dfc0b'
  cluster member: cloudformation-template-validation-and-account-limits#task#6

Model grounding (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): ContinueUpdateRollback.RoleARN @length min 20 max 2048, errors = [TokenAlreadyExistsException]; CreateStack errors = [AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException, TokenAlreadyExistsException], output = {StackId, OperationId}; EstimateTemplateCost output = {Url}, errors = []; ListGeneratedTemplates output = {Summaries: TemplateSummaries, NextToken}.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus against it.
3. Cause 1: replay fixture cfn-continue-update-rollback-member-length-bounds step task#2 — ContinueUpdateRollback for a stack name that does not exist, passing a RoleARN whose length is at the top of the modeled 20..2048 window. Expect HTTP 400 ValidationError 'Stack: <StackName> does not exist'; observe a 400 whose message instead complains about the supplied role. Also reproduced by cloudformation-cfnuf-wrong-recovery-verbs-then-fix-forward step task#5.
4. Cause 2: replay fixture cfn-output-name-length-limit step task#4 — CreateStack with a template whose Output logical name is exactly at AWS's length limit. Expect HTTP 200 with CreateStackResult.StackId; observe HTTP 400 and no CreateStackResponse.
5. Cause 3: replay fixture cloudformation-generated-template-workflow step task#6 — after the generated template completes, call ListGeneratedTemplates. Expect Summaries.member.StatusReason 'All resources complete'; observe 'Template complete'.
6. Cause 4: replay fixture cloudformation-template-validation-and-account-limits step task#6 — EstimateTemplateCost for a template. Expect 200 with a Url on the endpoint's own host; observe 'https://calculator.aws/#/estimate?id=cloudformation/<digest>', a host the emulator does not serve.
