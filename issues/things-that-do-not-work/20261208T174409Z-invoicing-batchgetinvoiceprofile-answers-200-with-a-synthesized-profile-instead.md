Issue-Source: trace-sweep-divergence
Issue-Trace: invoicing-batch-get-invoice-profile
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: invoicing-batch-get-invoice-profile
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.__type
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|$.message
Issue-Key: invoicing|BatchGetInvoiceProfile|4xx->2xx|status
Issue-Commit: 8bc6006a5dc4f6e2461b7567a5499885b89f1af7

# BatchGetInvoiceProfile answers 200 with a synthesized profile instead of the modeled 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `8bc6006a5dc4f6e2461b7567a5499885b89f1af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
One cause.

Cause 1 of 1: BatchGetInvoiceProfile does not refuse a request for an account the requester holds no invoice-profile access to, because the readable-account set is unconditionally seeded with the caller's own account id. Fixture invoicing-batch-get-invoice-profile, step task#1.

AWS: BatchGetInvoiceProfile is documented "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization" (Smithy: BatchGetInvoiceProfile, input AccountIds -> AccountIdList @length(min 1, max 1000), member AccountIdString @pattern ^\d{12}$; output Profiles -> ProfileList; modeled errors AccessDeniedException httpError 403, ValidationException 400, ResourceNotFoundException 404, ThrottlingException 429, InternalServerException 500; AccessDeniedException documented "You don't have sufficient access to perform this action." with members message (BasicString @length 0..1024) and resourceName (InvoiceUnitArnString)). An account that is not a linked account under the requester's management-account organization is an account the requester holds no access to, and the request is refused WHOLE rather than partially answered. Recorded behavior for this step: HTTP 403 with a JSON error body carrying __type "AccessDeniedException" and message "Account <requesterAccountId> is not authorized to access resources for account <requestedAccountId>" — in the recording both ids happen to be 000000000000 because the caller asked about its own account against a service holding no invoice unit and therefore no organization linkage at all. Message template: the fixed text is "Account " ... " is not authorized to access resources for account " ...; the two variable parts are the requesting (signing) account id and the account id taken from the request's AccountIds entry that was refused. The literal 000000000000 pair is this recording's value, not part of the requirement.

Emulator: the step returns HTTP 200 with a success body — no __type and no message member at all (replay detail: "status: expected 403, got 200; $.__type: missing (expected 'AccessDeniedException', got None); $.message: missing (expected 'Account 000000000000 is not authorized to access resources for account 000000000000', got None)"). The handler consults a readable-account set that always contains the emulator's own account id before any configuration exists, so the requested id is never outside it and the modeled AccessDeniedException is unreachable for the caller's own account; the handler then reports a profile object that carries only AccountId, with every receiver member absent — a profile nothing in state holds.

Why: a client that relies on AWS's authorization boundary cannot see it. Code paths that catch AccessDeniedException (403) to fall back, to report an un-onboarded or non-management account, or to stop fanning reads out over account ids never run; instead the client receives a 200 and an InvoiceProfile whose AccountId is populated and whose ReceiverName/ReceiverAddress/ReceiverEmail/Issuer/TaxRegistrationNumber are all absent, so it concludes the account HAS an invoice profile that is merely blank. Any logic that distinguishes "no access" from "profile with no details on file" is inverted, and permission-boundary tests pass against the emulator while failing against AWS.

Fix: the operation's handler/authorization check for BatchGetInvoiceProfile, together with the readable-account computation in this service's state that it calls. Membership in the readable set must come only from stored organization linkage (an invoice unit's InvoiceReceiver and an invoice-unit rule's LinkedAccounts), not from an unconditional insert of the requester's own account id; when any requested id is outside that set the whole request must answer the modeled AccessDeniedException at HTTP 403 with __type "AccessDeniedException" and the message template above, naming the requester and the first refused id in request order, and with resourceName absent (it is modeled InvoiceUnitArnString and an account id is not an ARN).

Traces: invoicing-batch-get-invoice-profile#task#1.

Note: the other open invoicing issue (20261109T113852Z-invoicing-listinvoicesummaries-refuses-a-filtered-query-with-validationexception-instead.md) covers ListInvoiceSummaries refusing a filtered query and does not cover this operation or this authorization check.

## Evidence
Fixture invoicing-batch-get-invoice-profile, step task#1 (operation BatchGetInvoiceProfile).

Expected (recorded AWS response): HTTP 403; body $.__type = "AccessDeniedException"; body $.message = "Account 000000000000 is not authorized to access resources for account 000000000000" (fixed text "Account <requester> is not authorized to access resources for account <requested>", both ids supplied by the signing identity and the request).

Actual (emulator): HTTP 200; $.__type missing (None); $.message missing (None); a success body reporting a Profiles entry whose AccountId echoes the request and whose receiver members are all absent.

Replay divergence key: service=invoicing|BatchGetInvoiceProfile|status=403->200|keys=$.__type,$.message,status (verdict: mismatch, affected_count 1).

Model evidence: smithy_query(query="operation", operation="BatchGetInvoiceProfile") lists AccessDeniedException with httpError 403; smithy_query(query="shape", shape="AccessDeniedException") shows message (BasicString, length 0..1024) and resourceName (InvoiceUnitArnString pattern ^arn:...), confirming the account id belongs in the prose and not in resourceName.

Emulator evidence: services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs lines 189-198 refuse only ids outside accounts_the_requester_may_read(); services/service-com-amazonaws-invoicing-invoicing/src/state.rs lines 619-635 seed that set with engine::emulator_account_id() before consulting any stored configuration, so the caller's own account is always readable and the 403 branch is dead for it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or issue the single call directly.
2. Send BatchGetInvoiceProfile to the invoicing endpoint, signed as the emulator's account, with AccountIds naming one 12-digit account that no stored invoice unit links into the requester's organization (e.g. the caller's own account against a freshly booted service that holds no invoice units).
3. Observe HTTP 200 and a body containing a Profiles entry for that account id, with no __type and no message.
4. Expected: HTTP 403 with $.__type = "AccessDeniedException" and $.message = "Account <requesterAccountId> is not authorized to access resources for account <requestedAccountId>", and no Profiles reported for any requested account (the request is refused whole).
5. Fixture replay: invoicing-batch-get-invoice-profile, step task#1.
