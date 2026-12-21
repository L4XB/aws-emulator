Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: backup-external.appliance-tag-map-past-its-bounds-rejected backup-external.appliance-tag-request-for-unknown-id-rejected backup-external.pending-appliance-force-delete-rejected backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn backup-external.pending-appliance-rejects-empty-agent-upgrade-window
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external.appliance-tag-map-past-its-bounds-rejected|_refused#20|AssertionError|raise AssertionError(f"CreateAppliance with {len(tag_map)} tags was accepted: {arn!r}")
Issue-Key: backup-external.appliance-tag-request-for-unknown-id-rejected|run#24|AssertionError|assert message == "Resource not found.", f"{label} on an unknown appliance said {message!r}"
Issue-Key: backup-external.pending-appliance-force-delete-rejected|run#33|AssertionError|assert code == "ValidationException", (
Issue-Key: backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn|run#54|AssertionError|assert matched, f"the deleted-appliance refusal message {message!r} does not match its template"
Issue-Key: backup-external.pending-appliance-rejects-empty-agent-upgrade-window|run#36|AssertionError|assert (msg.startswith("StartHourUtc and EndHourUtc must not be equal")
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 6c9d6d51c2af891e9e787915089b37708a80f899

# backup-external: appliance tag quota unenforced, forced-delete uses the wrong error class, and three refusal messages diverge (5 causes)

> _Note: this issue was identified against the code base at commit `6c9d6d51c2af891e9e787915089b37708a80f899`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAppliance, TagResource, DeleteAppliance, PutAgentUpgradeSettings

## Description
Five distinct root causes in the backup-external emulator, all grounded in failing behavioral checks of this suite. They are independent and each must be closed before this issue is submitted.

Cause 1 of 5 — CreateAppliance accepts more than 50 user tags (the per-appliance tag quota is not enforced).
AWS: Smithy models the tag map only as AwsTagMap @length max 200 (key TagKey @length 1..128, value TagValue @length 0..256), and CreateAppliance declares ServiceQuotaExceededException (402) plus the common ValidationException (400). The recorded behavior is that the 200-entry map length is one bound and the per-appliance user-tag quota of 50 is a second, stricter one: a CreateAppliance carrying 51 tags is REFUSED with HTTP 400 ValidationException and the message 'The resultant tag set must not have more than 50 user tags.' — that whole sentence is fixed text; only the limit (50) is a value, and it is the service's quota, not anything from the request. (Recorded behavior only for the quota itself; the model states the 200-entry map bound, which the emulator does enforce, since the 201-entry case in the same check passed.)
Emulator: the 51-tag CreateAppliance is ACCEPTED and an appliance is created ('CreateAppliance with 51 tags was accepted: arn:aws:backup-external:<region>:<account>:appliance:<uuid>'). No refusal is produced at all.
Why: a client that relies on AWS rejecting an over-quota tag set sees the create succeed and an appliance exist with a tag set AWS would never store; tag-budget handling and cleanup paths that key on the 400 never run, and the account's resource count diverges from what the same request would produce against AWS.
Fix: CreateAppliance's tag validation (the shared appliance tag-set validation used by CreateAppliance/TagResource) must count the resulting user tags and refuse at >50 with ValidationException before any appliance record is written.
Traces: backup-external.appliance-tag-map-past-its-bounds-rejected.

Cause 2 of 5 — tag-plane operations on an appliance ARN that was never issued return the appliance-plane not-found text instead of AWS's flat 'Resource not found.'
AWS: Smithy: TagResource/UntagResource/ListTags take ResourceArn: TaggableResourceArn (pattern ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:[a-zA-Z0-9-]{1,32}[:/][a-zA-Z0-9_.:/-]{1,128}$) and model ResourceNotFoundException (404). For a well-formed ARN naming a resource that does not exist, the recorded refusal is HTTP 404, code ResourceNotFoundException, message exactly 'Resource not found.' — the message is entirely fixed text with NO variable part: the tag plane does not name the resource or its id. (That is the tag plane only; appliance-plane reads such as GetAppliance do name it, 'Appliance not found: <appliance-id>', with <appliance-id> taken from the request ARN.)
Emulator: TagResource on an unknown appliance ARN answers ResourceNotFoundException with 'Appliance not found: <appliance-id>' — it reuses the appliance-plane message template and interpolates the id from the request.
Why: clients and test suites that match the tag-plane not-found text (or that strip/compare messages between the tag plane and the appliance plane) get a message AWS never emits, and the emulator leaks a resource identifier into a response AWS keeps identifier-free.
Fix: the tag operations' resource-lookup/not-found path (TagResource, and the same helper serving UntagResource and ListTags) must raise the tag-plane ResourceNotFoundException with the fixed message, not the appliance-plane one.
Traces: backup-external.appliance-tag-request-for-unknown-id-rejected.

