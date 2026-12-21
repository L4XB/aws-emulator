Issue-Source: trace-sweep-divergence
Issue-Trace: secretsmanager-staging-label-limit-counts-across-versions
Issue-Step: task#22
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: secretsmanager-staging-label-limit-counts-across-versions secretsmanager-staging-labels-after-label-moves-and-awscurrent-transfers secretsmanager-update-secret-version-stage-custom-label-move-refusals
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager|UpdateSecretVersionStage|4xx->2xx|$.Message
Issue-Key: secretsmanager|UpdateSecretVersionStage|4xx->2xx|$.__type
Issue-Key: secretsmanager|UpdateSecretVersionStage|4xx->2xx|status
Issue-Key: secretsmanager|ListSecretVersionIds|2xx->2xx|$.Versions[*]
Issue-Key: secretsmanager|GetSecretValue|2xx->2xx|$.VersionStages[*]
Issue-Key: secretsmanager|DescribeSecret|2xx->2xx|$.VersionIdsToStages.62e18f11-0d8f-445c-97c1-a6a328949740[*]
Issue-Key: secretsmanager|UpdateSecretVersionStage|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07

# secretsmanager staging labels: AWSPENDING survives an AWSCURRENT move and the per-secret label limit is unenforced

> _Note: this issue was identified against the code base at commit `cac3635af5261e2c1e4ce9ac10b7f8724f3a9e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateSecretVersionStage

## Description
Five net-new root causes in secretsmanager's staging-label handling. None was marked ALREADY FILED or OWNED; the open rotation issues (20261027T052624Z, 20261028T061500Z, 20261030T010250Z) concern RotateSecret driving a rotation, not the label mechanics below.

Cause 1 of 5: the per-secret staging-label limit is not enforced.
AWS: Smithy UpdateSecretVersionStage declares LimitExceededException (client, HTTP 400) and takes a required VersionStage (@length 1..256). A secret may carry at most 20 staging labels counted across all of its versions; the call that would attach the 21st is refused with HTTP 400, __type LimitExceededException and the fixed message "You exceeded the maximum number of staging labels allowed on a secret." Nothing is attached.
Emulator: the call answers HTTP 200 with no error members and the label is attached.
Why: a client can grow a secret past the limit AWS enforces, so the same label scheme that works in the emulator fails in production at exactly the point the quota bites, and LimitExceededException is never surfaced.
Fix: the staging-label validation in the UpdateSecretVersionStage handler — count labels across the secret's versions before attaching.
Traces: secretsmanager-staging-label-limit-counts-across-versions#task#22 (cluster also covers secretsmanager-staging-labels-after-label-moves-and-awscurrent-transfers#task#14 and secretsmanager-update-secret-version-stage-custom-label-move-refusals#task#5, task#6).

Cause 2 of 5: ListSecretVersionIds reports the over-limit label as attached.
AWS: after the refusal in Cause 1, the version's VersionStages still contains only the labels that were accepted, so the listing shows that set and not the rejected label.
Emulator: the version's VersionStages carries one more label than AWS reports — the label whose attachment should have been refused.
Why: the secret's version/stage map reports a state AWS cannot produce, so anything that reasons over the stage map (rotation tooling, label-based reads) is fed the wrong set.
Fix: downstream of Cause 1 — the version-stage state must not absorb a label whose attachment is refused.
Traces: secretsmanager-staging-label-limit-counts-across-versions#task#23.

Cause 3 of 5: moving AWSCURRENT onto a version does not clear AWSPENDING from it.
AWS: when AWSCURRENT is moved onto the version that holds AWSPENDING, Secrets Manager updates the version's label set so the version reports AWSCURRENT, and the AWSPENDING label does not remain alongside it; GetSecretValue for that version reports the resulting stage list.
Emulator: GetSecretValue reports AWSPENDING at the position where AWS reports AWSCURRENT — the pending label is left attached after the transfer.
Why: rotation clients key on AWSPENDING to decide whether a rotation is still in flight; a version that is current but still labelled pending makes a completed promotion look unfinished, and reads routed to AWSPENDING resolve to the live value.
Fix: the AWSCURRENT transfer logic in the UpdateSecretVersionStage handler and the secret's version-stage state.
Traces: secretsmanager-staging-labels-after-label-moves-and-awscurrent-transfers#task#15.

Cause 4 of 5: DescribeSecret's VersionIdsToStages shows the same stale AWSPENDING.
AWS: DescribeSecret's VersionIdsToStages map reflects the post-transfer label set for that version id, containing AWSCURRENT where the emulator reports AWSPENDING.
Emulator: the version id's stage list in VersionIdsToStages carries AWSPENDING at that position.
Why: the metadata view of the secret contradicts the real label state, so an operator inspecting the secret concludes a rotation is pending that has in fact completed.
Fix: same state as Cause 3, read back through DescribeSecret's projection of VersionIdsToStages.
Traces: secretsmanager-staging-labels-after-label-moves-and-awscurrent-transfers#task#16.

Cause 5 of 5: the "label not attached" refusal is worded differently from AWS.
AWS: UpdateSecretVersionStage with RemoveFromVersionId naming a version that does not carry the given VersionStage is refused HTTP 400 with "Staging label <VersionStage> isn't currently attached to version <RemoveFromVersionId>." — the fixed text is "Staging label ", " isn't currently attached to version " and the trailing period; the label name and version id are taken verbatim from the request.
Emulator: it answers "Staging label <VersionStage> is not attached to version <RemoveFromVersionId>." — "is not attached" instead of "isn't currently attached".
Why: a client matching the refusal text (rotation frameworks do) does not recognise it, and an emulator-tested retry path breaks against AWS.
Fix: the message construction in the UpdateSecretVersionStage handler's remove-label branch.
Traces: secretsmanager-update-secret-version-stage-custom-label-move-refusals#task#7.

## Evidence
Cause 1 (secretsmanager-staging-label-limit-counts-across-versions#task#22): expected HTTP 400 with {"__type": "LimitExceededException", "Message": "You exceeded the maximum number of staging labels allowed on a secret."}; got HTTP 200 with neither member.
Cause 2 (#task#23): $.Versions[1].VersionStages expected 9 labels for that version; got 10 — the extra entry is the label whose attachment Cause 1 should have refused (this recording's names l00..l20 are request values, not part of the requirement).
Cause 3 (secretsmanager-staging-labels-after-label-moves-and-awscurrent-transfers#task#15): $.VersionStages[1] expected "AWSCURRENT", got "AWSPENDING" (both HTTP 200).
Cause 4 (#task#16): $.VersionIdsToStages.<versionId>[1] expected "AWSCURRENT", got "AWSPENDING".
Cause 5 (secretsmanager-update-secret-version-stage-custom-label-move-refusals#task#7): $.Message expected "Staging label AWSPENDING isn't currently attached to version <versionId>.", got "Staging label AWSPENDING is not attached to version <versionId>."

## Steps to Reproduce
Cause 1/2: CreateSecret, PutSecretValue to get a second version, then UpdateSecretVersionStage repeatedly with distinct custom VersionStage values until the secret carries 20 labels across its versions; the next attach answers 200 instead of LimitExceededException, and ListSecretVersionIds then shows that label.
Cause 3/4: CreateSecret, PutSecretValue with VersionStages=[AWSPENDING], then UpdateSecretVersionStage(VersionStage=AWSCURRENT, MoveToVersionId=<pending version>, RemoveFromVersionId=<current version>); GetSecretValue and DescribeSecret still report AWSPENDING on the promoted version.
Cause 5: UpdateSecretVersionStage(SecretId, VersionStage=AWSPENDING, RemoveFromVersionId=<a version that does not carry it>).
