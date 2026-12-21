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
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: 7f2de553c527acc975b84ab669339da449de63d8

# BatchGetInvoiceProfile returns 200 instead of 403 AccessDeniedException for an unauthorized account

> _Note: this issue was identified against the code base at commit `7f2de553c527acc975b84ab669339da449de63d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
Cause 1 of 1: BatchGetInvoiceProfile does not enforce the caller's authorization to read another account's invoice profile, so a request that AWS refuses is answered as a success.

AWS: Smithy (services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json) documents BatchGetInvoiceProfile as "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." The operation models AccessDeniedException (errorKind client, httpError 403, doc "You don't have sufficient access to perform this action."); BatchGetInvoiceProfileRequest.AccountIds is a required AccountIdList (@length 1..1000, member pattern ^\\d{12}$). When the requested account id is not an account the caller is permitted to read an invoice profile for, AWS rejects the call with HTTP 403 and an awsJson error whose $.__type is 'AccessDeniedException'. The recorded response carries the message "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>" — the fixed text is "Account ", " is not authorized to access resources for account ", and the two variable parts are the caller's account id and the account id taken from the request's AccountIds entry. The literal 000000000000 pair in this recording is this environment's account id filling that template, not part of the requirement.

Emulator: the replayed step returns HTTP 200 with a success body — the response has no $.__type and no $.message at all (detail: "status: expected 403, got 200; $.__type: missing (expected 'AccessDeniedException', got None); $.message: missing"). The unauthorized-account condition is never evaluated, so every BatchGetInvoiceProfile request is treated as authorized.

Why: a client relying on AWS's behavior cannot detect that it lacks access. Instead of an AccessDeniedException it must handle (retry with the correct management-account credentials, surface a permissions error, skip the account), it receives a 200 and interprets the absent/empty profile data as "this account genuinely has no invoice profile". Authorization regressions and mis-scoped credentials therefore pass silently in anything tested against the emulator, and error-path code for 403 is never exercised.

Fix: the BatchGetInvoiceProfile handler in the invoicing service crate — its authorization/validation step must check each requested account id against the caller's permitted accounts before building a response, and when one is not permitted, return the modeled AccessDeniedException (HTTP 403, $.__type 'AccessDeniedException') with the message template above rather than falling through to the success serializer.

Traces: invoicing-batch-get-invoice-profile#task#1.

Note: the other open invoicing issues (ListInvoiceSummaries ValidationException, CreateProcurementPortalPreference enum set) do not cover this operation or this authorization path.

## Evidence
Fixture invoicing-batch-get-invoice-profile, step task#1, operation BatchGetInvoiceProfile (service invoicing).

Expected (recorded AWS response): HTTP 403, body $.__type = "AccessDeniedException", $.message = "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>" (recorded as "Account 000000000000 is not authorized to access resources for account 000000000000").

Actual (emulator): HTTP 200; $.__type missing (got None); $.message missing (got None).

Replay divergence key: service=invoicing|BatchGetInvoiceProfile|status=403->200|keys=$.__type,$.message,status (verdict: mismatch, affected_count 1).

Model evidence: BatchGetInvoiceProfile errors include AccessDeniedException {errorKind: client, httpError: 403}; operation doc requires the accounts be linked accounts under the requester's management account organization.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture invoicing-batch-get-invoice-profile, step task#1 issues a BatchGetInvoiceProfile request (awsJson) whose AccountIds names an account the caller is not authorized to read an invoice profile for.
3. Observe the emulator answers HTTP 200 with a success body and no error members.
4. Expected: HTTP 403 with $.__type = "AccessDeniedException" and $.message = "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>".
