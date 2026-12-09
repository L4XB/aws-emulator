Issue-Source: trace-sweep-divergence
Issue-Trace: domain-upgrade-eligibility-check-history
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: domain-upgrade-eligibility-check-history opensearch-domain-tls-policy-change-and-upgrade-eligibility
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|UpgradeDomain|2xx->2xx|$.ChangeProgressDetails
Issue-Key: es|UpgradeDomain|2xx->2xx|$.UpgradeId
Issue-Key: es|GetUpgradeStatus|2xx->2xx|$.UpgradeName
Issue-Key: es|GetUpgradeHistory|2xx->2xx|$.UpgradeHistories[*].StartTimestamp
Issue-Key: es|GetUpgradeHistory|2xx->2xx|$.UpgradeHistories[*].StepsList[*].Issues
Issue-Key: es|GetUpgradeHistory|2xx->2xx|$.UpgradeHistories[*].StepsList[*].ProgressPercent
Issue-Key: es|GetUpgradeHistory|2xx->2xx|$.UpgradeHistories[*].UpgradeName
Issue-Key: es|DescribeDomainChangeProgress|2xx->2xx|$.ChangeProgressStatus.ChangeProgressStages[*]
Issue-Key: es|DescribeDomainChangeProgress|2xx->2xx|$.ChangeProgressStatus.LastUpdatedTime
Issue-Key: es|DescribeDomainChangeProgress|2xx->2xx|$.ChangeProgressStatus.StartTime
Issue-Key: es|DescribeDomainChangeProgress|2xx->2xx|$.ChangeProgressStatus.TotalNumberOfStages
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: domain upgrade and change-progress reporting is emulator-authored

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeDomain

## Description
The upgrade and change-progress surface reports its own vocabulary and omits the change handle AWS returns. 5 causes.

Cause 1 of 5 — UpgradeDomain omits ChangeProgressDetails.
AWS: UpgradeDomain's response carries ChangeProgressDetails {ChangeId, ConfigChangeStatus, InitiatedBy, LastUpdatedTime, Message, StartTime}; for a customer-initiated upgrade the recorded values are ConfigChangeStatus 'Completed', InitiatedBy 'CUSTOMER', Message null, with ChangeId a service-minted change handle and the two timestamps epoch seconds (the handle and instants are per-run values, not requirements).
Emulator: omits ChangeProgressDetails entirely (null).
Why: ChangeId is the handle DescribeDomainChangeProgress takes. Without it a client cannot follow the upgrade it just started, and InitiatedBy/ConfigChangeStatus — the fields that tell it whether the change is already done — are unavailable.
Fix: the UpgradeDomain handler's response projection — return the change record it creates.
Traces: domain-upgrade-eligibility-check-history#task#4.

Cause 2 of 5 — GetUpgradeStatus reports its own UpgradeName for an eligibility check.
AWS: for a pre-upgrade eligibility check AWS names the operation "Pre-Upgrade Check from <sourceVersion> to <targetVersion>" — "Pre-Upgrade Check from " and " to " are fixed, the two versions come from the request/state.
Emulator: answers "Upgrade eligibility check from <sourceVersion> to <targetVersion>".
Why: UpgradeName is surfaced to operators and matched by clients that distinguish an eligibility check from a real upgrade; a different sentence breaks that classification.
Fix: the upgrade-name construction shared by GetUpgradeStatus and GetUpgradeHistory.
Traces: domain-upgrade-eligibility-check-history#task#5 (cluster also covers opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#8).

