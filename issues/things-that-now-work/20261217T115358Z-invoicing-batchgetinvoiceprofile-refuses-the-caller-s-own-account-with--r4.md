Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected
Issue-Shape-Id: com.amazonaws.invoicing#Invoicing
Issue-Key: invoicing|BatchGetInvoiceProfile|AccessDeniedException
Issue-Finder-Service: com.amazonaws.invoicing#Invoicing
Issue-Trace-Services: com.amazonaws.invoicing#Invoicing
Issue-Commit: 8d6f761c2c5f4ef419d0f48181a9990a8c596336

# BatchGetInvoiceProfile refuses the caller's own account with AccessDeniedException 403 instead of returning its profile

> _Note: this issue was identified against the code base at commit `8d6f761c2c5f4ef419d0f48181a9990a8c596336`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetInvoiceProfile

## Description
Cause 1 of 1: BatchGetInvoiceProfile denies access to the CALLER'S OWN account unless some other stored invoice-unit configuration happens to name it, so against a freshly started emulator (empty state) a request for just the caller's own account id is refused 403 instead of answering with that account's invoice profile.
Failing check ids: invoicing.batch-get-invoice-profile-unlinked-account-rejected

AWS: Smithy (services/service-com-amazonaws-invoicing-invoicing/smithy-model/com-amazonaws-invoicing-invoicing.json) models BatchGetInvoiceProfile with input AccountIds (AccountIdList, required, @length 1..1000) and output Profiles (ProfileList), SUCCESS status 200, and the client errors AccessDeniedException (HTTP 403), ValidationException (400), ResourceNotFoundException (404), ThrottlingException (429). The operation doc reads "This gets the invoice profile associated with a set of accounts. The accounts must be linked accounts under the requester management account organization." The requesting identity IS inside its own organization: AWS answers a request that names only the caller's own account id with HTTP 200 and a Profiles list containing an entry whose AccountId equals that account, with no prior configuration required. AccessDeniedException is reserved for account ids that are outside the caller's organization. Recorded behavior: the AccessDeniedException for a genuinely outside account carries the message template "Account <caller-account-id> is not authorized to access resources for account <requested-account-id>" — the fixed text is "Account ", " is not authorized to access resources for account "; the two variable parts are the caller's account id (from the signing identity / STS GetCallerIdentity) and the offending account id taken from the request's AccountIds, in request order. The emulator already words that message correctly; the defect is purely WHICH accounts it applies the refusal to.

Emulator: crate::ops::batch_get_invoice_profile::handle computes the readable set from crate::state::ComAmazonawsInvoicingInvoicingState::accounts_the_requester_may_read(), which is derived ONLY from stored invoice units (each unit's invoice_receiver plus every retained rule's linked_accounts). The signing account is deliberately not admitted (the handler's own doc: "against a service holding no configuration at all every account id is refused — including the caller's own"). So on a fresh emulator the call batch_get_invoice_profile(AccountIds=[<caller account>]) returns HTTP 403 AccessDeniedException with message "Account 000000000000 is not authorized to access resources for account 000000000000" — the emulator names the caller as unauthorized for itself. The replay fails before it can even get to the negative half of the check (that an account outside the organization is refused).

Why: a client reading its own invoice profile — the single most common use of this operation, and the only one that needs no setup — gets a 403 on a correct, fully authorized request. Code paths that treat AccessDeniedException as a permanent credential/permission problem will abort or escalate rather than proceed, and nothing the client can do with this API alone (there is no operation that "links" the caller's own management account) clears the denial. It also makes the service's 403 untrustworthy as a signal: a caller cannot distinguish "this id is outside my org" from "the emulator holds no configuration yet".

Fix: in the BatchGetInvoiceProfile handler's authorization check (and the state helper it consults, accounts_the_requester_may_read) the account the request is signed for must always be a readable account, independently of any stored invoice-unit configuration; the stored linkages should only ADD further linked accounts on top of it. Account ids outside that union keep the existing whole-request 403 with the existing message template.

Traces: invoicing.batch-get-invoice-profile-unlinked-account-rejected. Relevant code: services/service-com-amazonaws-invoicing-invoicing/src/ops/batch_get_invoice_profile.rs lines 180-197 (the readable-set membership test and the 403 it returns), services/service-com-amazonaws-invoicing-invoicing/src/state.rs lines 597-642 (accounts_the_requester_may_read) and lines 2152-2177 (not_authorized_for_account, whose message wording is correct).

## Evidence
Expected (real AWS): invoicing.batch_get_invoice_profile(AccountIds=[<caller account id from sts:GetCallerIdentity>]) -> HTTP 200, body {"Profiles": [{"AccountId": "<caller account id>", ...}]} — at least one profile whose AccountId equals the caller's own account. Only after that does the check exercise the negative case: AccountIds=[<caller account>, "111111111111"] -> HTTP 403 AccessDeniedException with message "Account <caller account> is not authorized to access resources for account 111111111111".

Actual (emulator): the FIRST call already fails —
  botocore.errorfactory.AccessDeniedException: An error occurred (AccessDeniedException) when calling the BatchGetInvoiceProfile operation: Account 000000000000 is not authorized to access resources for account 000000000000
HTTP 403, error code AccessDeniedException, message naming the caller's own account as both the requester and the refused account. The message template itself matches AWS's wording (fixed text "Account " / " is not authorized to access resources for account ", variable parts = caller account id and the requested account id); the divergence is that the emulator classifies the caller's own account as an outsider, so a request AWS answers 200 is refused 403.

## Steps to Reproduce
1. Boot the emulator fresh (no invoice units created, empty invoicing state).
2. account_id = sts.get_caller_identity()["Account"].
3. invoicing.batch_get_invoice_profile(AccountIds=[account_id]).
4. Observe HTTP 403 AccessDeniedException "Account <account_id> is not authorized to access resources for account <account_id>" instead of HTTP 200 with a Profiles entry for account_id.
5. (The emulator's behavior is state-dependent: creating an invoice unit whose InvoiceReceiver or Rule.LinkedAccounts names account_id makes step 3 start succeeding, confirming the readable set is derived only from stored invoice units.)
