Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal__cloudformation.deploy-apiportal-product-and-page-read-back-then-page-drop-and-stack-delete apiportal__cloudformation.deploy-apiportal-product-page-with-unknown-product-id-rejected apiportal__cloudformation.deploy-portal-including-unknown-product-rejected apiportal__cloudformation.deploy-portal-round-trip-then-product-and-stack-delete apiportal__cloudformation.deploy-product-page-for-unknown-product-rejected apiportal__cloudformation.deploy-product-page-reads-back-and-dropping-it-leaves-the-product apiportal__cloudformation.deploy-product-page-round-trip-then-child-and-stack-delete apiportal__cloudformation.deploy-product-page-with-unknown-product-id-rejected apiportal__cloudformation.deploy-product-reads-back-updates-in-place-and-stack-delete-removes-it apiportal__cloudformation.deploy-product-sharing-policy-malformed-document-rejected apiportal__cloudformation.deploy-product-sharing-policy-round-trip-then-child-and-stack-delete apiportal__cloudformation.deploy-unpublished-portal-includes-its-product-and-stack-delete-removes-it
Issue-Key: apiportal__cloudformation|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apiportal__cloudformation: CloudFormation registers no AWS::APIPortal::* resource type, so every API Portal stack is refused at CreateStack

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's resource-type registry in this emulator knows none of the AWS::APIPortal::* types, so every template that declares one is rejected at template-format validation and no API Portal resource is ever provisioned through CloudFormation. All twelve apiportal__cloudformation checks die on the very first CreateStack.

  AWS: CloudFormation supports the API Portal resource types AWS::APIPortal::Product, AWS::APIPortal::ProductPage, AWS::APIPortal::Portal and AWS::APIPortal::ProductSharingPolicy; the API Portal service model backing them is present in this checkout (services/service-com-amazonaws-apiportal-apiportalcontrolservice) and the service is bootstrapped and answering. Recorded behavior only for the CFN side: CreateStack accepts such a template, the stack reaches CREATE_COMPLETE, Ref/Fn::GetAtt resolve to the API Portal ids and ARNs, and the resources read back through the API Portal control plane (GetProduct, ListProductApiPages, GetProductSharingPolicy, GetPortal). AWS reserves `Template format error: Unrecognized resource types: [...]` (400 ValidationError) for types CloudFormation genuinely does not have — it is the right message for a nonexistent type and the wrong one for these.
  Emulator: CreateStack answers 400 `ValidationError` with `Template format error: Unrecognized resource types: [<the AWS::APIPortal::* types in the template>]` — the bracketed list is the only variable part and is taken from the template; the sentence `Template format error: Unrecognized resource types: ` is fixed text. Observed with [AWS::APIPortal::Product, AWS::APIPortal::ProductPage], [AWS::APIPortal::Portal], [AWS::APIPortal::Portal, AWS::APIPortal::Product], [AWS::APIPortal::ProductPage, AWS::APIPortal::Product], [AWS::APIPortal::Product], [AWS::APIPortal::ProductSharingPolicy] and [AWS::APIPortal::Product, AWS::APIPortal::ProductSharingPolicy].
  Why: no infrastructure-as-code path to API Portal exists at all. A client deploying an API Portal catalogue by template gets a hard refusal at submit time rather than a stack; nothing downstream — Ref/GetAtt wiring, the product-page-to-product binding, stack-delete cleanup of the product, or the rollback a handler-level refusal should produce — can be exercised. This is the same class as the already-open 'CloudFormation registers no AWS::<service>::* resource type' issues for AppStream, IoTWireless, License Manager, Route53GlobalResolver and RTBFabric (e.g. 20261209T124555Z-appstream-cloudformation-...); none of those covers APIPortal.
  Fix: the CloudFormation resource-type registry and the per-type resource handlers (Create/Read/Update/Delete + Ref/GetAtt attribute resolution) for AWS::APIPortal::Product, AWS::APIPortal::ProductPage, AWS::APIPortal::Portal and AWS::APIPortal::ProductSharingPolicy, backed by the API Portal control-plane state. Note that several of these checks additionally expect a handler-level refusal to roll the stack back (a product page naming an unknown product id must fail the page and leave the stack's product removed, surfaced as the API Portal 404 reason), so the handlers must propagate the service's own refusal, not succeed blindly.
  Traces: all twelve checks listed in trace_ids.

## Evidence
Suite report, apiportal__cloudformation 0/12 (0%), every check [error] on the first CreateStack:

botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::APIPortal::Product, AWS::APIPortal::ProductPage]
  — deploy-apiportal-product-and-page-read-back-then-page-drop-and-stack-delete
  — deploy-apiportal-product-page-with-unknown-product-id-rejected
  — deploy-product-page-reads-back-and-dropping-it-leaves-the-product
  — deploy-product-page-round-trip-then-child-and-stack-delete
  — deploy-product-page-with-unknown-product-id-rejected
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::Portal]
  — deploy-portal-including-unknown-product-rejected
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::Portal, AWS::APIPortal::Product]
  — deploy-portal-round-trip-then-product-and-stack-delete
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::ProductPage, AWS::APIPortal::Product]
  — deploy-product-page-for-unknown-product-rejected
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::Product]
  — deploy-product-reads-back-updates-in-place-and-stack-delete-removes-it
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::ProductSharingPolicy]
  — deploy-product-sharing-policy-malformed-document-rejected
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::Product, AWS::APIPortal::ProductSharingPolicy]
  — deploy-product-sharing-policy-round-trip-then-child-and-stack-delete
... (ValidationError) ... Unrecognized resource types: [AWS::APIPortal::Product, AWS::APIPortal::Portal]
  — deploy-unpublished-portal-includes-its-product-and-stack-delete-removes-it

Expected: CreateStack accepted, stack reaches CREATE_COMPLETE, and the declared product/page/portal/sharing-policy read back through API Portal (checks assert productId/productPageId of shape ^[a-z0-9]{10,30}$ and ARNs arn:aws*:apiportal:<region>:<account>:products/<productId>), with stack delete removing them and a bad product reference rolling the stack back with API Portal's own 404 "Product not found" reason.

## Steps to Reproduce
1. Submit CreateStack with a template containing a single resource of type AWS::APIPortal::Product (Properties: DisplayName, Description, ApiSelectionConfiguration {ApiSelectionMode: CUSTOM}).
2. Observe 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::APIPortal::Product]' instead of a StackId.
3. Repeat with AWS::APIPortal::ProductPage, AWS::APIPortal::Portal and AWS::APIPortal::ProductSharingPolicy — each is reported in the same unrecognized-types list.

Or replay the twelve checks named in trace_ids.
