Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.condition-key-presence-per-service-through-null-session-policies iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy iam.deny-not-principal-levels-in-queue-and-bucket-policies iam.session-token-of-a-deleted-user-against-resource-policies iam.op-contract-resync-mfa-device iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions iam.session-of-a-deleted-role-against-resource-policies iam.unqualified-operator-on-multivalued-key-never-matches
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.condition-key-presence-per-service-through-null-session-policies|run#50|AssertionError|assert not wrong, text.replace(account, "<account>")
Issue-Key: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy|_await_marker#19|AssertionError|raise AssertionError(
Issue-Key: iam.deny-not-principal-levels-in-queue-and-bucket-policies|_await_version#21|AssertionError|raise AssertionError(
Issue-Key: iam.session-token-of-a-deleted-user-against-resource-policies|run#46|AssertionError|assert not wrong, "; ".join(wrong).replace(account, "<account>")
Issue-Key: iam.op-contract-resync-mfa-device|_wait_past_totp_window#15|Timeout|time.sleep(1)
Issue-Key: iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions|_await#27|Timeout|raise AssertionError(f"{what}: not reached within {_WAIT_S}s")
Issue-Key: iam.session-of-a-deleted-role-against-resource-policies|_make_role#37|Timeout|ctx.on_cleanup(_teardown(lambda: iam.delete_role_policy(RoleName=name, PolicyName=_POLICY),
Issue-Key: iam.unqualified-operator-on-multivalued-key-never-matches|_until_allowed#19|TimeoutError|raise TimeoutError("an allowed TagQueue: the run budget ended first; not graded")
Issue-Commit: cc8c6d4514b1c20009096c9d1c08086c7dabca5f

# iam: five policy-evaluation causes still open — global condition keys absent from the per-service request contexts, account-root and NotPrincipal resource-policy grants never effective, a deleted principal's credential still accepted by two services, ResyncMFADevice never settling, and three propagation polls that never settle

> _Provenance: these are the causes of
> `20261127T173710Z-iam-six-policy-evaluation-causes-global-condition-keys.md` that its fix did
> NOT close. That issue is resolved for exactly one of its six causes — the unique-id rewrite of
> a stored `Principal` whose entity is deleted, trace id
> `iam.trust-policy-principal-of-deleted-role-reads-back-as-unique-id`, which now passes — and
> its report has moved to `issues/things-that-now-work/`. The eight keys above are re-filed here
> unchanged so a later scan still owns them. The findings below are what that fix established
> while tracing them; nothing here is fixed._

## Operation
AssumeRole

## Description

