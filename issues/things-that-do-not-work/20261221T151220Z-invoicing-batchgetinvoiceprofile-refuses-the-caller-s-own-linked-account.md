Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|AccessDeniedException
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: dde57e09e0a28c32b9482f2478ffde7f7799c93b

# BatchGetInvoiceProfile refuses the caller's own linked account with 403 AccessDeniedException instead of returning its invoice profile

> _Note: this issue was identified against the code base at commit `dde57e09e0a28c32b9482f2478ffde7f7799c93b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
REOPENS 20261217T115358Z-invoicing-batchgetinvoiceprofile-refuses-the-caller-s-own-account-with--r4.md: its fix left the call refused.

Cause 1 of 1: BatchGetInvoiceProfile applies its unauthorized-account refusal to EVERY account id in AccountIds, including the caller's own linked account, so the authorized read path is unreachable. Failing check: invoicing.batch-get-invoice-profile-unlinked-account-rejected.

AWS: Smithy (services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json) models BatchGetInvoiceProfile as readonly with required input AccountIds (AccountIdList, @length 1..1000, member pattern ^\d{12}$) and output Profiles (ProfileList); its documentation says it "gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." AccessDeniedException is modeled (errorKind client, httpError 403) for accounts that are NOT such linked accounts. Consequently a request whose AccountIds contains only the caller's OWN account — which is by definition a linked account of the requester's own organization — succeeds with HTTP 200 and a Profiles list containing an entry whose AccountId equals that account. Only when an account id outside the caller's organization is present does AWS answer HTTP 403 AccessDeniedException with the message "Account <callerAccountId> is not authorized to access resources for account <unauthorizedAccountId>" — the fixed text is "Account " / " is not authorized to access resources for account ", and the two variable parts are the caller's account id (from the signing identity, as returned by sts:GetCallerIdentity) and the offending account id taken from the request's AccountIds entry.

Emulator: the very first call of the check — batch_get_invoice_profile(AccountIds=[<caller's own account id>]) — is refused with botocore.errorfactory.AccessDeniedException: "An error occurred (AccessDeniedException) when calling the BatchGetInvoiceProfile operation: Account 000000000000 is not authorized to access resources for account 000000000000". The emulator names the caller's own account as both the caller and the unauthorized target, i.e. it treats the requester's own linked account as outside the organization. The check never reaches its second, cross-account assertion, so the refusal path for a genuinely unlinked account id is unverified by this run.

Why: a client relying on AWS's behavior cannot read any invoice profile at all. The ordinary success path — a management account fetching its own or a linked member's profile and reading Profiles[].AccountId, ReceiverName, Issuer and so on — always raises AccessDeniedException, so billing/invoicing integrations built against the emulator either abort or conclude their credentials lack invoicing permissions when nothing is wrong. Worse, the refusal is indistinguishable from a real authorization failure, so retry-with-different-credentials logic loops without ever succeeding, and the 403 carries a self-contradictory message asserting an account is not authorized to access itself.

Fix: the BatchGetInvoiceProfile handler's authorization step in the invoicing service crate. It must classify each requested account id before refusing: an id equal to the caller's own account (and any account linked under the caller's management-account organization in the emulator's state) is authorized and must be answered from the profile state with HTTP 200, while only ids that are well-formed (12 digits) but not linked members yield the modeled 403 AccessDeniedException carrying the message template above with the caller's account id and that offending id substituted. The present code refuses unconditionally, so the own-account branch must be restored rather than the refusal removed — the paired open issue 20261221T034637Z-invoicing-batchgetinvoiceprofile-returns-200-instead-of-403-accessdeniedexception-for--r2.md requires the cross-account refusal to remain in place, and a fix that deletes the refusal to pass this check regresses that one. Both must hold simultaneously.

Traces: behavioral check invoicing.batch-get-invoice-profile-unlinked-account-rejected.

## Evidence
Check invoicing.batch-get-invoice-profile-unlinked-account-rejected (verdict: error), service invoicing.

Expected (AWS): batch_get_invoice_profile(AccountIds=[<callerAccountId>]) -> HTTP 200 with Profiles containing an entry whose AccountId == <callerAccountId>. A subsequent call with AccountIds=[<callerAccountId>, <unlinkedAccountId>] -> HTTP 403, Error.Code == "AccessDeniedException", Error.Message == "Account <callerAccountId> is not authorized to access resources for account <unlinkedAccountId>".

Actual (emulator): the FIRST call, with only the caller's own account id, raises botocore.errorfactory.AccessDeniedException: "An error occurred (AccessDeniedException) when calling the BatchGetInvoiceProfile operation: Account 000000000000 is not authorized to access resources for account 000000000000" (HTTP 403). The caller account id and the "unauthorized" account id in that message are the same value — this environment's account id filling both variable slots of the template; the literal 000000000000 is not itself part of the requirement.

Model evidence: BatchGetInvoiceProfile {readonly, input AccountIds required AccountIdList @length 1..1000, output Profiles ProfileList, errors include AccessDeniedException {errorKind client, httpError 403}}; operation doc: accounts "must be linked accounts under the requester management account organization".

History: fixed issue 20261217T115358Z-invoicing-batchgetinvoiceprofile-refuses-the-caller-s-own-account-with--r4.md claimed to fix exactly this own-account refusal; the call is refused again.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Resolve the caller's account id: sts.get_caller_identity()["Account"].
3. Call invoicing.batch_get_invoice_profile(AccountIds=[<that account id>]).
4. Observe HTTP 403 AccessDeniedException with message "Account <callerAccountId> is not authorized to access resources for account <callerAccountId>".
5. Expected: HTTP 200 with Profiles containing an entry whose AccountId == <callerAccountId>; the 403 AccessDeniedException must be reserved for an account id in AccountIds that is not a linked member of the caller's organization, and must name that offending id, not the caller's own.