Cause 3 of 5 — DeleteAppliance with Force=true on a PENDING appliance is refused with the wrong error class (and therefore the wrong status).
AWS: Smithy: DeleteAppliance.Force (httpQuery 'force') is documented 'You can force deletion only when the appliance management status is DISCONNECTED or DELETE_FAILED.' DeleteAppliance models both ValidationException (400) and ConflictException (409). The recorded refusal for a forced delete of an appliance in another state is HTTP 400 ValidationException, message 'Cannot force delete appliance <appliance-id>: force is only allowed when the appliance is in DISCONNECTED or DELETE_FAILED state, but it is in state <status>.' — fixed text is 'Cannot force delete appliance ' … ': force is only allowed when the appliance is in DISCONNECTED or DELETE_FAILED state, but it is in state ' … '.'; the variable parts are the appliance id from the request ARN and the appliance's current ApplianceManagementStatus from emulator state (PENDING in the recording).
Emulator: the same call answers code 'ConflictException' (HTTP 409).
Why: AWS classifies a force on a non-forcible state as a request-validation error, not a state conflict. A client branching on the error code retries a 409 as a transient conflict (or waits for the state to settle) when AWS tells it the request itself is unacceptable, so the call is retried forever instead of being corrected.
Fix: DeleteAppliance's handler/validation for the Force flag — the state gate must emit ValidationException with the force-state message instead of the generic state-conflict path.
Traces: backup-external.pending-appliance-force-delete-rejected.

Cause 4 of 5 — PutAgentUpgradeSettings with StartHourUtc == EndHourUtc is refused with a reworded message.
AWS: Smithy: PutAgentUpgradeSettings documents 'Window must be ≥1 hour (StartHourUtc != EndHourUtc)'; StartHourUtc/EndHourUtc target HourOfDayUtc @range 0..23. The recorded refusal is HTTP 400 ValidationException whose message begins with the fixed text 'StartHourUtc and EndHourUtc must not be equal' and ends with the fixed text '(window duration would be zero)'; any hour value named in between comes from the request.
Emulator: answers ValidationException with 'The request contains invalid parameters: StartHourUtc and EndHourUtc must differ, because the daily upgrade window must be at least one hour long.' — different wording, and it is prefixed with the ValidationException shape's own documentation sentence ('The request contains invalid parameters:'), which is not part of any AWS message.
Why: the error code is right but the text is not AWS's, so clients that surface or match the message report a refusal AWS never words that way; the generic doc-sentence prefix also indicates the message is being assembled from the exception shape's documentation rather than from the operation's validation rule, which will mis-word other ValidationExceptions in the same handler.
Fix: PutAgentUpgradeSettings' window validation must emit AWS's zero-duration message verbatim, and the ValidationException serializer must stop prefixing the shape documentation to the message.
Traces: backup-external.pending-appliance-rejects-empty-agent-upgrade-window.

Cause 5 of 5 — PutAgentUpgradeSettings on a DELETED appliance returns a generic state-conflict message instead of AWS's operation-specific one.
AWS: Smithy: PutAgentUpgradeSettings models ConflictException (409). The recorded refusal for an appliance whose ApplianceManagementStatus is DELETED is HTTP 409, code ConflictException, message 'Cannot update agent upgrade settings for appliance <appliance-id>: appliance is in state DELETED.' — fixed text 'Cannot update agent upgrade settings for appliance ' … ': appliance is in state DELETED.', with the appliance id from the request ARN as the only variable part.
Emulator: answers ConflictException with 'The request conflicts with the current state of the specified resource: appliance arn:aws:backup-external:<region>:<account>:appliance:<uuid> has an appliance management status of DELETED, and agent upgrade settings can be configured only before it is deleted.' — the ConflictException shape's documentation sentence followed by a hand-written clause, naming the full ARN instead of the appliance id.
Why: the message is not AWS's for this operation, so clients that parse or display it diverge; the shape-documentation prefix shows the conflict message is built from the error shape rather than the operation's state gate. This is the same defect shape as open issue 20261220T094548Z-backup-external-updateappliance-on-a-deleted-appliance-returns.md, but on a different operation (PutAgentUpgradeSettings, with its own message template), so that issue does not cover it.
Fix: PutAgentUpgradeSettings' deleted-state gate must emit the operation's own ConflictException message (appliance id, not ARN), and the ConflictException serializer must not prepend the shape documentation.
Traces: backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn (the deleted-appliance assertion it fails on), and backup-external.pending-appliance-rejects-empty-agent-upgrade-window asserts the same template after cause 4.

