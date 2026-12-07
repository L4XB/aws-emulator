Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|AccessDeniedException
Issue-Commit: 02af2f0508037c2f1c42b25af2149b7100a66588

# BatchGetInvoiceProfile refuses the caller's own account with 403 AccessDeniedException instead of returning its invoice profile

> _Note: this issue was identified against the code base at commit `02af2f0508037c2f1c42b25af2149b7100a66588`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
REOPENS 20261206T211246Z-invoicing-batchgetinvoiceprofile-returns-200-instead-of-403-accessdeniedexception-for.md: its fix left the call refused.

Cause 1 of 1: BatchGetInvoiceProfile denies the CALLER'S OWN account. The authorization set the handler checks against is derived exclusively from stored invoice-unit configurations, and the caller's own account id is not a member of it unless some stored configuration happens to link it in. Against the service's initial (empty) invoice-unit store the caller's own, well-formed, 12-digit account id is therefore treated as an account outside the requester's organization and the whole request is refused 403, so the operation's success path is unreachable and the cross-account refusal it is supposed to gate can never be distinguished from the self-read. Failing check: invoicing.batch-get-invoice-profile-unlinked-account-rejected.

AWS: BatchGetInvoiceProfile is the read-only profile lookup of the invoicing service (Smithy: BatchGetInvoiceProfile, @readonly; input BatchGetInvoiceProfileRequest {AccountIds -> AccountIdList @required @length(min 1, max 1000), member AccountIdString @pattern ^\d{12}$}; output BatchGetInvoiceProfileResponse {Profiles -> ProfileList}; errors AccessDeniedException @httpError 403, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400). Its documentation — "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." — states which accounts are answerable, and the account the request is SIGNED FOR is always one of them: a caller asking for its own account id is answered HTTP 200 with a Profiles entry whose AccountId equals that id. It does not need an invoice unit, an invoice-unit rule or any other stored configuration to name it first; being the authenticated principal's own account is sufficient. AWS reserves AccessDeniedException (403) for an id the caller genuinely may not read — an account that is not a linked member of the caller's organization — and words it "Account <caller-account-id> is not authorized to access resources for account <requested-account-id>", where "Account " and " is not authorized to access resources for account " are the FIXED text and the two 12-digit ids are variable parts taken from the caller's identity (STS GetCallerIdentity Account) and from the offending AccountIds entry of the request. The ids in any one run (e.g. 000000000000, 111111111111) fill that template; they are not part of it.

