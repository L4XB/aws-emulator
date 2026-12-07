Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: fms.get-admin-scope-malformed-account-rejected fms.list-admin-accounts-for-organization-unconfigured-not-found
Issue-Shape-Id: com.amazonaws.fms#AWSFMS_20180101
Issue-Key: fms|DescribeOrganization|AWSOrganizationsNotInUseException
Issue-Commit: caada26f0becf487b3ad842a83ababa1109cd184

# Fresh emulator records no organization membership: DescribeOrganization answers 404 AWSOrganizationsNotInUseException and FMS's management-account-only gates never fire

> _Note: this issue was identified against the code base at commit `caada26f0becf487b3ad842a83ababa1109cd184`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeOrganization

## Description
Cause 1 of 1: the account the emulator presents belongs to no organization on a freshly booted emulator, so the organization-membership read every organization-scoped Firewall Manager call is decided from refuses, and both fms checks below die on it.

AWS: Smithy (organizations) DescribeOrganization — input smithy.api#Unit, output Organization; documented "Retrieves information about the organization that the user's account belongs to. This operation can be called from any account in the organization." Its modelled AWSOrganizationsNotInUseException (httpError 404) is the answer for an account that is a member of no organization. In the recorded environment that is NOT the caller's situation: the calling account is a MEMBER of an organization it does not manage, so DescribeOrganization returns 200 with Organization$MasterAccountId set to an account other than the caller's, and the Firewall Manager calls reserved to the management account refuse the caller. Smithy (fms): GetAdminScope and ListAdminAccountsForOrganization both declare InvalidOperationException (httpError 400); ListAdminAccountsForOrganization is documented "This operation can be called only from the organization's management account." The refusal message's fixed text is "<caller> is not the management account of the Organization but is attempting to perform an action that only the Organization management account can perform. The Organization management account is <management account>" — the two account ids are variable parts taken from the caller's identity and from Organizations' MasterAccountId, never literals.

Emulator: organizations DescribeOrganization answers HTTP 404 / AWSOrganizationsNotInUseException with message "Your account isn't a member of an organization. To make this request, you must use the credentials of an account that belongs to an organization." on a freshly booted emulator, because the service's startup store records no membership at all (it holds only an unanswered invitation to join). The consequence on the fms side is the same root cause seen from the other end: the management-account-only gate is decided from that same membership answer, and for a caller that belongs to NO organization it refuses nothing — so GetAdminScope for a well-formed, unregistered account and ListAdminAccountsForOrganization are answered from Firewall Manager's own state instead of the modelled InvalidOperationException naming the caller and the organization's management account.

The positive controls in the same two checks DID pass and are not part of this issue: GetAdminScope(AdminAccount="not-an-account-id") correctly answers ValidationException with the "1 validation error detected: Value '<value>' at 'adminAccount' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]+$" message, and GetAdminAccount on an unconfigured organization correctly answers ResourceNotFoundException with an empty message.

Why: a client that reads its organization's management account before making an organization-scoped call (exactly what the AWS console and the AWS CLI's Firewall Manager flows do) gets a 404 instead of its organization, and cannot proceed. Worse, every Firewall Manager call that AWS reserves to the organization's management account is silently OPEN on this emulator: a member-account caller that AWS refuses with InvalidOperationException is served a success or a different error, so a client cannot exercise or test that authorization boundary at all.

Fix: the Organizations service's startup/default state and the one membership answer it feeds (services/service-com-amazonaws-organizations-awsorganizationsv20161128/src/state.rs — the Default impl and caller_organization), which is what services/service-com-amazonaws-fms-awsfms-20180101/src/state/management_account.rs reads through caller_organization_management_account. The fms handlers themselves already consult it and already word the refusal in one place; nothing in fms needs new validation logic, the membership the fresh control plane presents is what diverges.

Traces: the two failing fms checks listed below; both abort inside the shared helper call ctx.client("organizations").describe_organization()["Organization"]["MasterAccountId"], so their InvalidOperationException assertions were never reached and are unverified until this is fixed.

## Evidence
Check fms.get-admin-scope-malformed-account-rejected and check fms.list-admin-accounts-for-organization-unconfigured-not-found both error with:

  botocore.errorfactory.AWSOrganizationsNotInUseException: An error occurred (AWSOrganizationsNotInUseException) when calling the DescribeOrganization operation: Your account isn't a member of an organization. To make this request, you must use the credentials of an account that belongs to an organization.

Expected (recorded AWS): DescribeOrganization returns 200 with Organization.MasterAccountId = the organization's management account, an account other than the caller's; the caller is a member of that organization.
Actual (emulator): HTTP 404, Code=AWSOrganizationsNotInUseException, Message="Your account isn't a member of an organization. To make this request, you must use the credentials of an account that belongs to an organization."

Downstream, still-unverified expectation of both checks: fms GetAdminScope(AdminAccount=<well-formed 12-digit account that is not a registered administrator>) and fms ListAdminAccountsForOrganization() must each fail with Code=InvalidOperationException and Message "<caller account> is not the management account of the Organization but is attempting to perform an action that only the Organization management account can perform. The Organization management account is <Organization.MasterAccountId>" — fixed text as quoted, with the caller account and the management account supplied from the request identity and Organizations state. The emulator's gate (management_account_only_caller_refusal, services/service-com-amazonaws-fms-awsfms-20180101/src/state/management_account.rs lines 166-175) returns None when the caller belongs to no organization, so with the current startup state that refusal cannot be produced.

Passing arms of the same checks (NOT defects, recorded for scope): GetAdminScope with AdminAccount="not-an-account-id" -> ValidationException, message "1 validation error detected: Value 'not-an-account-id' at 'adminAccount' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]+$"; GetAdminAccount -> ResourceNotFoundException with an empty message.

## Steps to Reproduce
1. Boot the emulator fresh (no requests made).
2. Call organizations DescribeOrganization with the emulator's default credentials. Observed: HTTP 404 AWSOrganizationsNotInUseException ("Your account isn't a member of an organization..."). Expected: 200 with Organization.MasterAccountId naming the organization's management account, which is not the caller's account.
3. Call fms ListAdminAccountsForOrganization with no arguments. Expected: InvalidOperationException whose message names the caller and that management account. Observed today: the management-account-only gate does not fire at all, because the caller belongs to no organization in the emulator's store.
4. Call fms GetAdminScope(AdminAccount="999999999999") — a well-formed account id that is not a registered Firewall Manager administrator. Expected: the same InvalidOperationException. Observed today: answered from Firewall Manager's own state instead of being refused.
5. Replay the two checks in trace_ids to confirm.
