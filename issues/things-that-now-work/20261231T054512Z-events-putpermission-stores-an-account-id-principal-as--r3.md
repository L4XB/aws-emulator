Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy|run#12|AssertionError|assert acct["Principal"] == {"AWS": _SECOND_PRINCIPAL}, (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 79e5b15f196d0253f78695249ce7635f4e2f2f7a

# events: PutPermission stores an account-id Principal as an IAM root ARN, so the bus policy DescribeEventBus returns never carries the bare 12-digit account id

> _Note: this issue was identified against the code base at commit `79e5b15f196d0253f78695249ce7635f4e2f2f7a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutPermission

## Description
One net-new root cause in the eventbridge (`events`) emulator's event-bus resource-policy surface, grounded in the one behavioral check of this suite that is not already owned by an open issue.

Cause 1 of 1: an account-id `Principal` granted with PutPermission is persisted/rendered as the expanded IAM root ARN instead of the bare 12-digit account id the request supplied, so the `Policy` member DescribeEventBus returns never echoes the granted account id.
Failing check: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy.

AWS: PutPermissionRequest.Principal is modelled as a string with @length min 1 / max 12 and @pattern ^(\d{12}|\*)$ (Smithy: com.amazonaws.eventbridge PutPermission input member Principal), documented as "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus. Specify \"*\" to permit any account to put events to your default event bus." The modelled length of 12 cannot even express an ARN, so the only value the grant can faithfully carry is the account id itself. The statement EventBridge adds to the bus's resource policy — read back as DescribeEventBus's `Policy` member (HTTP 200, Smithy: DescribeEventBusResponse.Policy) — carries that value verbatim: an account grant renders as "Principal": {"AWS": "<the 12-digit account id from the request>"} (the fixed text is the `AWS` key; the value is taken from the request), and a wildcard grant renders as the scalar "Principal": "*".

Emulator: PutPermission and DescribeEventBus both answer 200 and every other field of the statement (Sid, Effect, Action, Resource) is correct — including the replace-by-StatementId semantics, which the check's Sid-set assertion passes — but the account principal is written out as the expanded root ARN: "Principal": {"AWS": "arn:aws:iam::<account id>:root"} where AWS serves "Principal": {"AWS": "<account id>"}. The ARN form is derived from the request's account id, so the emulator is normalising/expanding a value the model and the service keep verbatim.

Why: a client that reads the bus policy back to compare it with what it granted — idempotent re-grant logic, IaC drift detection, policy diffing, or any code that indexes statements by principal account id — never finds the account-id string it wrote. The grant reads as absent or changed on every poll, so a converging controller re-issues PutPermission forever, and cross-account onboarding tooling reports the permission as missing when it is present.

Fix: the eventbridge PutPermission handler's policy-statement construction (and/or the DescribeEventBus `Policy` serializer that renders stored statements) in the events service crate — persist and emit the Principal exactly as supplied: the bare 12-digit account id under the `AWS` key and the scalar "*" for a wildcard, with no ARN expansion. Note that this exact root cause was filed before and is now marked FIXED as 20261225T180141Z-events-putpermission-stores-an-account-id-principal-as--r2.md and as cause 1 of 20261227T183329Z-events-2-net-new-causes-putpermission-principal-rendering.md; the behavioral check still observes the root-ARN form, so the fix did not land for the PutPermission/DescribeEventBus path this check exercises and the ARN expansion is still in place.

Traces: events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy (mismatch, assertion on the replaced statement's Principal).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### events` (1250/1384 overall; this is the only failing check in the run not marked ALREADY FILED or OWNED by an open issue).

[mismatch] events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy
  File "check_events_put_permission_same_statement_id_replaces_and_remove_all_clears_policy.py", line 42, in run
    assert acct["Principal"] == {"AWS": _SECOND_PRINCIPAL}, (
  AssertionError: the replaced statement must carry the second principal, got {'AWS': 'arn:aws:iam::444455556666:root'}

Expected (AWS): the statement whose Sid is the re-granted StatementId carries Principal == {"AWS": "<the 12-digit account id passed as Principal>"} — in this run that account id was the AWS documentation id 444455556666, but the requirement is "the account id from the request", not that literal value.
Actual (emulator): Principal == {"AWS": "arn:aws:iam::<that account id>:root"} — the account id expanded into an IAM root-user ARN.

The surrounding assertions that passed bound the defect: the Sid set after the four PutPermission calls is exactly the three StatementIds (so replace-by-StatementId works), and the per-statement Effect/Action/Resource triple is ("Allow", "events:PutEvents", <bus ARN>). The divergence is confined to how an account-id principal is rendered inside the policy.

Model citation: Smithy com.amazonaws.eventbridge PutPermissionRequest.Principal — @length {min: 1, max: 12}, @pattern ^(\d{12}|\*)$, documentation "The 12-digit Amazon Web Services account ID that you are permitting to put events to your default event bus. Specify \"*\" to permit any account to put events to your default event bus."; DescribeEventBusResponse.Policy (String) is the read-back of that policy.

## Steps to Reproduce
1. CreateEventBus(Name=<bus>).
2. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="*", StatementId="<sid-any>").
3. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="*", StatementId="<sid-org>", Condition={Type: "StringEquals", Key: "aws:PrincipalOrgID", Value: "<org id>"}).
4. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="<first 12-digit account id>", StatementId="<sid-acct>").
5. PutPermission(EventBusName=<bus>, Action="events:PutEvents", Principal="<second 12-digit account id>", StatementId="<sid-acct>") — the same StatementId, so it replaces the statement from step 4.
6. DescribeEventBus(Name=<bus>) and json-parse the `Policy` member; index the statements by Sid.
7. Read the statement whose Sid is <sid-acct>: the emulator answers Principal == {"AWS": "arn:aws:iam::<second account id>:root"}; AWS answers {"AWS": "<second account id>"} — the bare 12-digit account id exactly as the request supplied it. (The wildcard statements are rendered correctly as the scalar "*".)

Replay key: behavioral check events.put-permission-same-statement-id-replaces-and-remove-all-clears-policy.
