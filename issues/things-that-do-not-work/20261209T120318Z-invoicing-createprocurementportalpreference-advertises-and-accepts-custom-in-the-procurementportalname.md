Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected|run#5|AssertionError|assert bad_portal_err["Message"] == expected_portal_message, (
Issue-Commit: 110a777fe110ca4b9c7fdc45c7a23461ec9d9b26

# CreateProcurementPortalPreference advertises (and accepts) CUSTOM in the ProcurementPortalName enum value set AWS rejects

> _Note: this issue was identified against the code base at commit `110a777fe110ca4b9c7fdc45c7a23461ec9d9b26`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcurementPortalPreference

## Description
Cause 1 of 1: the enum value set this operation enforces on `ProcurementPortalName` — and therefore the one its ValidationException message advertises — carries one value more than the set AWS serves for this request. Failing check: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected.

AWS: `CreateProcurementPortalPreference` refuses an unmodelled `ProcurementPortalName` with ValidationException (Smithy: CreateProcurementPortalPreference errors include `ValidationException`, errorKind client, httpError 400; input member `ProcurementPortalName` targets the enum `com.amazonaws.invoicing#ProcurementPortalName`, `@required`). The recorded refusal is HTTP 400, Code `ValidationException`, Message `1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]`. In that message the fixed text is the AWS constraint-violation template — `<N> validation error detected: Value at '<wire member name>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]` — and the variable parts are the count, the wire-cased member name taken from the request (`procurementPortalName`) and the bracketed value set, which is the set of portal values the service actually accepts, in the service's own order. The recording is therefore evidence that for this request AWS's accepted set is exactly ZIP, SAP_BUSINESS_NETWORK, JAGGAER and COUPA: `CUSTOM` is NOT in it, even though the checked-in model snapshot lists `CUSTOM` on the shared `ProcurementPortalName` enum (snapshot values: SAP_BUSINESS_NETWORK, COUPA, ZIP, CUSTOM). The positive control in the same check — a valid portal (`COUPA`) with a whitespace `BuyerIdentifier` — is refused with its own distinct message `1 validation error detected: Value at 'buyerIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+` (Smithy: `BuyerIdentifier` targets `BasicStringWithoutSpace`, pattern `^\S+$`, length 0..1024), and the emulator matches that one; only the enum set diverges.

Emulator: the code and the error class are right, but the advertised set has an extra member. Replay output: expected message `1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]`, got `1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]`. Because that same set is what the constraint walk in front of the handler enforces, the divergence is not only cosmetic: the emulator also ACCEPTS `ProcurementPortalName=CUSTOM` on this request, which real AWS refuses with the 400 above.

Why: a client relying on AWS's behavior reads the bracketed set from this message to discover which portals it may configure, and a conformance or negative test asserts it; against the emulator it is told `CUSTOM` is a supported portal. Worse, code that creates a preference with `CUSTOM` succeeds here and mints a preference ARN, then fails with ValidationException in production — the overly-permissive direction, where the emulator hides a rejection rather than reporting one.

Fix: this operation's input-validation value set, i.e. the `ProcurementPortalName` enum of the boundary request the request walk validates against — the overlay enum used for this request rather than the handler body, which never sees an out-of-set value. `CUSTOM` must come off the value set this one request admits and advertises, leaving the four values in the recorded order (ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA); the snapshot model in `smithy-model/` is kept as shipped and is not the place to change it. Note the two open invoicing issues (20261109T113852Z-invoicing-listinvoicesummaries-... and 20261209T082333Z-invoicing-batchgetinvoiceprofile-...) are unrelated refusal defects on other operations and do not cover this.

Traces: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected. Relevant files: services/service-com-amazonaws-invoicing-invoicing/src/ops/types/procurement_portal_value_set.rs lines 38-45 (the boundary request declared from the overlay model), services/service-com-amazonaws-invoicing-invoicing/src/ops/create_procurement_portal_preference.rs lines 217-222 (INPUT_SCHEMA pointing at that boundary shape), and the overlay enum in services/service-com-amazonaws-invoicing-invoicing/smithy-model/local-additions.json (`com.amazonaws.invoicing#ProcurementPortalName` = [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]).

## Evidence
Check: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected [mismatch]

Request: CreateProcurementPortalPreference with ProcurementPortalName="NOT_A_REAL_PORTAL", BuyerDomain="NetworkID", BuyerIdentifier="AN01234567890", SupplierDomain="NetworkID", SupplierIdentifier="AN01234567890", EinvoiceDeliveryEnabled=false, PurchaseOrderRetrievalEnabled=true, one Contact.

Expected (AWS, recorded): HTTP 400, Code "ValidationException", Message
  "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]"

Actual (emulator): HTTP 400, Code "ValidationException", Message
  "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]"

AssertionError from the replay:
  assert bad_portal_err["Message"] == expected_portal_message
  expected message "... [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]", got "... [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]"

Delta: the single extra enum value "CUSTOM" in the advertised set. Fixed template text and the member name are identical; only the bracketed value set differs. The same set governs acceptance, so ProcurementPortalName="CUSTOM" is accepted by the emulator and refused by AWS.

Model evidence (smithy_query, services/service-com-amazonaws-invoicing-invoicing/smithy-model/...):
  snapshot  com.amazonaws.invoicing#ProcurementPortalName = [SAP_BUSINESS_NETWORK, COUPA, ZIP, CUSTOM]
  overlay   (local-additions.json) com.amazonaws.invoicing#ProcurementPortalName = [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]
  CreateProcurementPortalPreference.ProcurementPortalName: required, enum ProcurementPortalName
  CreateProcurementPortalPreference errors: ValidationException (client, 400), ConflictException (409), AccessDeniedException (403), ServiceQuotaExceededException (402), ThrottlingException (429), InternalServerException (500)

Positive control in the same check PASSES, which isolates the cause: ProcurementPortalName="COUPA" with BuyerIdentifier="bad identifier with space" is refused with the distinct message "1 validation error detected: Value at 'buyerIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S+" — so per-field validation works; only the enum value set is wrong.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/botocore client at it for the `invoicing` service.
2. Call CreateProcurementPortalPreference with an unsupported portal name:
   invoicing.create_procurement_portal_preference(
       ProcurementPortalName="NOT_A_REAL_PORTAL",
       BuyerDomain="NetworkID", BuyerIdentifier="AN01234567890",
       SupplierDomain="NetworkID", SupplierIdentifier="AN01234567890",
       EinvoiceDeliveryEnabled=False, PurchaseOrderRetrievalEnabled=True,
       Contacts=[{"Name": "Bad Portal Contact", "Email": "sim2real-badportal@example.com"}])
3. Observe the ClientError: Code is ValidationException (correct) but the Message advertises the enum value set [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]; AWS advertises [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA].
4. Second, overly-permissive half of the same cause: repeat the call with ProcurementPortalName="CUSTOM" (all other members unchanged). The emulator accepts it and returns a ProcurementPortalPreferenceArn; real AWS refuses it with the 400 ValidationException from step 3.
5. Re-replay the behavioral check to confirm a fix: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected.
