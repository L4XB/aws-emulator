Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.create-association-windows-only-document-on-linux-node-rejected ssm.create-association-batch-windows-only-document-on-a-linux-node-refused ssm.update-association-made-with-instance-id-rejected ssm.update-association-output-bucket-that-does-not-exist-rejected ssm.update-association-stale-association-version-rejected ssm.update-association-unknown-document-version-rejected
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.create-association-windows-only-document-on-linux-node-rejected|_association_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, but the association was created: {made!r}")
Issue-Key: ssm.create-association-batch-windows-only-document-on-a-linux-node-refused|_refusal#10|AssertionError|raise AssertionError(f"expected the entry to be refused, but the call answered {result!r}")
Issue-Key: ssm.update-association-made-with-instance-id-rejected|_refused#6|AssertionError|raise AssertionError(f"expected a refusal, got {reply!r}")
Issue-Key: ssm.update-association-output-bucket-that-does-not-exist-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ssm.update-association-stale-association-version-rejected|run#17|AssertionError|assert got == (
Issue-Key: ssm.update-association-unknown-document-version-rejected|run#16|AssertionError|assert got == ("InvalidDocumentVersion", "Document version: 3 is invalid, latest version is 2"), (
Issue-Commit: 9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490

# ssm: 5 causes — State Manager accepts four association requests AWS refuses, and two association refusal messages are emulator-authored

> _Note: this issue was identified against the code base at commit `9753d1f86d9d6f9f0fcc7455b6bcaf7617a07490`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateAssociation

## Description
Five net-new causes in State Manager's association create/update path. Three accept a request AWS refuses outright; two return the wrong refusal message. The fixed issue 20261127T234429Z-ssm-state-manager-association-reads-omit-targets-and-association.md concerns association READ projections and a different refusal set; it does not cover any cause below.

Cause 1 of 5: no document platform-type check — a Windows-only document is associated with a Linux managed node.
AWS: CreateAssociation and CreateAssociationBatch refuse a document whose PlatformTypes exclude the node's platform. Code UnsupportedPlatformType (Smithy: `The document doesn't support the platform type of the given managed node IDs. For example, you sent an document for a Windows managed node to a Linux node.`), HTTP 400, message `Cannot perform operation for instance id <instance-id> of platform type <platform>` — fixed text `Cannot perform operation for instance id ` and ` of platform type `; the variable parts are the target node's id and the node's registered PlatformType. For CreateAssociationBatch the refusal is the operation-level error, not a Failed[] entry. No association is stored.
Emulator: both operations answer HTTP 200 and store the association — CreateAssociation returns an AssociationDescription at version 1 with Overview {Status: Pending, DetailedStatus: Creating}, and CreateAssociationBatch returns the entry under Successful with no Failed entries. The node's PlatformType and the document's PlatformTypes are never compared.
Why: a client gets a bound association that can never run, instead of the immediate refusal AWS gives; fleet code that relies on UnsupportedPlatformType to pick the right document per platform silently mis-targets every node, and ListAssociations then reports associations AWS would not hold.
Fix: the shared association-creation validation used by the CreateAssociation and CreateAssociationBatch op handlers in the SSM crate must gate on the document's PlatformTypes against the target node's PlatformType.
Traces: ssm.create-association-windows-only-document-on-linux-node-rejected, ssm.create-association-batch-windows-only-document-on-a-linux-node-refused.

Cause 2 of 5: UpdateAssociation accepts an update to an association created with InstanceId.
AWS: an association created through the InstanceId form is not updatable. UpdateAssociation on it is refused HTTP 400, code InvalidUpdate (Smithy: `The update isn't valid.`), message `Update not supported for the association that was created with instance id.` — fixed text with no variable part. The association is left untouched (still AssociationVersion '1', no ScheduleExpression).
Emulator: answers HTTP 200, mints AssociationVersion '2' and stores the new ScheduleExpression.
Why: the caller believes a schedule was attached to an InstanceId association that AWS would never carry one on, so emulated and real state diverge permanently from that point and the InvalidUpdate branch is dead.
Fix: UpdateAssociation's precondition check (the UpdateAssociation op handler in the SSM crate) must refuse when the stored association carries an InstanceId binding.
Traces: ssm.update-association-made-with-instance-id-rejected.

Cause 3 of 5: UpdateAssociation accepts an OutputLocation naming a bucket that does not exist.
AWS: an S3 output bucket that does not exist is refused with code InvalidOutputLocation and an EMPTY message — Smithy's InvalidOutputLocation shape carries NO Message member at all, so the refusal is the code alone, HTTP 400. The association keeps its previous version and its previous OutputLocation.
Emulator: answers HTTP 200, mints AssociationVersion '2' and stores the OutputLocation naming the absent bucket.
Why: command output is silently configured to a destination that cannot receive it; the caller is never told the bucket is wrong, and a later run loses its output with no diagnosis.
Fix: UpdateAssociation's OutputLocation validation (the UpdateAssociation op handler in the SSM crate) must resolve the named bucket before storing, and emit the message-less InvalidOutputLocation.
Traces: ssm.update-association-output-bucket-that-does-not-exist-rejected.

