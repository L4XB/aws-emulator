Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__route53.change-rrsets-grant-limited-to-one-record-name-denied-for-a-batch-naming-another iam__route53.change-rrsets-grant-limited-to-the-create-action-denies-an-upsert-of-its-own-record iam__route53.rrset-protection-actions-granted-on-one-hosted-zone-denied-on-another iam__route53.rrset-protection-grant-conditioned-on-record-types-denied-for-a-batch-with-another-type
Issue-Key: iam__route53.change-rrsets-grant-limited-to-one-record-name-denied-for-a-batch-naming-another|_refusal#26|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: iam__route53.change-rrsets-grant-limited-to-the-create-action-denies-an-upsert-of-its-own-record|_refusal#26|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: iam__route53.rrset-protection-actions-granted-on-one-hosted-zone-denied-on-another|_refusal#30|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: iam__route53.rrset-protection-grant-conditioned-on-record-types-denied-for-a-batch-with-another-type|_refusal#27|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# iam__route53: 2 net-new causes — Route 53 record-change condition keys and record-set-protection authorization are not evaluated, so scoped-down roles are allowed everything

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
Two net-new root causes under the iam__route53 heading. Each cause is numbered with its own failing check ids; both must be closed before submitting.

Cause 1 of 2: the route53 condition keys that scope ChangeResourceRecordSets are not evaluated, so a role whose grant is limited by record name or by action is allowed any batch.
AWS: per the specifying-conditions-route53 documentation, route53:ChangeResourceRecordSets supports the condition keys route53:ChangeResourceRecordSetsNormalizedRecordNames, route53:ChangeResourceRecordSetsActions and route53:ChangeResourceRecordSetsRecordTypes. A grant conditioned with ForAllValues:StringEquals on normalized record names matches that name in any case, but a batch that ALSO names another record set is denied whole with AccessDenied and applies nothing (a grant naming both records allows it). A grant limited to the CREATE action leaves an UPSERT of the role's own record AccessDenied with the record unchanged; adding UPSERT allows it while DELETE stays denied.
Emulator: both batches are accepted — 200 with a PENDING ChangeInfo ("expected the request to be refused, but it succeeded: {... 'ChangeInfo': {'Id': '/change/CDAR4MR3ZEHQP6S', 'Status': 'PENDING' ...}}" and the same for the UPSERT case) — so neither the name condition nor the action condition has any effect.
Why: these condition keys are the only way to delegate record management for part of a zone. A role that AWS confines to one record name and one action can, on the emulator, rewrite or delete every record in the zone; anything validating a least-privilege policy before shipping it gets a false pass on a policy that is not in fact enforced.
Fix: the request authorization stage for ChangeResourceRecordSets — the batch's normalized record names, actions and record types must be materialised as condition-key values and evaluated against the caller's policy before any change is applied, with the whole batch denied on any non-matching entry.
Traces: iam__route53.change-rrsets-grant-limited-to-one-record-name-denied-for-a-batch-naming-another, iam__route53.change-rrsets-grant-limited-to-the-create-action-denies-an-upsert-of-its-own-record.

Cause 2 of 2: record-set-protection operations are not authorized at all — neither the hosted-zone resource ARN nor the record-type condition is enforced.
AWS: per the rrset-protection and specifying-conditions-route53 documentation, CreateResourceRecordSetProtections / ListResourceRecordSetProtections are authorized against the hosted zone's ARN (arn:<partition>:route53:::hostedzone/<zone id>): protection actions granted on one zone work there but are AccessDenied on another zone of the same account, which is left without a protection. A protection grant conditioned on record types allows a TXT-only batch but denies a batch that adds an MX protection, creating nothing, while a zone granted without that condition is allowed.
Emulator: both calls on the zone that is NOT granted, and the batch carrying the off-condition record type, succeed — 200 with an empty body ("expected the request to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '143' ...}}}").
Why: a role scoped to protect record sets in one zone can protect (and list protections in) every zone in the account, and a type-scoped grant covers every type. Record-set protection is a safety control, so mis-scoped authorization lets one team pin or inspect another team's records.
Fix: the request authorization stage for the record-set-protection operations — the hosted-zone ARN must be the authorization resource and the batch's record types exposed as condition-key values, denied before any protection is created or listed.
Traces: iam__route53.rrset-protection-actions-granted-on-one-hosted-zone-denied-on-another, iam__route53.rrset-protection-grant-conditioned-on-record-types-denied-for-a-batch-with-another-type.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading iam__route53: 0/4 passed; all four failing checks are net-new (no ALREADY FILED / OWNED marker). Each check creates an IAM role with an inline policy, assumes it with STS and calls Route 53 as that role, so the positive controls in the same checks prove the role's allowed calls work.

Cause 1:
- change-rrsets-grant-limited-to-one-record-name-denied-for-a-batch-naming-another: policy statement {"Action": "route53:ChangeResourceRecordSets", "Resource": "arn:<partition>:route53:::hostedzone/<zone>", "Condition": {"ForAllValues:StringEquals": {"route53:ChangeResourceRecordSetsNormalizedRecordNames": [<one name>], "route53:ChangeResourceRecordSetsRecordTypes": ["TXT"]}}} — a batch naming a second record answered 200: "expected the request to be refused, but it succeeded: {... 'ChangeInfo': {'Id': '/change/CDAR4MR3ZEHQP6S', 'Status': 'PENDING' ...}}".
- change-rrsets-grant-limited-to-the-create-action-denies-an-upsert-of-its-own-record: the same statement shape conditioned on route53:ChangeResourceRecordSetsActions = ["CREATE"] — the UPSERT answered 200: "{... 'ChangeInfo': {'Id': '/change/CJ0KSAR283X21MJ', 'Status': 'PENDING' ...}}".
Cause 2:
- rrset-protection-actions-granted-on-one-hosted-zone-denied-on-another: the create/list on the ungranted zone answered 200 with an empty body (content-length 143) instead of AccessDenied.
- rrset-protection-grant-conditioned-on-record-types-denied-for-a-batch-with-another-type: the batch adding an MX protection answered 200 with an empty body (content-length 143) instead of AccessDenied with nothing created.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### iam__route53'.
3. Cause 1: create a role whose policy allows route53:ChangeResourceRecordSets on one hosted-zone ARN with ForAllValues:StringEquals on route53:ChangeResourceRecordSetsNormalizedRecordNames (one name) and record types; assume it and submit (a) a batch for that name in mixed case — allowed — and (b) a batch that also names another record — must be AccessDenied with nothing applied. Repeat with a grant conditioned on route53:ChangeResourceRecordSetsActions=["CREATE"]: an UPSERT of the role's own record must be AccessDenied and the record unchanged; adding UPSERT must allow it while DELETE stays denied.
4. Cause 2: create a role granted the protection actions on zone A's ARN only; assume it and call CreateResourceRecordSetProtections and ListResourceRecordSetProtections on zone B — both must be AccessDenied and zone B must hold no protection. Then grant the protection actions with ForAllValues:StringEquals on the record-type condition key for TXT and submit a batch containing an MX protection — it must be AccessDenied and create nothing, while the TXT-only batch and the unconditioned zone are allowed.