=== Cause 1 of 5: the signed-request context omits the global condition keys, so a Null-conditioned Deny fires on every call ===
AWS: a direct SigV4 call carries `aws:SourceIp`, `aws:SecureTransport` and `aws:ViaAWSService`
in its request context, and does NOT carry `aws:CalledVia` (IAM User Guide, "AWS global condition
context keys"). A session policy of the form
`{Effect: Deny, Action: "*", Resource: "*", Condition: {Null: {<key>: "true"}}}` therefore must
NOT match for a key the request carries a value for — every probe (`dynamodb:DescribeTable`,
`sqs:GetQueueAttributes`, `sqs:ListQueues`, `s3:ListBucket`, `kms:DescribeKey`,
`lambda:GetAccountSettings`) succeeds — and must match only for `aws:CalledVia`.
Emulator: the per-service authorization gates do not publish those keys, so the clause is either
decided from their absence or left undecided, and a `Deny` wins either way — every probe is
refused, e.g. `('AccessDeniedException', 'User: <role>/… is not authorized to perform:
dynamodb:DescribeTable on resource: <table> with an explicit deny in a session policy')`.
Where it is, in code:
* `services/service-com-amazonaws-dynamodb-dynamodb-20120810/src/state/authorization.rs` —
  `published_condition_keys` / `condition_context` carry this service's own keys and the
  principal's tags, and no `aws:` global key at all. Filling `aws:SourceIp` and
  `aws:SecureTransport` needs the request's `::http::request::Parts` threaded into
  `condition_context`, which that gate is not handed today (IAM's own gate reads them through
  `state/authorization.rs`'s `Connection::of(parts)`, which is the shape to copy).
* `services/service-com-amazonaws-s3-amazons3/src/service/authorization.rs` —
  `PUBLISHED_CONDITION_KEYS` carries `aws:SourceIp` and `aws:SecureTransport` but no
  `aws:ViaAWSService`.
* `services/service-com-amazonaws-sqs-amazonsqs/src/state/authorization.rs` is the gate to copy:
  it publishes and fills the whole set, `aws:ViaAWSService` included.
Two of the keys the original report lists, `aws:PrincipalOrgID` and `aws:ResourceOrgID`, are a
different question: they are read from AWS Organizations' own store (as SQS's gate already does)
and the emulator's account belongs to NO organization until `organizations:CreateOrganization`
creates one — which is AWS's own availability rule for them ("included in the request context
only if the principal is a member of an organization"). Deciding whether the emulator's one
account should belong to an organization by default is a separate decision from this cause, and
changes what `organizations:DescribeOrganization` answers.
Traces: iam.condition-key-presence-per-service-through-null-session-policies.

=== Cause 2 of 5: an S3 bucket policy granting the account-root principal never becomes effective ===
AWS: when the caller's identity-based grant is withheld by a permissions boundary or a session
policy, a bucket policy naming the caller's ACCOUNT (`arn:aws:iam::<account>:root`) delegates to
the account, so the identity-based policy still has to allow the action; the read is then refused
`AccessDenied` with `... because no identity-based policy allows the s3:GetObject action`. When
the bucket policy instead names the ROLE, the refusal must name the withholding policy type
(`permissions boundary` / `session policy`), and when it names the SESSION the read succeeds.
Emulator: the `account` form never settles — the check's poll runs its full 150 s and the last
observation is `('AccessDenied', 'OK')`.
Traces: iam.bucket-policy-grant-to-role-session-or-account-under-a-boundary-or-session-policy.

=== Cause 3 of 5: a Deny with NotPrincipal in a queue or bucket policy never becomes effective at the account+role level ===
AWS: `NotPrincipal` with `Effect: Deny` in an SQS queue policy or an S3 bucket policy denies
everyone EXCEPT the listed principals, matched at each principal level (account root, role ARN,
assumed-role session ARN). With the account AND the role both excepted, the role's own calls must
pass on both services.
Emulator: one of the four graded calls stays denied for 180 s — last observation
`('OK', 'OK', 'AccessDenied', 'OK')`.
What was ruled out while tracing it: `::service_common::iam_authorization::names_principal`
already decides `NotPrincipal` as `hit != negated` over every spelling it is handed, and both
gates already hand it the session ARN, the role ARN, the account root ARN and the bare account id
for a DENY (`sqs/src/state/authorization.rs`'s `authorize_in_context`,
`s3/src/service/request_authorization.rs`'s `Caller::denied_spellings`). So the cause is
elsewhere — the next thing to check is which operation each of the four graded calls is and what
`PutBucketPolicy`/`SetQueueAttributes` accepted for the `account+role` version of the document.
Traces: iam.deny-not-principal-levels-in-queue-and-bucket-policies.

=== Cause 4 of 5: a deleted user's session token still authorizes at two services ===
AWS: the credentials of a DELETED user no longer authorize — a call made with that user's session
token is refused, not served.
Emulator: the workspace's one answer for "is this credential's principal gone"
(`sts_store::credential_principal_is_withdrawn`) now covers the IAM user a `GetSessionToken` or
`GetFederationToken` session stands on, so S3, KMS and Secrets Manager refuse such a credential
with their own unknown-credential code. Two legs remain:
* `('deleted', 'identity')` is `sts:GetCallerIdentity`, and STS's pre-dispatch refusal
  (`services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/src/service.rs`'s
  `override_operation`) asks only `access_key_is_usable`, not the withdrawal. Wiring it in
  contradicts
  `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/withdrawn_session_credentials.rs`,
  an existing suite that PINS `GetCallerIdentity` as served for a credential whose principal is
  gone. Whichever of the two is right has to be settled before either changes.
* `('deleted', 'send_user_grant')` and `('deleted', 'read_identity_grant')` are SQS, which has no
  `::service_common::unusable_credential::UnusableCredential` seam in
  `services/service-com-amazonaws-sqs-amazonsqs/src/service.rs` at all, so it accepts the
  credential and answers an authorization denial
  (`'… is not authorized to perform: sqs:getqueueattributes … because no identity-based policy
  allows the sqs:getqueueattributes action'`) where AWS answers an unresolved-credential refusal.
  KMS's and Secrets Manager's `override_operation` are the shape to copy.
Traces: iam.session-token-of-a-deleted-user-against-resource-policies.

=== Cause 5 of 5: ResyncMFADevice and three propagation polls never settle ===
AWS: `ResyncMFADevice` takes two consecutive TOTP codes for the device and either resynchronises
it (200) or is refused `InvalidAuthenticationCode` with `Authentication code for device is not
valid.`; and a trust-policy or identity-policy change becomes effective within seconds, which is
all the three polls below absorb. (a) A trust policy naming a role under a PATH as the principal
admits `AssumeRole` for that role's sessions; (b) a session minted from a role that is then
DELETED stops being honoured against resource policies; (c) a policy that allows `sqs:TagQueue`
makes `TagQueue` succeed.
Emulator: none reaches a verdict — the MFA check and (a) and (b) end `Check timed out after
60.0s`, and (c) ends `TimeoutError: an allowed TagQueue: the run budget ended first; not graded`.
What was ruled out while tracing them: `ResyncMFADevice` is implemented
(`services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/resync_mfa_device.rs`),
authenticates a PAIR of codes over a wider resync span than an enable, answers the modelled
`InvalidAuthenticationCodeException` with AWS's sentence, and computes RFC 6238 TOTP through the
`totp-lite` crate against this crate's own published test vectors; a role under a path resolves
through `sts::state::parse_role_arn`, `IamState::principal_sourced_policies` (which compares the
stored ARN, path included) and SQS's `role_arn_of_session`. The replay reports only the checks'
own harness frames and the last observation, which is not enough to place a cause — the next step
is the check sources, not more code reading.
Traces: iam.op-contract-resync-mfa-device,
iam.principal-arn-of-a-role-under-a-path-in-trust-and-resource-conditions,
iam.session-of-a-deleted-role-against-resource-policies,
iam.unqualified-operator-on-multivalued-key-never-matches.

## Steps to Reproduce
1. Cause 1: CreateRole, AssumeRole with a session policy
   `[{Allow *}, {Deny *, Condition: {Null: {<key>: "true"}}}]` for each of aws:SourceIp,
   aws:SecureTransport, aws:ViaAWSService and aws:CalledVia. With that session call
   dynamodb:DescribeTable, sqs:GetQueueAttributes, sqs:ListQueues, s3:ListBucket, kms:DescribeKey
   and lambda:GetAccountSettings. Only the aws:CalledVia session may be denied; observed every one
   of them is denied with the explicit-session-policy-deny message.
2. Cause 2: put an identity policy on a role allowing s3:GetObject but withhold it with a
   permissions boundary or a session policy; PutBucketPolicy naming
   `arn:aws:iam::<account>:root` as Principal; GetObject as that session and poll — the outcome
   must settle (AccessDenied naming the identity-based policy); observed the account form never
   settles within 150 s.
3. Cause 3: put an SQS queue policy and an S3 bucket policy each with
   `{Effect: Deny, NotPrincipal: {AWS: [<account root>, <role arn>]}, Action: *, Resource: *}`;
   call both services as that role; all four graded calls must pass; observed one stays
   AccessDenied for 180 s.
4. Cause 4: CreateUser U, CreateAccessKey for U, GetSessionToken as U, DeleteAccessKey,
   DeleteUserPolicy, DeleteUser, then call sts:GetCallerIdentity and SQS with that session token
   — both must be refused as an unresolved credential; observed 200 from STS and an authorization
   denial from SQS.
5. Cause 5: (a) CreateVirtualMFADevice + EnableMFADevice, then ResyncMFADevice with two
   consecutive TOTP codes and with a bad code — both must answer promptly (200 /
   InvalidAuthenticationCode 'Authentication code for device is not valid.'); (b) CreateRole under
   `/sim2real/behav/` and a second role whose trust policy names it, then AssumeRole and poll;
   (c) AssumeRole a role, DeleteRole it, then use the session against a resource policy and poll;
   (d) attach a policy allowing sqs:TagQueue and poll TagQueue until allowed. All must settle
   within seconds; observed none does.
