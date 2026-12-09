Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-create-association-command-document-parameter-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-create-association-command-document-parameter-refusals ssm-create-association-schedule-below-half-hour-and-unsupported-forms ssm-list-commands-filter-value-and-combination-refusals ssm-ops-summary-aggregator-rejections ssm-resource-compliance-summaries-forged-next-token ssm-resource-data-sync-create-invalid-configuration ssm-resource-data-sync-delete-unknown-sync-type ssm-resource-data-sync-list-sync-type-refused ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|CreateAssociation|4xx->4xx|$.Message
Issue-Key: ssm|ListCommands|4xx->4xx|$.message
Issue-Key: ssm|CreateResourceDataSync|4xx->4xx|$.Message
Issue-Key: ssm|DeleteResourceDataSync|4xx->4xx|$.Message
Issue-Key: ssm|ListResourceDataSync|4xx->4xx|$.Message
Issue-Related: 20261209T123728Z-ssm-refusals-carry-the-wrong-error-code-so.md
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM association, compliance, ops-summary and resource-data-sync refusal wording diverges

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssociation

## Description
Eight further net-new causes of emulator-authored refusal wording, on the association, command, ops-summary and resource-data-sync paths. Status and code match; the message does not.

Cause 1 of 8: CreateAssociation's missing-document-parameter message is generic.
AWS: Smithy: CreateAssociation models InvalidParameters (client, 400); recorded Message 'Parameter "line" requires a value.' - fixed text 'Parameter "' + the declared document parameter left without a value + '" requires a value.'
Emulator: 'Parameters provided in document are invalid or not supported.'
Why: AWS names the offending parameter; the emulator's blanket sentence makes a multi-parameter document impossible to debug from the refusal.
Fix: CreateAssociation parameter validation message (name the parameter that has no value).
Traces: ssm-create-association-command-document-parameter-refusals#task#2 (cluster also covers task#3, task#4 and ssm-create-association-schedule-below-half-hour-and-unsupported-forms#task#4)

Cause 2 of 8: ListCommands' invalid filter-value message uses the constraint template.
AWS: recorded message 'Invalid filter value [yesterday] for filter key InvokedAfter' - fixed text 'Invalid filter value [' + the submitted value + '] for filter key ' + the filter key.
Emulator: "Value 'yesterday' at 'filters.2.member.value' failed to satisfy constraint: Member must be a timestamp, for example 2024-07-07T00:00:00Z".
Why: the emulator reports a member-path constraint violation where AWS reports a filter-level refusal naming the key, so clients cannot map the error back to the filter they sent.
Fix: ListCommands filter validation message.
Traces: ssm-list-commands-filter-value-and-combination-refusals#task#3

Cause 3 of 8: GetOpsSummary's empty-aggregator message.
AWS: recorded Message 'Inventory aggregator type name range must contain at least one key.' (entirely fixed text) for an aggregator whose type-name range carries no key.
Emulator: "The specified aggregator isn't valid for the group type. Verify that the aggregator you provided is supported."
Why: the specific structural rule is replaced by a catch-all, so three distinct aggregator refusals collapse into one indistinguishable message.
Fix: GetOpsSummary aggregator validation messages (one per structural rule).
Traces: ssm-ops-summary-aggregator-rejections#task#2 (cluster also covers task#3 and task#4)

Cause 4 of 8: ListResourceComplianceSummaries' forged-token refusal has no message.
AWS: recorded Message 'Failed to parse token' (entirely fixed text).
Emulator: Message member absent.
Why: the 400 carries no reason at all.
Fix: ListResourceComplianceSummaries NextToken validation (emit the message).
Traces: ssm-resource-compliance-summaries-forged-next-token#task#2

