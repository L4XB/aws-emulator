Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appstream__cloudformation.deploy-appstream-appblock-appstream2-packaging-active-with-post-setup-script-and-tag-removal appstream__cloudformation.deploy-appstream-appblock-round-trip-tag-update-and-stack-delete appstream__cloudformation.deploy-appstream-appblock-setup-script-timeout-over-maximum-rejected appstream__cloudformation.deploy-appstream-appblock-source-object-not-granted-to-appstream-rejected appstream__cloudformation.deploy-appstream-application-entitlement-association-missing-entitlement-rejected appstream__cloudformation.deploy-appstream-application-entitlement-association-round-trip-child-drop-and-stack-delete appstream__cloudformation.deploy-appstream-application-missing-app-block-rejected appstream__cloudformation.deploy-appstream-application-round-trip-attribute-delete-and-stack-delete appstream__cloudformation.deploy-appstream-directoryconfig-duplicate-directory-name-rejected appstream__cloudformation.deploy-appstream-directoryconfig-round-trip-ou-update-in-place-and-delete appstream__cloudformation.deploy-appstream-entitlement-round-trip-update-then-child-and-stack-delete appstream__cloudformation.deploy-appstream-entitlement-second-attribute-rejected appstream__cloudformation.deploy-appstream-stackuserassociation-round-trip-child-drop-and-stack-delete appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete
Issue-Key: appstream__cloudformation|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::AppStream::* resource type, so every AppStream stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::AppStream::AppBlock, AWS::AppStream::Application, AWS::AppStream::ApplicationEntitlementAssociation, AWS::AppStream::DirectoryConfig, AWS::AppStream::Entitlement, AWS::AppStream::User or AWS::AppStream::StackUserAssociation.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, and `ValidationError` is CloudFormation's common 400 code; the registry is not modelled, so for the registry this is recorded behavior only — the recordings show CreateStack returning a StackId and the AppStream resources reaching CREATE_COMPLETE (or the stack rolling back for the intended per-property reason).
Emulator: every CreateStack carrying an AppStream resource is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`. The fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, with the names echoed from the request template.
Why: a client cannot provision any AppStream 2.0 resource through CloudFormation. Because the refusal happens during template validation, every downstream behaviour the checks target — setup-script timeout limits, missing-entitlement and missing-app-block refusals, duplicate directory names, second-attribute refusals, OU in-place updates, tag updates and child/stack deletes — is unreachable.
Fix: the CloudFormation resource-type registry and the CreateStack/UpdateStack template-validation stage, plus AWS::AppStream::* provisioning handlers wired to the appstream service state.
Traces: all fourteen failing checks listed in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the AppStream resources reach a terminal stack status.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::AppStream::AppBlock]` and the variants `[AWS::AppStream::DirectoryConfig]`, `[AWS::AppStream::Entitlement]`, `[AWS::AppStream::AppBlock, AWS::AppStream::Application]`, `[AWS::AppStream::Entitlement, AWS::AppStream::AppBlock, AWS::AppStream::Application]`, `[AWS::AppStream::Entitlement, AWS::AppStream::AppBlock, AWS::AppStream::Application, AWS::AppStream::ApplicationEntitlementAssociation]`, `[AWS::AppStream::User, AWS::AppStream::StackUserAssociation]`.

## Steps to Reproduce
1. Replay the fourteen checks in trace_ids.
2. Call CreateStack with a template declaring any AWS::AppStream::* resource (e.g. AWS::AppStream::AppBlock).
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
