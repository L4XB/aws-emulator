Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__pcs.deploy-named-cluster-networking-change-rejected-while-node-group-rename-replaces-it cloudformation__pcs.deploy-pcs-queue-name-over-maximum-length-rejected cloudformation__pcs.deploy-pcs-queue-read-back-tag-update-then-queue-and-stack-delete
Issue-Key: cloudformation__pcs|CreateStack|ValidationError
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# CloudFormation rejects every template containing AWS::PCS::Cluster, AWS::PCS::ComputeNodeGroup or AWS::PCS::Queue as an unrecognized resource type, so no PCS resource can be deployed through a stack

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the emulator's CloudFormation resource-type registry does not carry the AWS::PCS::* resource types, so CreateStack refuses the template outright at validation time.

AWS: CloudFormation supports the AWS PCS resource types `AWS::PCS::Cluster`, `AWS::PCS::ComputeNodeGroup` and `AWS::PCS::Queue`. A CreateStack whose template declares them is accepted — it returns 200 with a StackId and the stack proceeds to CREATE_IN_PROGRESS / CREATE_COMPLETE, provisioning the corresponding PCS resources and exposing their `Id` via Fn::GetAtt. `Template format error: Unrecognized resource types: [...]` is the response AWS gives only for types it genuinely does not know; the recorded runs reach stack completion and then read the cluster/queue back through the PCS API, so these types are recognized. (Recorded behavior only for the exact provisioning sequence; the refusal above is what the emulator returned.)
Emulator: CreateStack answers HTTP 400 with code `ValidationError` and message `Template format error: Unrecognized resource types: [AWS::PCS::Cluster, AWS::PCS::ComputeNodeGroup]` — fixed text `Template format error: Unrecognized resource types: [` + `]`, with the bracketed comma-separated list being exactly the types the template used that the registry lacks (so the same defect reports `[AWS::PCS::Cluster]` or `[AWS::PCS::Cluster, AWS::PCS::Queue]` depending on the template). No stack is created, so all three checks abort on their very first call.
Why: a client cannot manage AWS PCS declaratively at all — the entire infrastructure-as-code path for PCS is closed, and a legitimate template is reported as malformed, which sends the caller looking for a template bug that does not exist. It also masks every downstream behavior these checks cover: stack-update replacement when a node group is renamed, rejection of an immutable cluster-networking change, Fn::GetAtt of Cluster.Id / Queue.Id / ComputeNodeGroup.Id, tag updates on a stack-owned queue, and the PCS resources disappearing on stack delete (GetCluster then answering ResourceNotFoundException with "AWS PCS couldn't find the cluster you specified.").
Fix: the CloudFormation resource-type registry plus a resource provider for each type — register `AWS::PCS::Cluster`, `AWS::PCS::ComputeNodeGroup` and `AWS::PCS::Queue` with their create/update/delete handlers (mapped onto the PCS control-plane operations), their `Id` readonly attribute for Fn::GetAtt, and the replace-vs-update classification for each property (name changes replace; cluster networking is immutable).
Traces: all three cloudformation__pcs checks below.

## Evidence
CreateStack with a template declaring AWS::PCS::Cluster + AWS::PCS::ComputeNodeGroup (alongside AWS::EC2::VPC/Subnet/LaunchTemplate resources that are recognized):
  expected: 200 with a StackId; stack reaches CREATE_COMPLETE; Outputs carry Fn::GetAtt Cluster.Id and Group.Id.
  actual:   400 ValidationError — "Template format error: Unrecognized resource types: [AWS::PCS::Cluster, AWS::PCS::ComputeNodeGroup]"

Same call with a template declaring only AWS::PCS::Cluster:
  actual:   400 ValidationError — "Template format error: Unrecognized resource types: [AWS::PCS::Cluster]"

Same call with a template declaring AWS::PCS::Cluster + AWS::PCS::Queue:
  actual:   400 ValidationError — "Template format error: Unrecognized resource types: [AWS::PCS::Cluster, AWS::PCS::Queue]"

In every case botocore raises ClientError on CreateStack before any stack exists, so no stack id, no events and no PCS resources are produced; the bracketed list is just the set of PCS types the submitted template used.

## Steps to Reproduce
1. Write a template with `Resources: { Cluster: { Type: AWS::PCS::Cluster, Properties: { Name: c1, Scheduler: {Type: SLURM, Version: '25.05'}, Size: SMALL, Networking: {SubnetIds: [<subnet>], SecurityGroupIds: [<sg>]} } } }`.
2. `aws cloudformation create-stack --stack-name pcs-test --template-body file://t.json`.
3. The emulator answers 400 ValidationError "Template format error: Unrecognized resource types: [AWS::PCS::Cluster]" instead of creating the stack.
4. Repeat with AWS::PCS::ComputeNodeGroup and AWS::PCS::Queue added — each unregistered type is listed in the same message.
5. Equivalently, replay the three cloudformation__pcs checks in trace_ids from the behavioral suite; each fails on its first CreateStack.