Cause 3 of 5 — GetUpgradeHistory misreports step progress and the same UpgradeName.
AWS: Smithy: UpgradeStepItem {UpgradeStep, UpgradeStepStatus, Issues (list), ProgressPercent (double)}. Issues is "a list of strings containing detailed information about the errors encountered" and is null when there are none — AWS omits it rather than sending an empty list. The recorded PreUpgradeCheck step reports ProgressPercent 0.0, and the history row carries the "Pre-Upgrade Check from <X> to <Y>" name of cause 2.
Emulator: sends Issues as [] and reports ProgressPercent 100.0, plus its own UpgradeName. (The StartTimestamp on the row also carries the microsecond-precision defect filed separately.)
Why: Issues [] versus null is the difference between "no issues" and "not reported" for a client that tests presence; and reporting 100 % for a step AWS reports at 0 % makes a progress bar jump to complete before the check has run.
Fix: the GetUpgradeHistory projection — omit an empty Issues list and carry the real per-step progress.
Traces: domain-upgrade-eligibility-check-history#task#6.

Cause 4 of 5 — DescribeDomainChangeProgress publishes emulator-authored stages.
AWS: Smithy: ChangeProgressStage {Name (@length 1..64), Status, Description, LastUpdated}. For a domain-endpoint (TLS policy) change AWS reports exactly two stages: Name 'Validation' / Description 'Validation Succeeded.' and Name 'Applying endpoint related changes' / Description 'Successfully applied endpoint related changes.', and TotalNumberOfStages accordingly.
Emulator: publishes four stages of its own — 'Validating', 'Creating a new environment', 'Copying data', 'Switching over' — with its own descriptions, and a TotalNumberOfStages to match.
Why: the stage names and count are what a client renders and what it matches to decide which phase a change is in; a blue/green stage list for a change AWS applies at the endpoint tells the operator a cluster replacement is under way when none is.
Fix: the change-progress stage model for config changes — select the stage list from the kind of change applied.
Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#4.

Cause 5 of 5 — UpgradeDomain omits ChangeProgressDetails on the second fixture too.
AWS: as cause 1 — ChangeProgressDetails {ChangeId, ConfigChangeStatus 'Completed', InitiatedBy 'CUSTOMER', LastUpdatedTime, Message null, StartTime}.
Emulator: omits it.
Why/Fix: as cause 1; listed separately because it is a distinct fixture step a fixer must re-replay.
Traces: opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#7.

## Evidence
Cause 1: $.ChangeProgressDetails: missing (expected {'ChangeId': <handle>, 'ConfigChangeStatus': 'Completed', 'InitiatedBy': 'CUSTOMER', 'LastUpdatedTime': <epoch>, 'Message': None, 'StartTime': <epoch>}, got None).
Cause 2: $.UpgradeName: expected 'Pre-Upgrade Check from OpenSearch_2.17 to OpenSearch_2.19', got 'Upgrade eligibility check from OpenSearch_2.17 to OpenSearch_2.19'.
Cause 3: $.UpgradeHistories[0].StepsList[0].Issues: type_mismatch (expected None, got []); .ProgressPercent expected 0.0, got 100.0; .UpgradeName as cause 2.
Cause 4: expected ChangeProgressStages [{'Name': 'Validation', 'Description': 'Validation Succeeded.', 'Status': 'COMPLETED'}, {'Name': 'Applying endpoint related changes', 'Description': 'Successfully applied endpoint related changes.', 'Status': 'COMPLETED'}]; actual four stages 'Validating' / 'Creating a new environment' / 'Copying data' / 'Switching over', with TotalNumberOfStages diverging.
Cause 5: $.ChangeProgressDetails: missing (expected the same structure, got None).

## Steps to Reproduce
1. UpgradeDomain with PerformCheckOnly on a domain and inspect ChangeProgressDetails (domain-upgrade-eligibility-check-history#task#4; also opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#7).
2. GetUpgradeStatus for that domain and read UpgradeName (domain-upgrade-eligibility-check-history#task#5).
3. GetUpgradeHistory and read StepsList[0].Issues / .ProgressPercent and UpgradeName (#task#6).
4. UpdateDomainConfig with a DomainEndpointOptions TLS policy change, then DescribeDomainChangeProgress and read ChangeProgressStages / TotalNumberOfStages (opensearch-domain-tls-policy-change-and-upgrade-eligibility#task#4).
