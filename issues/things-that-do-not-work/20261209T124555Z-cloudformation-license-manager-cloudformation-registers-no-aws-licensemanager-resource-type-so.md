Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__license-manager.deploy-license-configuration-round-trip-update-in-place-then-stack-delete cloudformation__license-manager.deploy-license-manager-grant-to-own-account-rejected cloudformation__license-manager.deploy-license-manager-license-round-trip-checkout-then-stack-delete cloudformation__license-manager.deploy-license-manager-license-unknown-entitlement-unit-rejected
Issue-Key: cloudformation__license-manager|CreateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation registers no AWS::LicenseManager::* resource type, so every License Manager stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry contains none of AWS::LicenseManager::LicenseConfiguration, AWS::LicenseManager::License or AWS::LicenseManager::Grant.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>, ...]` under code `ValidationError` and HTTP 400 is reserved for types that do not exist. Smithy: CreateStack models AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry is not in the Smithy model (recorded behavior only) — the recordings show the license configuration, license and grant provisioned, updated in place, checked out, and removed with the stack, and the negative cases refused by License Manager's own validation.
Emulator: every CreateStack carrying one of these types is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [...]`; fixed text `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, names echoed from the request template.
Why: a client cannot manage licenses, license configurations or grants through CloudFormation at all. Because the refusal happens during template validation, the in-place configuration update, the license checkout, the self-account grant refusal and the unknown-entitlement-unit refusal are all unreachable.
Fix: the CloudFormation resource-type registry and the CreateStack/UpdateStack template-validation stage, plus AWS::LicenseManager::* provisioning handlers wired to the licensemanager service state.
Traces: all four failing checks in trace_ids.

## Evidence
Expected: CreateStack returns a StackId and the License Manager resources reach a terminal stack status.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::LicenseManager::LicenseConfiguration]`, `... [AWS::LicenseManager::License, AWS::LicenseManager::Grant]`, `... [AWS::LicenseManager::License]` (x2).

## Steps to Reproduce
1. Replay the four checks in trace_ids.
2. CreateStack with a template declaring an AWS::LicenseManager::LicenseConfiguration, License or Grant.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [...]` instead of a StackId.
