Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected|run#5|AssertionError|assert bad_portal_err["Message"] == expected_portal_message, (
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: dcae51c8f5f75569c5037d9ac966de9c6a01151c

# CreateProcurementPortalPreference ValidationException advertises the wrong ProcurementPortalName enum value set (extra CUSTOM, snapshot ordering)

> _Note: this issue was identified against the code base at commit `dcae51c8f5f75569c5037d9ac966de9c6a01151c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProcurementPortalPreference

## Description
Cause 1 of 1: the enum value set this operation enforces on `ProcurementPortalName` — and therefore the bracketed set its ValidationException message advertises — is neither the set nor the order AWS serves for this request: it carries one extra value (`CUSTOM`) and lists the values in the checked-in snapshot's order instead of the service's. Failing check: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected.

AWS: CreateProcurementPortalPreference refuses an unmodelled `ProcurementPortalName` with ValidationException (Smithy, services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json: CreateProcurementPortalPreferenceRequest$ProcurementPortalName targets the enum com.amazonaws.invoicing#ProcurementPortalName, @required; the operation's errors include ValidationException, client, httpError 400). The recorded refusal is HTTP 400, Code `ValidationException`, Message `1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]`. In that message the FIXED text is the AWS constraint-violation template — `<N> validation error detected: Value at '<wire member name>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]` — and the VARIABLE parts are the violation count, the wire-cased member name taken from the request (`procurementPortalName`) and the bracketed value set, which is the set of values the service actually admits for that member, in the service's own order. The recording is therefore evidence that for this request AWS's admitted set is exactly ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, in that order, and that `CUSTOM` is NOT in it — even though the checked-in model snapshot declares the shared enum as [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]. The positive control in the same check isolates the cause: a valid portal (COUPA) with a whitespace BuyerIdentifier is refused with its own distinct message `1 validation error detected: Value at 'buyerIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+` (Smithy: BuyerIdentifier targets BasicStringWithoutSpace, pattern ^\S+$, length 0..1024), and the emulator matches that one exactly — only the enum value set diverges.

Emulator: the status and the error code are right, but the advertised set is `[SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]` — the snapshot enum verbatim. Replay output: expected message "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]", got "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]". Because the same set is what the constraint walk in front of the handler admits, the divergence is not only cosmetic: the emulator also ACCEPTS ProcurementPortalName=CUSTOM on this request, which the recording shows AWS refuses with the 400 above. Note this is the second regression of the same surface: the resolved issue 20261209T120318Z-invoicing-createprocurementportalpreference-advertises-and-accepts-custom-in-the-procurementportalname.md (and before it 20261127T170928Z-invoicing-createprocurementportalpreference-validationexception-reports-an-incomplete-procurementportalname-enum-value.md) claimed this value set fixed; the emulator now advertises the snapshot set again, so the overlay those fixes relied on is no longer in effect — the value set is back to the unmodified snapshot ordering AND still carries CUSTOM. A resolved issue does not cover a live failure, so this is filed fresh. The two open invoicing issues (20261109T113852Z-invoicing-listinvoicesummaries-… and 20261217T115358Z-invoicing-batchgetinvoiceprofile-…) are unrelated refusal defects on other operations and do not cover it.

Why: a client relying on AWS's behavior reads the bracketed set out of this message to discover which portals it may configure, and conformance/negative tests assert the message verbatim; against the emulator such a client is told CUSTOM is a configurable portal and is given a different ordering than AWS's. Worse, in the overly-permissive direction, code that creates a preference with ProcurementPortalName=CUSTOM succeeds here and mints a preference ARN, then fails with a 400 ValidationException in production.

Fix: this operation's input validation — the enum value set the request walk admits for CreateProcurementPortalPreferenceRequest$ProcurementPortalName and renders into the constraint-violation message — not the handler body, which never sees an out-of-set value. The set this one request admits and advertises must be the four recorded portal values in the recorded order (ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA), with CUSTOM excluded; the shipped snapshot under smithy-model/ is kept as shipped and is not the place to change it.

Traces: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected. Relevant files: services/service-com-amazonaws-invoicing-invoicing/src/ops/types/procurement_portal_value_set.rs lines 29-49 (the hand-written partition that still reads the snapshot's PROCUREMENT_PORTAL_NAME_VALUES as the admitted set) and services/service-com-amazonaws-invoicing-invoicing/src/ops/create_procurement_portal_preference.rs (the operation whose request walk validates against that rendered enum).

## Evidence
Check: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected [mismatch]

Request: CreateProcurementPortalPreference with ProcurementPortalName="NOT_A_REAL_PORTAL", BuyerDomain="NetworkID", BuyerIdentifier="AN01234567890", SupplierDomain="NetworkID", SupplierIdentifier="AN01234567890", EinvoiceDeliveryEnabled=false, PurchaseOrderRetrievalEnabled=true, one Contact.

Expected (AWS, recorded): HTTP 400, Code "ValidationException", Message
  "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]"

Actual (emulator): HTTP 400, Code "ValidationException", Message
  "1 validation error detected: Value at 'procurementPortalName' failed to satisfy constraint: Member must satisfy enum value set: [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]"

AssertionError from the replay (check_invoicing_create_procurement_portal_preference_duplicate_conflict_rejected.py line 38):
  assert bad_portal_err["Message"] == expected_portal_message
  expected message "... [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA]", got "... [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]"

Delta: one extra enum value (CUSTOM) in the advertised set, and the four shared values listed in a different order than AWS reports. The fixed template text, the violation count and the wire member name are identical; only the bracketed value set differs. The same set governs acceptance, so ProcurementPortalName="CUSTOM" is accepted by the emulator and refused by AWS.

Model evidence (smithy_query on services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json):
  com.amazonaws.invoicing#ProcurementPortalName (enum) = [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]  <- exactly what the emulator advertises
  CreateProcurementPortalPreferenceRequest$ProcurementPortalName: required, enum ProcurementPortalName
  CreateProcurementPortalPreferenceRequest$BuyerIdentifier: BasicStringWithoutSpace, pattern ^\S+$, length 0..1024

Positive control in the SAME check PASSES: ProcurementPortalName="COUPA" with BuyerIdentifier="bad identifier with space" is refused with the distinct message "1 validation error detected: Value at 'buyerIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: \\S+" — per-field validation works; only the enum value set is wrong.

Prior history: resolved issues 20261127T170928Z-… and 20261209T120318Z-… covered this same value set (the latter recorded the emulator then advertising [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA, CUSTOM]). The current output has reverted to the raw snapshot ordering, so the set is wrong in both membership and order again.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/botocore client at it for the `invoicing` service.
2. Call CreateProcurementPortalPreference with an unsupported portal name:
   invoicing.create_procurement_portal_preference(
       ProcurementPortalName="NOT_A_REAL_PORTAL",
       BuyerDomain="NetworkID", BuyerIdentifier="AN01234567890",
       SupplierDomain="NetworkID", SupplierIdentifier="AN01234567890",
       EinvoiceDeliveryEnabled=False, PurchaseOrderRetrievalEnabled=True,
       Contacts=[{"Name": "Bad Portal Contact", "Email": "sim2real-badportal@example.com"}])
3. Observe the ClientError: Code is ValidationException (correct) but the Message advertises the enum value set [SAP_BUSINESS_NETWORK, COUPA, JAGGAER, ZIP, CUSTOM]; AWS advertises [ZIP, SAP_BUSINESS_NETWORK, JAGGAER, COUPA].
4. Overly-permissive half of the same cause: repeat the call with ProcurementPortalName="CUSTOM" (all other members unchanged). The emulator accepts it and returns a ProcurementPortalPreferenceArn; AWS refuses it with the 400 ValidationException from step 3.
5. Re-replay the behavioral check to confirm a fix: invoicing.create-procurement-portal-preference-duplicate-conflict-rejected.
