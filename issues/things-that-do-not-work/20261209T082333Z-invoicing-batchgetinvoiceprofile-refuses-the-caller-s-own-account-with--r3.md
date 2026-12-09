Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|AccessDeniedException
Issue-Commit: ba2da556a22554316b7718b395e1638812d0c5d5

# BatchGetInvoiceProfile refuses the caller's own account with 403 AccessDeniedException instead of returning its invoice profile

> _Note: this issue was identified against the code base at commit `ba2da556a22554316b7718b395e1638812d0c5d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
REOPENS 20261208T174409Z-invoicing-batchgetinvoiceprofile-answers-200-with-a-synthesized-profile-instead.md: its fix left the call refused.

Cause 1 of 1: BatchGetInvoiceProfile denies the CALLER'S OWN account id. The readable-account set the handler authorizes against is derived exclusively from stored invoice-unit configuration, and the fix for the issue above deliberately removed the authenticated caller's own account from it, so against a freshly booted service holding no invoice unit the set is EMPTY and every id — the caller's own included — is refused 403. The operation's success path is therefore unreachable, and the legal self-read is indistinguishable from a genuine cross-account denial. Failing check: invoicing.batch-get-invoice-profile-unlinked-account-rejected.

AWS: BatchGetInvoiceProfile is the read-only invoice-profile lookup (Smithy: BatchGetInvoiceProfile @readonly; input BatchGetInvoiceProfileRequest {AccountIds -> AccountIdList @required @length(min 1, max 1000), member AccountIdString @pattern ^\d{12}$}; output BatchGetInvoiceProfileResponse {Profiles -> ProfileList}; errors AccessDeniedException @httpError 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). Its documentation — "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." — states which accounts are answerable, and the account a request is SIGNED FOR is always one of them: a caller asking only for its own account id is answered HTTP 200 with a Profiles entry whose AccountId equals that id, with no invoice unit, invoice-unit rule or other stored configuration required to name it first. AccessDeniedException (403) is reserved for an id the caller genuinely may not read — an account that is not a linked member of the caller's organization — and is worded "Account <callerAccountId> is not authorized to access resources for account <requestedAccountId>", where "Account " and " is not authorized to access resources for account " are the FIXED text and the two 12-digit ids are variable parts taken from the caller's identity (sts:GetCallerIdentity Account) and from the offending AccountIds entry of the request. Any one run's id pair (e.g. 000000000000 / 111111111111) fills that template and is not part of it.

Emulator: BatchGetInvoiceProfile(AccountIds=[<the caller's own account id from sts:GetCallerIdentity>]) against a fresh emulator is answered HTTP 403, __type "AccessDeniedException", message "Account <callerId> is not authorized to access resources for account <callerId>" (replay: botocore.errorfactory.AccessDeniedException ... "Account 000000000000 is not authorized to access resources for account 000000000000") — the caller is told it is not authorized for ITSELF and both variable slots carry the same id. No Profiles payload is produced. The fixed text of the message is right; the decision that reaches it is wrong.

Why: a client that reads its own invoice profile — the normal first call of any invoicing workflow, and the only one possible before organization state exists — gets a hard, non-retryable 403 where AWS returns 200 with its profile. Every SDK raises AccessDeniedException, so the caller takes its permission-denied branch and never reaches the data. Because the self-read and a real cross-account denial carry the identical status, code and message template, logic that distinguishes "I may not read that other account" from "I may not read anything" cannot be exercised, and negative-path tests of the cross-account boundary pass vacuously.

Note on the oscillation: this operation has now flipped polarity repeatedly (fixed issues 20261128T191214Z, 20261205T201602Z, 20261207T132400Z required own-account -> 200; 20261206T211246Z, 20261208T174409Z required a non-linked id -> 403 and were fixed by removing the own-account admission). A correct fix must satisfy BOTH directions at once: the caller's own account id is readable unconditionally, while an id that no stored configuration links into the caller's organization is refused 403 with the message template above.

Fix: the authorization decision in the BatchGetInvoiceProfile handler and the state helper it consults — the readable-account set must be the UNION of the authenticated caller's own account id and the accounts stored configurations link into the organization (an invoice unit's InvoiceReceiver and each retained rule's LinkedAccounts); only an id outside that union may raise the modeled AccessDeniedException. The 403 path, its wording, and refusing the request WHOLE naming the first offending id in request order all stay as they are.

Traces: behavioral check invoicing.batch-get-invoice-profile-unlinked-account-rejected — its FIRST call, BatchGetInvoiceProfile(AccountIds=[<own account from sts:GetCallerIdentity>]), is refused 403 instead of returning a Profiles entry for that account, so the check's later assertion on the unlinked-account refusal is never reached. Code citations: services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs lines 180-197 (refuses the request whole for any id absent from accounts_the_requester_may_read()); services/service-com-amazonaws-invoicing-invoicing/src/state.rs lines 587-633 (accounts_the_requester_may_read builds the set only from live invoice units and documents that the signed-for identity admits nothing, so an empty store admits nothing).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service invoicing: 20/21 passed (95.2%); the single failure is check invoicing.batch-get-invoice-profile-unlinked-account-rejected (verdict: error, not marked ALREADY FILED or OWNED).

Expected (AWS): BatchGetInvoiceProfile(AccountIds=[<caller's own 12-digit account id>]) -> HTTP 200, body {"Profiles": [{"AccountId": "<that same id>", ...}]}. Only a SECOND call that additionally names an account outside the caller's organization (AccountIds=[<own id>, <a well-formed 12-digit non-member id>]) is refused HTTP 403 AccessDeniedException with message "Account <own id> is not authorized to access resources for account <that non-member id>".

Actual (emulator): the FIRST call already fails —
  botocore.errorfactory.AccessDeniedException: An error occurred (AccessDeniedException) when calling the BatchGetInvoiceProfile operation: Account 000000000000 is not authorized to access resources for account 000000000000
HTTP 403, __type "AccessDeniedException". The fixed text ("Account " / " is not authorized to access resources for account ") is correct; both variable slots are filled with the caller's own account id. 000000000000 is this run's emulator account id and is not part of the requirement.

Model evidence (smithy_query query="operation" operation="BatchGetInvoiceProfile", services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json): readonly true; input AccountIds @required @length(1..1000); output Profiles -> ProfileList; AccessDeniedException errorKind client, httpError 403. Operation doc: "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization."

Code evidence: ops/batch_get_invoice_profile.rs lines 188-197 refuse when any requested id is not in store.accounts_the_requester_may_read(); state.rs lines 619-633 build that set purely from live invoice units (invoice_receiver plus every retained rule's linked_accounts), and the doc comment at lines 587-599 states the caller's own id enters "only the way any other does: a stored configuration naming it".

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout.
2. account_id = sts.get_caller_identity()["Account"].
3. Call invoicing.batch_get_invoice_profile(AccountIds=[account_id]) against a fresh emulator (no invoice units created).
4. Observe HTTP 403 AccessDeniedException, message "Account <account_id> is not authorized to access resources for account <account_id>", instead of HTTP 200 with a Profiles entry whose AccountId == account_id.
5. For contrast, call invoicing.batch_get_invoice_profile(AccountIds=[account_id, "111111111111"]): the emulator answers the same 403 with the same message shape, so the legal self-read and the genuine cross-account denial are indistinguishable.
6. Re-replay behavioral check invoicing.batch-get-invoice-profile-unlinked-account-rejected to confirm a fix; it asserts BOTH that the own-account call returns a profile AND that the added unlinked id is refused with the exact AccessDeniedException message naming that unlinked id.
