Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.put-attachment-overwrites-named-form-on-own-asset glue.put-attachment-unknown-form-type-rejected glue.delete-attachment-removes-only-named-form-from-asset
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.put-attachment-overwrites-named-form-on-own-asset|run#9|ParamValidationError|glue.put_asset(
Issue-Key: glue.put-attachment-unknown-form-type-rejected|run#9|ParamValidationError|glue.put_asset(
Issue-Key: glue.delete-attachment-removes-only-named-form-from-asset|run#8|ParamValidationError|glue.put_asset(
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# Glue metadata-form asset surface: PutAsset's modelled input members AssetTypeIdentifier and AssetFormInput.FormTypeIdentifier are not accepted, so every attachment flow is unreachable

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAsset

## Description
Cause 1 of 1: the Glue API surface this project exposes for PutAsset does not carry the request members its own Smithy model defines, so no call that creates a metadata-form asset can even be issued, and the three attachment checks below never reach a single emulator operation.

AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json) models PutAssetRequest with members AssetTypeIdentifier (target AssetTypeId, @length 1..256, doc "The identifier of the asset type for the asset. This field is required.", NOT @required in the model), Identifier (@required), Name (@required), Description, Forms (@required, map AssetFormInputMap) and ClientToken (@idempotencyToken); the map value shape AssetFormInput has members FormTypeIdentifier (target FormTypeId) and Content. PutAttachment takes AssetIdentifier, AttachmentName, Content, FormTypeIdentifier, ClientToken and answers AssetId/AttachmentName/FormTypeId; DeleteAttachment takes AssetIdentifier + AttachmentName and answers AssetId/AttachmentName; GetAsset answers Forms and Attachments (both AssetFormMap). Recorded behavior only, for the refusals the blocked checks assert once the call can be issued: a second DeleteAttachment of an already-removed attachment name is refused EntityNotFoundException with the message "{}" (fixed text — AWS answers this not-found with an empty JSON object as the message, no variable part), and PutAttachment naming an unregistered form type is refused InvalidInputException with "Unknown form type: Type Form#glue_<account>#<formName> is not registered" where the fixed text is "Unknown form type: Type Form#glue_" + "#" + " is not registered" and the variable parts are the caller's account id and the FormTypeIdentifier from the request.

Emulator: all three checks die client-side before any HTTP request, in botocore's input validation against the Glue model this project publishes for clients: "Parameter validation failed: Missing required parameter in input: \"AssetTypeId\"; Unknown parameter in input: \"AssetTypeIdentifier\", must be one of: AssetTypeId, Identifier, Name, Description, Forms, ClientToken; Unknown parameter in Forms.<formKey>: \"FormTypeIdentifier\", must be one of: FormTypeId, Content". The published member set is exactly the Smithy member set except that AssetTypeIdentifier is named AssetTypeId and marked required, and AssetFormInput.FormTypeIdentifier is named FormTypeId — i.e. two members are exposed under their TARGET SHAPE name instead of their member name, and one optional member is exposed as required.

Why: a client written against the Glue API (any SDK or the CLI, which name these members AssetTypeIdentifier / Forms.<name>.FormTypeIdentifier) cannot create an asset at all — the call is rejected before it leaves the client, and an older/renamed member is required instead. Everything downstream of an asset (PutAttachment, DeleteAttachment, GetAsset's Attachments/Forms projection, glossary-term association) is therefore unreachable, so none of that behavior can be exercised or relied on.

Fix: the Glue API/model surface that is published for clients for PutAsset — the request-shape definition and the generated client model derived from the service's Smithy model — must name PutAssetRequest.AssetTypeIdentifier and AssetFormInput.FormTypeIdentifier as the model does, and must not mark AssetTypeIdentifier required; the PutAsset handler and its input deserializer must then accept those member names. Related, already open: 20261209T190429Z-glue-catalog-asset-operations-refuse-an-amazon-referencelink.md records that the emulator's PutAsset also answers 400 for the built-in amazon::ReferenceLink asset type these same checks use — that issue does not cover the request-member divergence reported here, and all three checks below are blocked before the handler is reached.

Traces: glue.put-attachment-overwrites-named-form-on-own-asset, glue.put-attachment-unknown-form-type-rejected, glue.delete-attachment-removes-only-named-form-from-asset (all three call PutAsset first and never get past it).

## Evidence
All three failing checks report the identical client-side validation report, with no request reaching the emulator:

  botocore.exceptions.ParamValidationError: Parameter validation failed:
  Missing required parameter in input: "AssetTypeId"
  Unknown parameter in input: "AssetTypeIdentifier", must be one of: AssetTypeId, Identifier, Name, Description, Forms, ClientToken
  Unknown parameter in Forms.amazon::ReferenceLink: "FormTypeIdentifier", must be one of: FormTypeId, Content

Expected (Smithy, PutAssetRequest): members AssetTypeIdentifier (optional, target AssetTypeId), Identifier (required), Name (required), Description, Forms (required, AssetFormInputMap), ClientToken; AssetFormInput members FormTypeIdentifier, Content.
Actual (published client surface): members AssetTypeId (required), Identifier, Name, Description, Forms, ClientToken; form-input members FormTypeId, Content.

Consequently unverified downstream requirements the same checks carry: PutAttachment -> 200 with AssetId/AttachmentName/FormTypeId and GetAsset showing the attachment Content under its name, a second put under the same AttachmentName replacing (not adding) the form and leaving the asset's own form untouched; DeleteAttachment -> 200 echoing AssetId/AttachmentName, the other attachment left in place, a repeat delete refused EntityNotFoundException with message "{}", and the freed name reusable by a new put; PutAttachment with an unregistered form type refused InvalidInputException "Unknown form type: Type Form#glue_<account>#<formName> is not registered" while attaching nothing.

## Steps to Reproduce
1. Build and boot the emulator and run the behavioral suite (simparity-behavioral-aws-v1).
2. Replay the glue checks glue.put-attachment-overwrites-named-form-on-own-asset, glue.put-attachment-unknown-form-type-rejected and glue.delete-attachment-removes-only-named-form-from-asset.
3. Each check calls PutFormType, then glue.put_asset(AssetTypeIdentifier="amazon::ReferenceLink", Identifier=<id>, Name=<id>, Forms={"amazon::ReferenceLink": {"FormTypeIdentifier": "amazon::ReferenceLink", "Content": "{\"uri\": ...}"}}, ClientToken=<uuid>) — the member names PutAssetRequest/AssetFormInput define in the Glue Smithy model.
4. The call fails with botocore ParamValidationError naming AssetTypeIdentifier and Forms.<key>.FormTypeIdentifier as unknown parameters and AssetTypeId as a missing required parameter; no HTTP request is sent, so PutAttachment/DeleteAttachment/GetAsset attachment behavior is never exercised.
