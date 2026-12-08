Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-managed-instance-allocated-and-running
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-managed-instance-allocated-and-running
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: workspaces-instances|GetWorkspaceInstance|2xx->2xx|$.EC2ManagedInstance.InstanceId
Issue-Commit: 554aa7c167625d1ee135dcbb77a17bfce1d1d5ba

# workspaces-instances GetWorkspaceInstance reports a managed EC2 instance id that is not the scenario's instance

> _Note: this issue was identified against the code base at commit `554aa7c167625d1ee135dcbb77a17bfce1d1d5ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkspaceInstance

## Description
One cause.

Cause 1 of 1: GetWorkspaceInstance answers HTTP 200 with the right shape, but $.EC2ManagedInstance.InstanceId does not carry the managed instance the WorkSpace Instance of this scenario IS — it carries an id unrelated to the one the scenario established for that instance, so the fixture's bound managed-instance id (`{{ec2_id}}`) is not satisfied at the later read. Fixture workspaces-instances-managed-instance-allocated-and-running, step task#9.

AWS: Smithy (services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json) — GetWorkspaceInstance is @readonly, input WorkspaceInstanceId (required, len 15..70, pattern ^wsinst-[0-9a-zA-Z]{8,63}$), output member EC2ManagedInstance -> structure EC2ManagedInstance { InstanceId: String }, documented as "Unique identifier of the managed EC2 instance" / "Details of the associated EC2 managed instance". CreateWorkspaceInstance is documented as "Launches a new WorkSpace Instance", so the managed instance is the EC2 instance that launch produced and its InstanceId is the id Amazon EC2 minted for it. The identity requirement is therefore: for one WorkSpace Instance id, every read of it reports the SAME managed instance id, and that id is the one Amazon EC2 holds for the launch (ec2:DescribeInstances resolves it). The literal id string is a per-run generated value and is NOT the requirement — which is exactly why the corpus pins it as the scenario variable `{{ec2_id}}` instead of a literal; what is required is that the id reported at this step is the id the scenario already established for this instance.

Emulator: at task#9 the replay reports `$.EC2ManagedInstance.InstanceId: value_mismatch (expected '{{ec2_id}}', got 'i-02044c45f31b4b5eb')` — status 200 expected and 200 served, every other member of the response matching, and the managed-instance id alone diverging: the value served is not the scenario's bound managed-instance id, i.e. the id this read reports is not the one the earlier step of the same lifecycle established (the binding for `{{ec2_id}}` was never satisfied, so either the step that establishes the id did not report one and this read invented/served a different one, or the id behind the record changed between reads of the same wsinst- id).

Why: a client reads EC2ManagedInstance.InstanceId to reach the instance behind its WorkSpace Instance — it hands the id to ec2:DescribeInstances, ec2:CreateTags, ec2:StopInstances, or correlates it with the id it saw on a previous poll of the same WorkSpace Instance. An id that is not the one the instance was established with makes every one of those act on the wrong instance or on none: the describe resolves nothing (or another instance), and polling code that compares the id across reads concludes the WorkSpace Instance was replaced. The failure is silent, because the status is 200 and the body is shaped correctly.

Fix: GetWorkspaceInstance's handler and the state that backs the managed-instance id — the handler maps record.ec2_instance_id into EC2ManagedInstance, and the record's id is written once from the launch hop's result, so the defect is in whichever of those two does not preserve the identity across the lifecycle: the read must report the id established for THAT record, and no read may serve an id the launch did not produce for it.

Traces: workspaces-instances-managed-instance-allocated-and-running#task#9 (GetWorkspaceInstance, expected 200 / got 200, $.EC2ManagedInstance.InstanceId value_mismatch).

Not covered by the one open issue for this service, 20261207T191307Z-workspaces-instances-listinstancetypes-serves-an-empty-instance-type.md: that is the empty ListInstanceTypes catalog, a different operation and a different cause.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): 32 steps, 28 passed, 2 mismatched.

Cluster: service=workspaces-instances | GetWorkspaceInstance | status=200->200 | keys=$.EC2ManagedInstance.InstanceId
  fixture_id: workspaces-instances-managed-instance-allocated-and-running
  step_key:   task#9
  verdict:    mismatch
  expected_status: 200   actual_status: 200
  detail: "$.EC2ManagedInstance.InstanceId: value_mismatch (expected '{{ec2_id}}', got 'i-02044c45f31b4b5eb')"
  affected: [workspaces-instances-managed-instance-allocated-and-running#task#9] (1)
  stub_path: (none)   owned_by: (none)

Expected: $.EC2ManagedInstance.InstanceId == the managed EC2 instance id established for this WorkSpace Instance earlier in the scenario (the corpus variable `{{ec2_id}}`), i.e. the id Amazon EC2 minted for the launch this WorkSpace Instance is.
Actual:   an unrelated instance id ('i-02044c45f31b4b5eb' on this run — a per-run value; the defect is the mismatch with the scenario's instance, not this literal string).

Model evidence (smithy_query, model_path services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json):
  GetWorkspaceInstance: @readonly; output { WorkspaceInstanceId, ProvisionState, EC2ManagedInstance, EC2InstanceErrors, WorkspaceInstanceErrors, BillingConfiguration }
  shape EC2ManagedInstance: structure { InstanceId: String — "Unique identifier of the managed EC2 instance." }, doc "Represents an EC2 instance managed by WorkSpaces."

Code path (citations only): services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/get_workspace_instance.rs:204-209 maps record.ec2_instance_id into EC2ManagedInstance; src/state.rs:1568 holds ec2_instance_id and src/state.rs:1620-1623 (WorkspaceInstanceRecord::launched) writes it from the launch result produced by src/state/managed_ec2_instance.rs:253-315 (ec2:RunInstances over the in-process callback).

## Steps to Reproduce
1. git clone the project and boot the emulator built from the checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Replay fixture workspaces-instances-managed-instance-allocated-and-running in order and stop at step task#9 (GetWorkspaceInstance for the wsinst- id created earlier in the fixture).
4. Compare $.EC2ManagedInstance.InstanceId in that 200 response against the managed-instance id the fixture established for the same WorkSpace Instance earlier in the scenario (the corpus variable `{{ec2_id}}`), and against what ec2:DescribeInstances holds for the launch.
5. Observed: the ids differ — the read serves an instance id that is not the scenario's managed instance ('i-02044c45f31b4b5eb' on this run). Expected: the same id for every read of that WorkSpace Instance, and the id Amazon EC2 holds for its launch.
