Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal appconfig__cloudformation.deploy-cfn-appconfig-hosted-configuration-version-round-trip-and-replacement appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected
Issue-Key: appconfig__cloudformation|CreateStack|ValidationError
Issue-Key: appconfig__cloudformation.deploy-cfn-appconfig-hosted-configuration-version-round-trip-and-replacement|run#11|AssertionError|assert (out["DocRef"], out["DocVersion"]) == ("1", "1"), (
Issue-Key: appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected|run#10|AssertionError|assert base["ValidVersion"] == "1", f"first version Ref {base['ValidVersion']!r}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# AppConfig CloudFormation: AWS::AppConfig::ExperimentRun unregistered, and HostedConfigurationVersion Ref is not the composite id

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the AppConfig + CloudFormation surface.

Cause 1 of 2: CloudFormation does not register AWS::AppConfig::ExperimentRun.
AWS: a template declaring a type in CloudFormation's resource specification is accepted and provisioned; `Template format error: Unrecognized resource types: [<Type>]` with code `ValidationError` / HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExists/InsufficientCapabilities/LimitExceeded/TokenAlreadyExists and `ValidationError` is CloudFormation's common 400; the type registry is not modelled (recorded behavior only) — the recordings show the experiment run being provisioned, updated and stopped on removal.
Emulator: CreateStack is refused with HTTP 400 `ValidationError` and `Template format error: Unrecognized resource types: [AWS::AppConfig::ExperimentRun]` (fixed text plus the type names echoed from the template).
Why: a client cannot deploy an AppConfig experiment run through CloudFormation; the whole template is rejected, so neither the round trip nor the rolled-back update path exists.
Fix: the CloudFormation resource-type registry / template validator plus an AWS::AppConfig::ExperimentRun provisioning handler.
Traces: appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-description-and-exposure-in-one-update-rolled-back, appconfig__cloudformation.deploy-cfn-appconfig-experiment-run-round-trip-update-then-stop-on-removal.

Cause 2 of 2: AWS::AppConfig::HostedConfigurationVersion's Ref (physical id) and VersionNumber do not match AppConfig.
AWS: Ref on a hosted configuration version returns the composite identifier `<ApplicationId>/configurationprofile/<ConfigurationProfileId>/hostedconfigurationversion/<VersionNumber>` and GetAtt VersionNumber returns the version AppConfig minted; the ids in it come from the created application and profile and the version is service-assigned.
Emulator: Ref is a pipe-joined triple of the form `<app-id>|<profile-id>|<version>`, which is not AppConfig's identifier form.
Why: a client that feeds the Ref back into GetHostedConfigurationVersion, or builds an ARN from it, gets an id AppConfig cannot resolve; cross-stack references to a hosted version break.
Fix: the AWS::AppConfig::HostedConfigurationVersion resource provider's physical-id construction (and the GetAtt VersionNumber projection).
Traces: appconfig__cloudformation.deploy-cfn-appconfig-hosted-configuration-version-round-trip-and-replacement, appconfig__cloudformation.deploy-cfn-appconfig-hosted-feature-flags-version-with-non-boolean-enabled-rejected.

## Evidence
Cause 1 — expected: CreateStack returns a StackId and the experiment run reaches CREATE_COMPLETE. Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::AppConfig::ExperimentRun]`.
Cause 2 — `AssertionError: Ref 'ho65pb1|algcbw8|1', GetAtt VersionNumber '1'` and `AssertionError: first version Ref 'ho65pb1|algcbw8|1'` — the Ref is a `|`-joined triple, not AppConfig's `<app>/configurationprofile/<profile>/hostedconfigurationversion/<n>` identifier.

## Steps to Reproduce
1. Replay the checks in trace_ids.
2. Cause 1: CreateStack with an AWS::AppConfig::ExperimentRun resource; observe the 400 ValidationError.
3. Cause 2: deploy an AWS::AppConfig::Application + ConfigurationProfile + HostedConfigurationVersion and read the version resource's Ref; compare its shape to AppConfig's composite identifier.
