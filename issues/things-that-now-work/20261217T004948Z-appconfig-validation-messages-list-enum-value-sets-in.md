Issue-Source: trace-sweep-divergence
Issue-Trace: appconfig-delete-environment-protection-check-enum-edge
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfig-delete-environment-protection-check-enum-edge appconfig-delete-profile-deletion-protection-check-enum appconfig-delete-profile-deletion-protection-check-outside-enum-refused appconfig-deployment-strategy-growth-and-replication-enum-edges appconfig-experiment-definitions-list-status-enum-edge appconfig-experiment-runs-list-status-enum-edge appconfig-update-deployment-strategy-growth-type-enum
Issue-Shape-Id: com.amazonaws.appconfig#AmazonAppConfig
Issue-Key: appconfig|DeleteEnvironment|4xx->4xx|$.Message
Issue-Key: appconfig|DeleteConfigurationProfile|4xx->4xx|$.Message
Issue-Key: appconfig|CreateDeploymentStrategy|4xx->4xx|$.Message
Issue-Key: appconfig|ListExperimentDefinitions|4xx->4xx|$.Message
Issue-Key: appconfig|ListExperimentRuns|4xx->4xx|$.Message
Issue-Key: appconfig|UpdateDeploymentStrategy|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig
Issue-Commit: f95d25387c5d03292e6ac86f816213a36ca71235

# AppConfig validation messages list enum value sets in model order

> _Note: this issue was identified against the code base at commit `f95d25387c5d03292e6ac86f816213a36ca71235`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteEnvironment

## Description
Six net-new root causes, one per enum-typed member whose out-of-set value is refused. In every one the HTTP status (400) and the error code (BadRequestException) agree with AWS; what diverges is the enum value list inside the ValidationException-style Message. AWS renders the accepted set in a fixed, service-side order that is NOT the Smithy declaration order and is not alphabetical; the emulator renders it in the model's declaration order (which for these members is also alphabetical). The message's fixed text is "<n> validation error detected: Value '<supplied>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]"; the variable parts are the supplied value and the member name (taken from the request), and the bracketed list is fixed per member.

Cause 1 of 6: DeleteEnvironment DeletionProtectionCheck.
AWS: Smithy appconfig#DeletionProtectionCheck declares ACCOUNT_DEFAULT, APPLY, BYPASS; DeleteEnvironment errors {BadRequestException 400, ResourceNotFoundException 404}. The recording refuses an out-of-set value with Message "1 validation error detected: Value 'SKIP' at 'deletionProtectionCheck' failed to satisfy constraint: Member must satisfy enum value set: [BYPASS, APPLY, ACCOUNT_DEFAULT]".
Emulator: same status and code, but the set reads [ACCOUNT_DEFAULT, APPLY, BYPASS].
Why: a client (or a test) that parses or compares the refusal text sees a message AWS never emits; the human reading the error is told the valid values in a different order than AWS documents, and any golden-text assertion fails.
Fix: the per-enum value-set ordering used by the enum validator's message formatter for DeletionProtectionCheck (not the enum definition itself — the accepted values are correct).
Traces: appconfig-delete-environment-protection-check-enum-edge#task#3.

Cause 2 of 6: DeleteConfigurationProfile DeletionProtectionCheck.
AWS: same enum and same fixed ordering as Cause 1 — "... at 'deletionProtectionCheck' failed to satisfy constraint: Member must satisfy enum value set: [BYPASS, APPLY, ACCOUNT_DEFAULT]".
Emulator: [ACCOUNT_DEFAULT, APPLY, BYPASS].
Why: as Cause 1, on the configuration-profile delete path.
Fix: same formatter, reached from DeleteConfigurationProfile's validation.
Traces: appconfig-delete-profile-deletion-protection-check-enum#task#3 (cluster also covers appconfig-delete-profile-deletion-protection-check-outside-enum-refused task#3 and task#4).

Cause 3 of 6: CreateDeploymentStrategy GrowthType.
AWS: Smithy appconfig#GrowthType declares LINEAR, EXPONENTIAL; the recording renders the set as [EXPONENTIAL, LINEAR] — "1 validation error detected: Value '<supplied>' at 'growthType' failed to satisfy constraint: Member must satisfy enum value set: [EXPONENTIAL, LINEAR]".
Emulator: [LINEAR, EXPONENTIAL].
Why: as Cause 1, on strategy creation.
Fix: the GrowthType value-set ordering in the enum validator's message formatter.
Traces: appconfig-deployment-strategy-growth-and-replication-enum-edges#task#1 (cluster also covers task#2 of the same fixture).