Cause 5 of 8: CreateResourceDataSync's missing-SyncSource message.
AWS: recorded Message 'SyncSource required when `SyncType: SyncFromSource` is specified' - entirely fixed text, including the backticks.
Emulator: 'SyncSource is required if the SyncType value is SyncFromSource.'
Why: paraphrased refusal; exact-message assertions fail.
Fix: CreateResourceDataSync validation message.
Traces: ssm-resource-data-sync-create-invalid-configuration#task#1 (cluster also covers task#2)

Cause 6 of 8: DeleteResourceDataSync's unknown sync-type message.
AWS: recorded Message 'Invalid Sync type.Values could be [SyncFromSource, SyncToDestination]' - entirely fixed text (note: no space after the period, and the submitted value is NOT echoed).
Emulator: 'The sync type SyncSideways is not valid. Specify either SyncToDestination or SyncFromSource.'
Why: the emulator invents a sentence and echoes the request value where AWS emits a fixed enumeration.
Fix: DeleteResourceDataSync validation message.
Traces: ssm-resource-data-sync-delete-unknown-sync-type#task#2

Cause 7 of 8: ListResourceDataSync's unknown sync-type message.
AWS: recorded Message 'Invalid Sync type.Values could be [SyncFromSource, SyncToDestination]' - same fixed text as Cause 6.
Emulator: 'The sync type SyncToElsewhere is not valid. Specify either SyncToDestination or SyncFromSource.'
Why: same as Cause 6 on the list path; both call sites must emit the one AWS message.
Fix: ListResourceDataSync validation message (share the SyncType refusal renderer with DeleteResourceDataSync).
Traces: ssm-resource-data-sync-list-sync-type-refused#task#2

Cause 8 of 8: UpdateAssociation's invalid-schedule message drops the expression.
AWS: recorded Message 'Schedule expression cron(0 4 ? * FUNDAY *) is not a valid cron expression.' - fixed text 'Schedule expression ' + the submitted expression + ' is not a valid cron expression.'
Emulator: 'The schedule is invalid. Verify your cron or rate expression and try again.'
Why: the expression is the diagnostic; without it a client updating several associations cannot tell which expression failed.
Fix: UpdateAssociation schedule validation message.
Traces: ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type#task#4 (cluster also covers task#5)

## Evidence
Replay of simparity-wire-aws-v1, expected -> actual message at a matching 400:
1. 'Parameter "line" requires a value.' -> 'Parameters provided in document are invalid or not supported.' (4 steps).
2. 'Invalid filter value [yesterday] for filter key InvokedAfter' -> "Value 'yesterday' at 'filters.2.member.value' failed to satisfy constraint: Member must be a timestamp, for example 2024-07-07T00:00:00Z".
3. 'Inventory aggregator type name range must contain at least one key.' -> "The specified aggregator isn't valid for the group type..." (3 steps).
4. 'Failed to parse token' -> Message missing.
5. 'SyncSource required when `SyncType: SyncFromSource` is specified' -> 'SyncSource is required if the SyncType value is SyncFromSource.' (2 steps).
6. 'Invalid Sync type.Values could be [SyncFromSource, SyncToDestination]' -> 'The sync type SyncSideways is not valid...'.
7. same expected -> 'The sync type SyncToElsewhere is not valid...'.
8. 'Schedule expression cron(0 4 ? * FUNDAY *) is not a valid cron expression.' -> 'The schedule is invalid. Verify your cron or rate expression and try again.' (2 steps).

## Steps to Reproduce
Replay the corpus and inspect ssm-create-association-command-document-parameter-refusals#task#2, ssm-list-commands-filter-value-and-combination-refusals#task#3, ssm-ops-summary-aggregator-rejections#task#2, ssm-resource-compliance-summaries-forged-next-token#task#2, ssm-resource-data-sync-create-invalid-configuration#task#1, ssm-resource-data-sync-delete-unknown-sync-type#task#2, ssm-resource-data-sync-list-sync-type-refused#task#2, ssm-update-association-refuses-bad-schedule-parameters-target-maps-and-document-type#task#4.
