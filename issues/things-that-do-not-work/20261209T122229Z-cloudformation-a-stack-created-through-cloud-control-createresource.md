Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-cancel-held-stack-create
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-cancel-held-stack-create
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudformation|DescribeStackResource|2xx->4xx|$
Issue-Related: 20261202T203446Z-cloudformation-describestackresource-answers-400-for-a-resource-recorded.md
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# cloudformation: a stack created through Cloud Control CreateResource never appears in CloudFormation, so DescribeStackResource answers 400 ValidationError

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackResource

## Description
One net-new cause in CloudFormation's visibility of a stack provisioned through Cloud Control API.

Cause 1 of 1: after cloudcontrolapi:CreateResource for TypeName=AWS::CloudFormation::Stack is accepted (HTTP 200, ProgressEvent with a RequestToken), CloudFormation never holds that stack: DescribeStackResource for the stack and one of its logical resources is refused with HTTP 400 ValidationError "Stack '<stack-name>' does not exist" on every attempt, for the whole polling window (40 attempts).

AWS: AWS::CloudFormation::Stack is a registered resource type whose CREATE handler calls cloudformation:CreateStack, so the stack exists in CloudFormation from the moment the Cloud Control request is accepted and is readable there while the Cloud Control request is still IN_PROGRESS. Smithy (cloudformation) DescribeStackResource models NO errors at all — it is a pure read of CloudFormation's own recorded resource state, answering 200 with StackResourceDetail for a logical id the stack owns. The recording shows exactly that: the step polls DescribeStackResource expecting HTTP 200, which is how the fixture observes the stack holding at CREATE_IN_PROGRESS before the Cloud Control request is cancelled. The 400 ValidationError the emulator serves is the answer AWS reserves for a stack that genuinely does not exist, so the status itself is the divergence — AWS's refusal class is correct only for a stack nobody created, which is not this case.

Emulator: every DescribeStackResource in the window answers HTTP 400 with body ErrorResponse.Error = {Type: "Sender", Code: "ValidationError", Message: "Stack '<stack-name>' does not exist"} (the stack name is a value from the request; the 40-attempt poll therefore never reaches 200 and the rest of the fixture cannot observe the held stack).

Hypothesis for the root: the Cloud Control request for a type the OWNING service answers for is settled lazily — the owning-API dispatch runs when a later Cloud Control call materialises due work (the Cloud Control crate's state::owning_api / materialise_due path), so nothing calls CloudFormation's CreateStack until another cloudcontrolapi request arrives. A client that polls CLOUDFORMATION, as AWS lets it, therefore never sees the stack. AWS starts the stack create as part of accepting the resource request.

Why: a client that provisions a stack through Cloud Control API and then watches it through CloudFormation's own API — the documented way to see stack events, resource status or a wait-condition hold — gets a terminal 400 validation failure for a stack it just successfully created. Every CloudFormation read of that stack (DescribeStackResource, and by the same absence DescribeStacks/DescribeStackEvents) reports the stack as nonexistent, so deployment tooling treats the create as failed and cross-API orchestration between Cloud Control API and CloudFormation is impossible.

Fix: the stack create path of the owning-API dispatch between the Cloud Control service and CloudFormation — the stack must be created in CloudFormation's store (and so be readable by CloudFormation's own read operations) at the point the Cloud Control CreateResource request is accepted, rather than when some later Cloud Control call drives the deferred effect; DescribeStackResource must then answer 200 with the stack's recorded StackResourceDetail and keep the 400 ValidationError for a genuinely unknown stack.

Note on neighbouring issues: 20261202T203446Z-cloudformation-describestackresource-answers-400-for-a-resource-recorded.md is open for a DIFFERENT root — a 400 for a resource the stack DOES hold — and does not cover a stack that never came into existence; the replay reports no owner for this cluster, so it is filed here.

Traces: cloudcontrol-cancel-held-stack-create#setup#2 (single-step cluster).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 23 of 79 steps mismatched). Cluster divergence_key service=cloudformation|DescribeStackResource|status=200->400|keys=$,status; fixture cloudcontrol-cancel-held-stack-create, step setup#2, verdict mismatch, expected_status 200, actual_status 400, affected_count 1, stub_path empty, owned_by empty.

Detail verbatim:
  "status: expected 200, got 400"
  "$: poll: status 400 not in [200] after 40 attempt(s) (expected None, got {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': \"Stack 'sim2real-probe-cloudcontrol-hold-8653e325' does not exist\"}, 'RequestId': 'af541bc1-bf7d-4843-bc7f-4e37ceb08f25'}})"

Preceding step in the same fixture: setup#1, cloudcontrolapi:CreateResource, HTTP 200 (its only divergence is the ProgressEvent.EventTime precision filed separately) — so the create WAS accepted and the stack still never became visible to CloudFormation across 40 polls.

Expected: HTTP 200 with the stack resource's StackResourceDetail. Actual: HTTP 400, Code ValidationError, Message "Stack '<stack-name>' does not exist" — fixed text with the stack name taken from the request; that is the answer for a nonexistent stack, and the stack's absence is the defect. The stack name 'sim2real-probe-cloudcontrol-hold-8653e325' and the RequestId are one run's values, not requirements.

Smithy evidence: cloudformation DescribeStackResource takes StackName and LogicalResourceId (both required), returns DescribeStackResourceOutput carrying StackResourceDetail, and models no errors — a read served from CloudFormation's recorded state. cloudcontrol CreateResource (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/...json) takes TypeName (pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$) and DesiredState and answers a ProgressEvent.

Code citation for the dispatch seam: services/service-com-amazonaws-cloudcontrol-cloudapiservice/Cargo.toml:52-58 — "an AWS::CloudFormation::Stack is created, read, patched and removed by CloudFormation's own calls, dispatched in process over the framework's callback (state::owning_api::stacks)"; src/state.rs:663-693 (`materialise_due`, which applies a request's owed work only when a Cloud Control call arrives at or after its due instant).

## Steps to Reproduce
1. cloudcontrolapi:CreateResource TypeName=AWS::CloudFormation::Stack with a DesiredState naming a stack (the fixture uses a template that holds at CREATE_IN_PROGRESS) — the call answers HTTP 200 with a ProgressEvent and RequestToken.
2. Without issuing any further cloudcontrolapi call, poll cloudformation:DescribeStackResource with StackName=<that stack> and LogicalResourceId=<a logical id the template declares>.
   Expected: HTTP 200 with DescribeStackResourceResult.StackResourceDetail for the stack being created.
   Emulator: HTTP 400 ErrorResponse Code=ValidationError Message="Stack '<stack-name>' does not exist", on every attempt (the fixture polls 40 times).
3. Replay fixture cloudcontrol-cancel-held-stack-create step setup#2 and confirm the poll reaches HTTP 200.