Cause 4 of 5: the stale-AssociationVersion refusal returns the model's prose instead of AWS's message.
AWS: UpdateAssociation naming a superseded AssociationVersion is refused with code InvalidAssociationVersion and message `Version <n> provided for association <association-id> is not latest. Please provide the latest version to update association <association-id>` — fixed text `Version `, ` provided for association `, ` is not latest. Please provide the latest version to update association `; the variable parts are the submitted version number and the association id from the request (the id appears twice).
Emulator: correct code, but the message is the Smithy shape's documentation verbatim: `The version you specified isn't valid. Use ListAssociationVersions to view all versions of an association according to the association ID. Or, use the $LATEST parameter to view the latest version of the association.` — it names neither the version nor the association.
Why: the caller is not told which version it sent or which association refused, and the text differs from AWS's, so message assertions and operator tooling diverge.
Fix: UpdateAssociation's version-precondition refusal construction (the UpdateAssociation op handler in the SSM crate) must format AWS's message rather than fall back to the error shape's doc string.
Traces: ssm.update-association-stale-association-version-rejected.

Cause 5 of 5: the unknown-DocumentVersion refusal message is emulator-authored.
AWS: pinning an association to a DocumentVersion the document does not have is refused with code InvalidDocumentVersion and message `Document version: <n> is invalid, latest version is <latest>` — fixed text `Document version: `, ` is invalid, latest version is `; the variable parts are the submitted version and the document's current latest version. The message does NOT name the document.
Emulator: correct code, but message `Document <name> has no version '<n>'`, which names the document and quotes the version instead of reporting the latest version.
Why: the caller loses the latest-version value AWS supplies for the retry, and the message differs from AWS's wording.
Fix: UpdateAssociation's DocumentVersion resolution refusal (the UpdateAssociation op handler in the SSM crate).
Traces: ssm.update-association-unknown-document-version-rejected.

## Evidence
Cause 1: CreateAssociation(Name=<windows-only doc>, InstanceId=<linux node>) answered 200 with {'AssociationVersion': '1', 'AssociationId': '7d176c24-...', 'Overview': {'Status': 'Pending', 'DetailedStatus': 'Creating'}}; expected code 'UnsupportedPlatformType' with message 'Cannot perform operation for instance id <node-id> of platform type Linux'. CreateAssociationBatch(Entries=[{Name: <windows-only doc>, InstanceId: <linux node>}]) answered 200 with {'Successful': [{..., 'AssociationVersion': '1', 'AssociationId': '3a1a9b2d-...'}], 'Failed': []}; the document's DescribeDocument reports PlatformTypes ['Windows'] and the node registers PlatformType 'Linux'.
Cause 2: UpdateAssociation(AssociationId=<created via InstanceId>, ScheduleExpression='rate(1 day)') answered 200 with AssociationVersion '2' and the schedule stored; expected (400, 'InvalidUpdate', 'Update not supported for the association that was created with instance id.').
Cause 3: UpdateAssociation(..., OutputLocation={'S3Location': {'OutputS3BucketName': '<absent bucket>', 'OutputS3KeyPrefix': 'second'}}) answered 200 with AssociationVersion '2' and that OutputLocation echoed back; expected ('InvalidOutputLocation', '') with no message.
Cause 4: expected ('InvalidAssociationVersion', 'Version 1 provided for association <id> is not latest. Please provide the latest version to update association <id>'); got ('InvalidAssociationVersion', "The version you specified isn't valid. Use ListAssociationVersions to view all versions of an association according to the association ID. Or, use the $LATEST parameter to view the latest version of the association.").
Cause 5: expected ('InvalidDocumentVersion', 'Document version: 3 is invalid, latest version is 2'); got ('InvalidDocumentVersion', "Document <name> has no version '3'").

## Steps to Reproduce
1. CreateDocument a schema-1.2 Command document whose only runtimeConfig plugin is aws:applications (DescribeDocument reports PlatformTypes ['Windows']), and a Linux document. Launch an Amazon Linux node with an instance profile carrying AmazonSSMManagedInstanceCore and wait for PingStatus Online / PlatformType 'Linux'.
2. CreateAssociation(Name=<windows doc>, InstanceId=<node>) and CreateAssociationBatch(Entries=[{Name: <windows doc>, InstanceId: <node>}]) — expect UnsupportedPlatformType and no stored association (Cause 1).
3. CreateAssociationBatch(Entries=[{Name: <schema-1.2 doc>, InstanceId: <node>}]), then UpdateAssociation(AssociationId=<that id>, ScheduleExpression='rate(1 day)') — expect 400 InvalidUpdate (Cause 2).
4. CreateAssociation with Targets + an existing OutputLocation bucket, then UpdateAssociation with OutputLocation naming a bucket that does not exist — expect InvalidOutputLocation with an empty message and version unchanged (Cause 3).
5. CreateAssociation, UpdateAssociation(AssociationVersion='1') to reach version 2, then UpdateAssociation(AssociationVersion='1') again — compare the InvalidAssociationVersion message (Cause 4).
6. On a two-version document, UpdateAssociation(..., DocumentVersion='3') — compare the InvalidDocumentVersion message (Cause 5).
