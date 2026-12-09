Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amp__cloudformation.deploy-aps-anomaly-detector-round-trip-then-child-and-stack-delete amp__cloudformation.deploy-aps-anomaly-detector-unaggregated-query-rejected amp__cloudformation.deploy-aps-resource-policy-grants-query-to-policyless-role-denied-without amp__cloudformation.deploy-aps-resource-policy-round-trip-then-child-and-stack-delete amp__cloudformation.deploy-aps-workspace-round-trip-then-alias-update-and-stack-delete amp__cloudformation.deploy-rule-groups-namespace-in-missing-workspace-rejected amp__cloudformation.deploy-rule-groups-namespace-round-trip-then-child-and-stack-delete
Issue-Key: amp__cloudformation|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register any AWS::APS::* resource type, so every Amazon Managed Prometheus stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::APS::Workspace, AWS::APS::AnomalyDetector, AWS::APS::ResourcePolicy or AWS::APS::RuleGroupsNamespace.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under error code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException, TokenAlreadyExistsException, and `ValidationError` is CloudFormation's common 400 code; the supported-type registry is not in the Smithy model, so for the registry itself this is recorded behavior only — the recordings show CreateStack returning a StackId and the APS resources reaching CREATE_COMPLETE.
Emulator: every CreateStack carrying an APS resource is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`. The fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`; the names are echoed from the request template (observed combinations include the workspace alone, workspace+anomaly detector, workspace+resource policy, workspace+rule groups namespace).
Why: a client cannot provision Amazon Managed Service for Prometheus through CloudFormation at all. Nothing in the stack is attempted, no stack is created, so workspace/alias updates, resource policies, rule-group namespaces and the child/stack delete paths are all unreachable.
Fix: the CloudFormation resource-type registry and template validator (the CreateStack/UpdateStack template-validation stage), plus AWS::APS::* provisioning handlers wired to the amp service state.
Traces: all seven failing checks listed in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the APS resources reach CREATE_COMPLETE.
Actual: botocore.exceptions.ClientError (ValidationError) when calling CreateStack: `Template format error: Unrecognized resource types: [AWS::APS::Workspace, AWS::APS::AnomalyDetector]` (and the variants `[AWS::APS::Workspace]`, `[AWS::APS::Workspace, AWS::APS::ResourcePolicy]`, `[AWS::APS::Workspace, AWS::APS::RuleGroupsNamespace]`).

## Steps to Reproduce
1. Replay the behavioral checks in trace_ids.
2. Call CreateStack with a template whose Resources block declares an AWS::APS::Workspace (optionally with AWS::APS::AnomalyDetector / ResourcePolicy / RuleGroupsNamespace).
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
