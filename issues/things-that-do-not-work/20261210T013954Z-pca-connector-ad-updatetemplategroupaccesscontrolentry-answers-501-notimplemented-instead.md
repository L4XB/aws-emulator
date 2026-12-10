Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pca-connector-ad.update-template-group-access-control-entry-unknown-template-not-found
Issue-Shape-Id: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Key: pca-connector-ad.update-template-group-access-control-entry-unknown-template-not-found|_assert_template_not_found#11|AssertionError|assert code == "ResourceNotFoundException", f"{call} answered {code!r}, expected ResourceNotFoundException"
Issue-Finder-Service: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Trace-Services: com.amazonaws.pcaconnectorad#PcaConnectorAd
Issue-Commit: 686945d1352bb5d6f6cac4207203a6f061aee630

# pca-connector-ad: UpdateTemplateGroupAccessControlEntry answers 501 NotImplemented instead of the modeled 404 ResourceNotFoundException for an unknown template

> _Note: this issue was identified against the code base at commit `686945d1352bb5d6f6cac4207203a6f061aee630`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTemplateGroupAccessControlEntry

## Description
One net-new root cause in the pca-connector-ad emulator.

Cause 1 of 1: UpdateTemplateGroupAccessControlEntry is still the generated scaffold stub and refuses every call with the emulator's own 501 `NotImplemented` channel, so it never reaches the not-found decision AWS makes for a template ARN that does not exist. Failing check: pca-connector-ad.update-template-group-access-control-entry-unknown-template-not-found.

AWS: Smithy (services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/smithy-model/com-amazonaws-pcaconnectorad-pcaconnectorad.json) binds UpdateTemplateGroupAccessControlEntry to PATCH /templates/{TemplateArn}/accessControlEntries/{GroupSecurityIdentifier} with success status 200 and an empty (Unit) output, and models exactly these errors: AccessDeniedException (403), ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ThrottlingException (429), ValidationException (400). `NotImplemented` is not among them, and 501 is not a modeled status for this operation. ResourceNotFoundException is documented as "The operation tried to access a nonexistent resource. The resource might not be specified correctly, or its status might not be ACTIVE." and carries three REQUIRED members: Message, ResourceId and ResourceType, where ResourceType is documented as one of `Connector`, `Template`, `TemplateGroupAccessControlEntry`, `ServicePrincipalName` or `DirectoryRegistration`. For a well-formed TemplateArn (it satisfies the modeled length 5..200 and pattern ^arn:[\w-]+:pca-connector-ad:[\w-]+:[0-9]+:connector\/<uuid>\/template\/<uuid>$, so modeled validation passes) that the caller's account never created, the update must be refused with HTTP 404, Error.Code `ResourceNotFoundException`, ResourceType `Template`, ResourceId set to the TemplateArn from the request, and a message whose FIXED text is `Template was not found: ` + the ARN + `.` — the only variable part is the template ARN echoed from the request. The refusal must not act as an upsert: a following GetTemplateGroupAccessControlEntry and GetTemplate on the same ARN must be refused the same way (404 / ResourceNotFoundException / ResourceType `Template` / ResourceId the requested ARN / the same message template). This is recorded behavior for the sibling reads in this suite, which already answer it.

Emulator: the call is refused with HTTP 501 and Error.Code `NotImplemented`, message `operation UpdateTemplateGroupAccessControlEntry is scaffolded but not implemented in this emulator`, and no ResourceId/ResourceType members at all (both None in the replay output). The check asserts the code first and fails: "UpdateTemplateGroupAccessControlEntry answered 'NotImplemented', expected ResourceNotFoundException". The scaffold marker is still on the handler file, whose handle body is a bare `Err(crate::scaffolded::Scaffolded::not_implemented("UpdateTemplateGroupAccessControlEntry"))`.

Why: a client cannot update an access control entry at all through this emulator, and a client that handles the modeled not-found case (to distinguish "template gone" from "entry absent", e.g. to recreate the template before retrying) sees an unmodeled 501 with no Code it knows and no ResourceId/ResourceType to key on. botocore surfaces it as a generic ClientError rather than ResourceNotFoundException, so retry/recovery branches written against AWS never run, and a 5xx class status also makes SDK retry policies treat a deterministic client error as a server fault.

Fix: implement the operation's handler, its not-found decision against the service state's template store, and the ResourceNotFoundException population (Message/ResourceId/ResourceType) in the operation's handler file, then delete the SCAFFOLDED marker so the stub inventory stops counting it. The modeled ResourceNotFoundException variant is already available on this operation's error channel.

Traces: pca-connector-ad.update-template-group-access-control-entry-unknown-template-not-found (handler: services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/update_template_group_access_control_entry.rs lines 186-204).

## Evidence
Expected (AWS, per the Smithy model and the sibling reads in this suite):
  HTTP 404
  Error.Code = ResourceNotFoundException
  Error.Message = "Template was not found: <the TemplateArn from the request>."  (fixed text "Template was not found: " and the trailing "."; the ARN is the request value)
  ResourceType = "Template"
  ResourceId = <the TemplateArn from the request>
and the refused update creates nothing: a following GetTemplateGroupAccessControlEntry and GetTemplate on the same ARN are refused identically.

Actual (emulator):
  HTTP 501
  Error.Code = NotImplemented
  Error.Message = "operation UpdateTemplateGroupAccessControlEntry is scaffolded but not implemented in this emulator"
  ResourceType = absent, ResourceId = absent

Replay assertion:
  AssertionError: UpdateTemplateGroupAccessControlEntry answered 'NotImplemented', expected ResourceNotFoundException

Source: services/service-com-amazonaws-pcaconnectorad-pcaconnectorad/src/ops/update_template_group_access_control_entry.rs:4 ("SCAFFOLDED, NOT IMPLEMENTED") and :203 (`Err(crate::scaffolded::Scaffolded::not_implemented("UpdateTemplateGroupAccessControlEntry"))`).

## Steps to Reproduce
1. Boot the emulator and point a botocore pca-connector-ad client at it.
2. Build a well-formed but never-created template ARN for the caller's account/region: arn:aws:pca-connector-ad:<region>:<account>:connector/<uuid4>/template/<uuid4> (it matches the modeled TemplateArn pattern).
3. Confirm ListConnectors does not list that connector.
4. Call UpdateTemplateGroupAccessControlEntry(TemplateArn=<that ARN>, GroupSecurityIdentifier="S-1-5-21-4000000001-4000000002-4000000003-1105", GroupDisplayName="enrollment operators", AccessRights={"Enroll": "ALLOW", "AutoEnroll": "DENY"}).
5. Observe HTTP 501 / NotImplemented instead of HTTP 404 / ResourceNotFoundException with ResourceType "Template", ResourceId the requested ARN, and the message "Template was not found: <ARN>."
6. Equivalently: replay the behavioral check pca-connector-ad.update-template-group-access-control-entry-unknown-template-not-found.