## Evidence
Cause 1 — check backup-external.appliance-tag-map-past-its-bounds-rejected:
  expected: ('ValidationException', 'The resultant tag set must not have more than 50 user tags.') for CreateAppliance with 51 tags
  actual:   AssertionError: CreateAppliance with 51 tags was accepted: 'arn:aws:backup-external:us-west-2:000000000000:appliance:<uuid>' (HTTP 201, appliance created)
  (the 201-tag case against the modelled AwsTagMap @length max 200 passed, so only the 50-user-tag quota is missing)

Cause 2 — check backup-external.appliance-tag-request-for-unknown-id-rejected:
  expected: code 'ResourceNotFoundException', message 'Resource not found.'
  actual:   AssertionError: TagResource on an unknown appliance said 'Appliance not found: <appliance-id>'

Cause 3 — check backup-external.pending-appliance-force-delete-rejected:
  expected: HTTP 400, code 'ValidationException', message 'Cannot force delete appliance <appliance-id>: force is only allowed when the appliance is in DISCONNECTED or DELETE_FAILED state, but it is in state PENDING.'
  actual:   AssertionError: a forced delete of a PENDING appliance answered code 'ConflictException', expected ValidationException (HTTP 409)

Cause 4 — check backup-external.pending-appliance-rejects-empty-agent-upgrade-window (StartHourUtc=5, EndHourUtc=5):
  expected: ValidationException, message starting 'StartHourUtc and EndHourUtc must not be equal' and ending '(window duration would be zero)'
  actual:   AssertionError: a 5-5 window was refused with message 'The request contains invalid parameters: StartHourUtc and EndHourUtc must differ, because the daily upgrade window must be at least one hour long.'

Cause 5 — check backup-external.pending-appliance-refuses-malformed-tag-key-hour-and-arn (PutAgentUpgradeSettings on the DELETED appliance):
  expected: ConflictException matching r'Cannot update agent upgrade settings for appliance ([a-zA-Z0-9-]{36}): appliance is in state DELETED\.'
  actual:   AssertionError: the deleted-appliance refusal message 'The request conflicts with the current state of the specified resource: appliance arn:aws:backup-external:us-west-2:000000000000:appliance:<uuid> has an appliance management status of DELETED, and agent upgrade settings can be configured only before it is deleted.' does not match its template

(ARNs, uuids, region and account above are per-run values from one replay and are not part of any requirement; the fixed message text and the request/state-derived variable parts are.)

## Steps to Reproduce
Replay the behavioral suite against the emulator and run the five listed checks; each reproduces its cause directly:

1. Cause 1: create an IAM role trusted by backup-external.amazonaws.com with backup-external:AppliancePlatform, then CreateAppliance(ApplianceName=..., EnvironmentType=EC2/VMWARE, ApplianceIamRoleArn=role, NodeFaultTolerance=1, NetworkConfiguration=..., Tags=<51 distinct tags>). AWS refuses with 400 ValidationException 'The resultant tag set must not have more than 50 user tags.'; the emulator returns 201 and an ApplianceArn. (A 201-tag map is correctly refused for the @length max 200 bound.)
2. Cause 2: with an appliance created as above, build a same-form ARN whose appliance id is a fresh uuid that was never created, and call TagResource(ResourceArn=<that ARN>, Tags={'stage':'beta'}) (likewise UntagResource/ListTags). AWS: 404 ResourceNotFoundException 'Resource not found.'; the emulator: 'Appliance not found: <id>'.
3. Cause 3: on an appliance with no nodes (ApplianceManagementStatus PENDING), call DeleteAppliance(ApplianceArn=..., Force=True). AWS: 400 ValidationException 'Cannot force delete appliance <id>: force is only allowed when the appliance is in DISCONNECTED or DELETE_FAILED state, but it is in state PENDING.'; the emulator: 409 ConflictException.
4. Cause 4: on that PENDING appliance, call PutAgentUpgradeSettings(ApplianceArn=..., EnableAutoUpgrade=True, StartHourUtc=5, EndHourUtc=5) and compare the ValidationException message.
5. Cause 5: DeleteAppliance the appliance, poll GetAppliance until ApplianceManagementStatus is DELETED, then call PutAgentUpgradeSettings(ApplianceArn=..., EnableAutoUpgrade=False) and compare the ConflictException message with 'Cannot update agent upgrade settings for appliance <id>: appliance is in state DELETED.'