Cause 4 of 6: UpdateDeploymentStrategy GrowthType.
AWS: as Cause 3, set rendered [EXPONENTIAL, LINEAR].
Emulator: [LINEAR, EXPONENTIAL].
Why: as Cause 1, on strategy update.
Fix: same formatter, reached from UpdateDeploymentStrategy's validation.
Traces: appconfig-update-deployment-strategy-growth-type-enum#task#2.

Cause 5 of 6: ListExperimentDefinitions Status.
AWS: Smithy appconfig#ExperimentDefinitionStatus declares ACTIVE, IDLE, ARCHIVED; the recording renders the set as [ARCHIVED, ACTIVE, IDLE] — note this is neither declaration order nor its reverse, confirming AWS uses a fixed per-member ordering that must be reproduced literally.
Emulator: [ACTIVE, IDLE, ARCHIVED].
Why: as Cause 1, on the experiment-definition list filter.
Fix: the ExperimentDefinitionStatus value-set ordering in the enum validator's message formatter.
Traces: appconfig-experiment-definitions-list-status-enum-edge#task#1 (cluster also covers task#2).

Cause 6 of 6: ListExperimentRuns Status.
AWS: Smithy appconfig#ExperimentRunStatus declares RUNNING, DONE; the recording renders [DONE, RUNNING].
Emulator: [RUNNING, DONE].
Why: as Cause 1, on the experiment-run list filter.
Fix: the ExperimentRunStatus value-set ordering in the enum validator's message formatter.
Traces: appconfig-experiment-runs-list-status-enum-edge#task#1 (cluster also covers task#2).

## Evidence
All six: expected_status 400 == actual_status 400; the only diverging key is $.Message.
Cause 1: expected "1 validation error detected: Value 'SKIP' at 'deletionProtectionCheck' failed to satisfy constraint: Member must satisfy enum value set: [BYPASS, APPLY, ACCOUNT_DEFAULT]"; got "... enum value set: [ACCOUNT_DEFAULT, APPLY, BYPASS]".
Cause 2: identical expected/actual pair on DeleteConfigurationProfile.
Cause 3: expected "... Value 'QUADRATIC' at 'growthType' ... enum value set: [EXPONENTIAL, LINEAR]"; got "... [LINEAR, EXPONENTIAL]".
Cause 4: expected "... Value 'STEPWISE' at 'growthType' ... enum value set: [EXPONENTIAL, LINEAR]"; got "... [LINEAR, EXPONENTIAL]".
Cause 5: expected "... Value 'PAUSED' at 'status' ... enum value set: [ARCHIVED, ACTIVE, IDLE]"; got "... [ACTIVE, IDLE, ARCHIVED]".
Cause 6: expected "... Value 'STOPPED' at 'status' ... enum value set: [DONE, RUNNING]"; got "... [RUNNING, DONE]".
Smithy (services/service-com-amazonaws-appconfig-amazonappconfig): DeletionProtectionCheck = [ACCOUNT_DEFAULT, APPLY, BYPASS]; GrowthType = [LINEAR, EXPONENTIAL]; ExperimentDefinitionStatus = [ACTIVE, IDLE, ARCHIVED]; ExperimentRunStatus = [RUNNING, DONE].

## Steps to Reproduce
1. DeleteEnvironment with DeletionProtectionCheck=SKIP -> compare Message's bracketed set against [BYPASS, APPLY, ACCOUNT_DEFAULT] (Cause 1).
2. DeleteConfigurationProfile with DeletionProtectionCheck=SKIP (Cause 2).
3. CreateDeploymentStrategy with GrowthType=QUADRATIC (Cause 3); UpdateDeploymentStrategy with GrowthType=STEPWISE (Cause 4).
4. ListExperimentDefinitions with Status=PAUSED (Cause 5); ListExperimentRuns with Status=STOPPED (Cause 6).
5. Replay the fixtures named under Traces.
