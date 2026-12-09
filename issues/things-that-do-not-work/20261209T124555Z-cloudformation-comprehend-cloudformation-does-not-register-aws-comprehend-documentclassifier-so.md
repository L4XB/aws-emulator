Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack
Issue-Key: cloudformation__comprehend|UpdateStack|ValidationError
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# CloudFormation does not register AWS::Comprehend::DocumentClassifier, so UpdateStack refuses the template

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry does not contain AWS::Comprehend::DocumentClassifier.
AWS: CloudFormation accepts a template declaring any type in its resource specification and provisions it; `Template format error: Unrecognized resource types: [<Type>]` with code `ValidationError` and HTTP 400 is reserved for types that genuinely do not exist. Smithy: UpdateStack (like CreateStack) models InsufficientCapabilitiesException and TokenAlreadyExistsException, with `ValidationError` as CloudFormation's common 400 code; the registry itself is not in the Smithy model (recorded behavior only) — the recording shows the document classifier trained, read back, and removed with the stack.
Emulator: UpdateStack is refused with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::Comprehend::DocumentClassifier]`; the fixed text is `Template format error: Unrecognized resource types: [` + the comma-joined unknown type names + `]`, the names echoed from the request template.
Why: a client cannot add a Comprehend document classifier to a stack — the whole template is rejected during validation, so the classifier is never trained and the stack cannot evolve.
Fix: the CloudFormation resource-type registry / the UpdateStack and CreateStack template-validation stage, plus an AWS::Comprehend::DocumentClassifier provisioning handler wired to the comprehend service state. The open issue 20261109T213720Z-cloudformation-comprehend-aws-comprehend-flywheel-is-not-a.md covers Flywheel and EntityRecognizer, not DocumentClassifier.
Traces: cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack.

## Evidence
Expected: UpdateStack accepts the template and the classifier reaches CREATE_COMPLETE, then reads back through Comprehend.
Actual: `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::Comprehend::DocumentClassifier]`.

## Steps to Reproduce
1. Replay cloudformation__comprehend.deploy-document-classifier-trains-reads-back-and-goes-with-stack.
2. UpdateStack (or CreateStack) with a template declaring an AWS::Comprehend::DocumentClassifier resource.
3. Observe HTTP 400 ValidationError `Template format error: Unrecognized resource types: [AWS::Comprehend::DocumentClassifier]`.