Emulator: calling BatchGetInvoiceProfile with AccountIds = [<the caller's own account id, as reported by sts:GetCallerIdentity>] is answered HTTP 403 with __type AccessDeniedException and message "Account <caller-id> is not authorized to access resources for account <caller-id>" (replay: botocore.errorfactory.AccessDeniedException ... "Account 000000000000 is not authorized to access resources for account 000000000000") — the caller is told it is not authorized for ITSELF, and both variable slots of the message are filled with the same id. No Profiles payload is returned at all. The refusal is produced before any profile is built, from an authorization set that contains only accounts named by stored invoice-unit configurations (an invoice unit's InvoiceReceiver and each retained rule's LinkedAccounts) and deliberately excludes the authenticated account: the handler's own doc comment states "the identity a request is signed for grants none by itself" and "A requester whose organization links nothing is therefore refused for every id it names, its own included." That is the defect — the self-read is unconditionally legal on AWS.

Why: a client that reads its own invoice profile (the normal first call of any invoicing workflow, and the only one it can make without pre-existing organization state) gets a hard, non-retryable 403 where AWS returns 200 with its profile. Every SDK raises AccessDeniedException, so the caller takes its permission-denied/escalate branch and never reaches the data; worse, because the self-read and a genuine cross-account denial return the identical status, error code and message template, code that distinguishes "I may not read that other account" from "I may not read anything" cannot be exercised at all, and negative-path tests of the cross-account boundary pass vacuously. This is the opposite polarity of the previously-fixed over-permissive defect, so the operation is oscillating between answering everything 200 and refusing everything 403.

Fix: the authorization decision of the BatchGetInvoiceProfile handler and the state helper it consults — the readable-account set must ADMIT the authenticated caller's own account unconditionally, in addition to the accounts stored configurations link into the organization, and only ids outside that union may raise the modeled AccessDeniedException. The 403 path and its message wording are otherwise correct and must be kept for an id that is genuinely not a linked member of the caller's organization; the per-request order of the refusal (refuse the request WHOLE, naming the first offending id) also stays.

Traces: behavioral check invoicing.batch-get-invoice-profile-unlinked-account-rejected — its first call, BatchGetInvoiceProfile(AccountIds=[<own account from sts:GetCallerIdentity>]), is refused 403 instead of returning a Profiles entry for that account, so the check's subsequent assertion on the unlinked-account refusal is never reached.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service invoicing: 20/21 passed; the single failure is check invoicing.batch-get-invoice-profile-unlinked-account-rejected (verdict: error).

Expected (AWS): BatchGetInvoiceProfile(AccountIds=[<caller's own 12-digit account id>]) -> HTTP 200, body {"Profiles": [{"AccountId": "<that same id>", ...}]} — i.e. at least one profile whose AccountId equals the caller's own account. Only a SECOND call that additionally names an account outside the caller's organization (e.g. AccountIds=[<own id>, "111111111111"]) is refused HTTP 403 AccessDeniedException with message "Account <own id> is not authorized to access resources for account 111111111111".

Actual (emulator): the FIRST call already fails —
  botocore.errorfactory.AccessDeniedException: An error occurred (AccessDeniedException) when calling the BatchGetInvoiceProfile operation: Account 000000000000 is not authorized to access resources for account 000000000000
HTTP 403, __type "AccessDeniedException". Fixed text of that message ("Account " / " is not authorized to access resources for account ") is correct; both variable slots are filled with the caller's own account id, i.e. the caller is refused access to itself. 000000000000 is this run's emulator account id and is not part of the requirement.

Code evidence: services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs lines 181-198 refuse the request whole when any requested id is absent from store.accounts_the_requester_may_read(); services/service-com-amazonaws-invoicing-invoicing/src/state.rs lines 587-632 build that set only from live invoice units (invoice_receiver plus each retained rule's linked_accounts) and document that the signed-for identity "admits no account on its own", so an empty invoice-unit store admits nothing and the caller's own id is refused by state.rs lines 2152-2160 (not_authorized_for_account).

Model evidence (smithy_query operation=BatchGetInvoiceProfile, services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json): readonly: true; input AccountIds @required @length(1..1000); output Profiles -> ProfileList; AccessDeniedException errorKind client, httpError 403. Operation doc: "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization."

History: fixed issue 20261206T211246Z-invoicing-batchgetinvoiceprofile-returns-200-instead-of-403-accessdeniedexception-for.md added the cross-account check; that fix leaves the caller's own account refused. The same flip was filed and closed before (20261128T191214Z-..., 20261205T201602Z-...), so a fix must satisfy BOTH directions: own account -> 200, non-linked account -> 403.

## Steps to Reproduce
1. git_clone() and boot the emulator built from this checkout.
2. account_id = sts.get_caller_identity()["Account"] (the emulator's own account id).
3. Call invoicing.batch_get_invoice_profile(AccountIds=[account_id]) against a fresh emulator (no invoice units created).
4. Observe HTTP 403 AccessDeniedException with message "Account <account_id> is not authorized to access resources for account <account_id>" instead of HTTP 200 with a Profiles entry whose AccountId == account_id.
5. For contrast, call invoicing.batch_get_invoice_profile(AccountIds=[account_id, "111111111111"]): the emulator answers the same 403/AccessDeniedException, so the legal self-read and the genuine cross-account denial are indistinguishable.
6. Re-replay behavioral check invoicing.batch-get-invoice-profile-unlinked-account-rejected to confirm a fix; it asserts both that the own-account call returns a profile and that the added unlinked id is refused with the exact AccessDeniedException message.
