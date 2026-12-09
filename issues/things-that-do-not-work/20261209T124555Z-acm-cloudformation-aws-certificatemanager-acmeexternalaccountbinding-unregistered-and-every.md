Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation.deploy-acme-endpoint-certificate-tags-replace-denied-by-stack-policy acm__cloudformation.deploy-acme-external-account-binding-role-change-replaces-binding acm__cloudformation.deploy-cfn-acme-eab-endpoint-arn-change-replaces-binding acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected acm__cloudformation.deploy-cfn-certificate-san-change-replaces-certificate acm__cloudformation.deploy-cfn-certificate-validation-domain-change-replaces-certificate
Issue-Key: acm__cloudformation.deploy-acme-endpoint-certificate-tags-replace-denied-by-stack-policy|run#13|AssertionError|assert status == "UPDATE_COMPLETE", f"stack settled at {status!r}, expected UPDATE_COMPLETE"
Issue-Key: acm__cloudformation|UpdateStack|ValidationError
Issue-Key: acm__cloudformation|CreateStack|ValidationError
Issue-Key: acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected|run#15|AssertionError|assert status == "UPDATE_COMPLETE", f"the Contact change set ended in {status!r}"
Issue-Key: acm__cloudformation.deploy-cfn-certificate-san-change-replaces-certificate|run#23|AssertionError|assert status == "UPDATE_COMPLETE", f"tag-only update ended in {status!r}"
Issue-Key: acm__cloudformation.deploy-cfn-certificate-validation-domain-change-replaces-certificate|run#22|AssertionError|assert status == "UPDATE_COMPLETE", f"tag-only update ended in {status!r}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# ACM CloudFormation: AWS::CertificateManager::AcmeExternalAccountBinding unregistered, and every in-place/tag-only certificate update rolls back

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in the ACM + CloudFormation surface. (The open issue 20261209T095855Z-acm-cloudformation-ec2-iam-s3-createstack-refuses-aws.md covers AWS::EC2::EnclaveCertificateIamRoleAssociation only; neither cause below is covered by it.)

Cause 1 of 2: CloudFormation does not register AWS::CertificateManager::AcmeExternalAccountBinding.
AWS: CloudFormation accepts a template whose Resources block declares a resource type that exists in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` with error code `ValidationError` and HTTP 400 is reserved for types that genuinely do not exist. Smithy: CreateStack/UpdateStack model AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException; `ValidationError` is CloudFormation's common 400 code. The registry of supported types is not in the Smithy model (recorded behavior only): the recordings show CreateStack/UpdateStack succeeding and the binding being provisioned.
Emulator: both CreateStack and UpdateStack are refused with HTTP 400 `ValidationError` and message `Template format error: Unrecognized resource types: [AWS::CertificateManager::AcmeExternalAccountBinding]`. Fixed text of that message is `Template format error: Unrecognized resource types: [` + the comma-joined list of unknown types + `]`; the type names are taken from the request's template, so the message is correct in shape but must not be produced for this type at all.
Why: a client that models an ACME external account binding in CloudFormation cannot create or update the stack at all — the whole template is rejected before any resource is attempted, so none of the certificate lifecycle works.
Fix: the CloudFormation resource-type registry / template-validation stage (the CreateStack and UpdateStack handlers' template validator) plus a provisioning handler for the type.
Traces: acm__cloudformation.deploy-acme-external-account-binding-role-change-replaces-binding, acm__cloudformation.deploy-cfn-acme-eab-endpoint-arn-change-replaces-binding.

Cause 2 of 2: a stack update that only changes tags, or that changes a property AWS applies in place, ends in UPDATE_ROLLBACK_COMPLETE.
AWS: a stack update whose only change is to Tags, or to a property the resource provider supports updating, reaches UPDATE_COMPLETE; a replacement-requiring change reaches UPDATE_COMPLETE after the resource is replaced. UPDATE_ROLLBACK_COMPLETE is reserved for an update whose resource call actually failed. Recorded behavior only (CloudFormation's Smithy model does not describe update semantics); the recordings show UPDATE_COMPLETE.
Emulator: the update settles at `UPDATE_ROLLBACK_COMPLETE` instead of `UPDATE_COMPLETE` for tag-only updates and for change-set-driven property updates of ACM certificate and ACME endpoint resources.
Why: a client can never retag or evolve an ACM-backed stack — every such deploy appears to fail and silently reverts, and tooling that waits for UPDATE_COMPLETE hangs or reports failure.
Fix: the ACM resource providers' update path (in-place update and replacement planning) under the CloudFormation provisioning engine.
Traces: acm__cloudformation.deploy-acme-endpoint-certificate-tags-replace-denied-by-stack-policy, acm__cloudformation.deploy-cfn-acme-endpoint-authorization-behavior-replacement-rejected, acm__cloudformation.deploy-cfn-certificate-san-change-replaces-certificate, acm__cloudformation.deploy-cfn-certificate-validation-domain-change-replaces-certificate.

## Evidence
Cause 1 — expected: CreateStack/UpdateStack accept the template and provision the binding. Actual: botocore.exceptions.ClientError (ValidationError) `Template format error: Unrecognized resource types: [AWS::CertificateManager::AcmeExternalAccountBinding]` on both CreateStack and UpdateStack.

Cause 2 — expected stack status UPDATE_COMPLETE. Actual: `AssertionError: stack settled at 'UPDATE_ROLLBACK_COMPLETE', expected UPDATE_COMPLETE`; `AssertionError: the Contact change set ended 'UPDATE_ROLLBACK_COMPLETE'`; `AssertionError: tag-only update ended 'UPDATE_ROLLBACK_COMPLETE'` (twice).

## Steps to Reproduce
1. Replay the behavioral suite checks listed in trace_ids against the emulator.
2. Cause 1: CreateStack with a template declaring a resource of type AWS::CertificateManager::AcmeExternalAccountBinding; observe the 400 ValidationError instead of a stack id and a provisioned resource.
3. Cause 2: CreateStack a stack containing an AWS::CertificateManager::Certificate (or ACME endpoint) resource, wait for CREATE_COMPLETE, then UpdateStack with only the Tags changed; observe UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE.
