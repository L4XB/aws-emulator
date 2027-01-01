Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: es.autotune-maintenance-schedules-limit-101-rejected-100-stored
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es.autotune-maintenance-schedules-limit-101-rejected-100-stored|_wait_settled#15|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 9dfcef9805ce4f9b99c3c554f627206041260671

# es: a freshly created domain is never reported settled (Processing=false) on the read a client gets after CreateElasticsearchDomain, so the Auto-Tune 100-schedule storage leg is unreachable

> _Note: this issue was identified against the code base at commit `9dfcef9805ce4f9b99c3c554f627206041260671`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeElasticsearchDomain

## Description
Cause 1 of 1: a domain created by CreateElasticsearchDomain is not reported settled on the DescribeElasticsearchDomain read that immediately follows the create, so a client that polls for the settled conjunction (Created=true AND Processing=false) before touching the domain's configuration never gets past that wait, and everything downstream of it — here the verification that the domain config stores all 100 accepted Auto-Tune maintenance schedules — is never reached. Failing check: es.autotune-maintenance-schedules-limit-101-rejected-100-stored.

AWS: Smithy (com.amazonaws.elasticsearchservice): DescribeElasticsearchDomain -> DomainStatus (ElasticsearchDomainStatus). `Created` (Boolean) is documented "The domain creation status. True if the creation of an Elasticsearch domain is complete. False if domain creation is still in progress." and `Processing` (Boolean) "The status of the Elasticsearch domain configuration. True if Amazon Elasticsearch Service is processing configuration changes. False if the configuration is active."; `DomainProcessingStatus` (enum DomainProcessingStatusType) carries the same progression. AWS drives the creation to completion with no further client-driven call, and from then on every DescribeElasticsearchDomain read reports Created=true, Processing=false and DomainProcessingStatus=Active — which is the conjunction the documented poll-until-settled loop waits on, and which the recorded check polls before reading DescribeElasticsearchDomainConfig. Smithy also states the bound this check's first leg exercises: AutoTuneOptionsInput.MaintenanceSchedules / AutoTuneMaintenanceScheduleList @length(min 0, max 100); that leg PASSES (the 101-schedule create is refused 400 ValidationException with "1 validation error detected: Value '<list>' at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100", whose fixed text is the sentence and whose only variable part is the echoed list value, and the 100-schedule create is accepted with the echoed DomainName and the ARN arn:aws:es:<region>:<account>:domain/<name>).

Emulator: DescribeElasticsearchDomain answers 200 but reports Processing=true (with Created=true) on the read that follows the create, and the es surface offers NO read at which the domain is settled inside the window a bounded client wait gets here: the check's single DescribeElasticsearchDomain poll observes "Processing=True Created=True" and the wait is abandoned. The settled state is gated purely on an emulator-chosen wall-clock span — services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/state.rs:201-210 (`PROVISIONING_SPAN`, 500 ms, documented as "The emulator CHOOSES this span ... deliberately non-zero, so a client that polls immediately after a create or an update still observes DomainStatus.Processing == true"), consumed by `Domain::processing` / `Domain::provisioned` / `Domain::processing_status` (state.rs:866-935) and projected into DomainStatus at state.rs:969 — so the create's own answer and the read straight after it are always "still processing" regardless of what the store already holds, and the only thing that can make the read settle is more wall clock than the replay window allows.

Why: a client that follows the documented create-then-poll-then-use workflow cannot tell a finished domain from one still being created on any read it is able to make here, so it never proceeds to use the domain it already owns. The whole Auto-Tune configuration surface behind that gate goes unverified: whether DescribeElasticsearchDomainConfig reports AutoTuneOptions.Options.DesiredState=DISABLED, whether all 100 requested one-hour windows are stored with their requested StartAt days and Duration {Value:1, Unit:HOURS}, and whether the refused 101-schedule create left no readable domain (DescribeElasticsearchDomain must answer 400/ResourceNotFoundException "Domain not found: <domainName>", fixed text "Domain not found: " plus the requested domain name).

Fix: the domain creation state machine behind CreateElasticsearchDomain and the DescribeElasticsearchDomain handler's DomainStatus projection in the es crate — the created domain must become observably settled (Created=true, Processing=false, DomainProcessingStatus=Active, a published Endpoint) on a read a client can actually reach after the create, rather than only after an emulator-chosen wall-clock span that no bounded poll in this suite survives.

Traces: es.autotune-maintenance-schedules-limit-101-rejected-100-stored. Code: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/src/state.rs:201-210, :819-821, :866-935, :969.

## Evidence
Suite: simparity-behavioral-aws-v1, service heading `### es` — 10/11 passed, 1 failed; the failing check is not marked ALREADY FILED and not marked OWNED by any open issue.

[mismatch] es.autotune-maintenance-schedules-limit-101-rejected-100-stored
  File "check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py", line 116, in run -> _wait_settled(ctx, es, ok_name)
  File "...", line 81, in _wait_settled -> raise AssertionError(
  AssertionError: domain still processing after -60s: Processing=True Created=True

Expected (AWS): DescribeElasticsearchDomain(DomainName=<the accepted 100-schedule domain>) eventually reports DomainStatus.Processing=false with DomainStatus.Created=true, after which DescribeElasticsearchDomainConfig reports AutoTuneOptions.Options.DesiredState="DISABLED" and 100 stored MaintenanceSchedules whose StartAt days and Duration {Value:1, Unit:HOURS} match the request.
Actual (emulator): the one DescribeElasticsearchDomain read the check's wait admits reports Processing=True with Created=True, and the settled reading is only reachable after the emulator's own 500 ms PROVISIONING_SPAN has elapsed — i.e. never on the read the client gets here. No status, error code or message diverges on this leg; the divergence is the reported state of the domain.

Localisation inside the same check (so the refusal legs are NOT what fails): the assertion raises at line 116, i.e. after the 101-schedule create was correctly refused 400 ValidationException with the "...Member must have length less than or equal to 100" message, and after the 100-schedule create was accepted and echoed the requested DomainName and an ARN of the form arn:aws:es:<region>:<account>:domain/<name>.

Note on the "-60s" in the message: that figure is the check's own remaining-time arithmetic (min(1700, time_left-120)) under the replay window, not a value the emulator served; its effect is that the client gets exactly ONE DescribeElasticsearchDomain read after the create. The requirement at stake is that such a read report the settled domain, not any literal budget, domain name, ARN, timestamp or port from this run.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the behavioral suite `simparity-behavioral-aws-v1` and read the `### es` section.
3. Run es.autotune-maintenance-schedules-limit-101-rejected-100-stored: CreateElasticsearchDomain(DomainName=<name>, ElasticsearchVersion="7.10", ElasticsearchClusterConfig={InstanceType: t3.small.elasticsearch, InstanceCount: 1}, EBSOptions={EBSEnabled: true, VolumeType: gp3, VolumeSize: 10}, AutoTuneOptions={DesiredState: DISABLED, MaintenanceSchedules: <101 one-hour windows>}) — correctly refused 400 ValidationException.
4. Re-issue the same create with exactly 100 schedules — accepted, DomainName and ARN echoed.
5. Immediately call DescribeElasticsearchDomain(DomainName=<the accepted name>): DomainStatus reports Processing=true (Created=true). A client that polls for Created=true AND Processing=false gets no settled read on the one poll a bounded wait allows, so the check aborts with "domain still processing".
6. The legs after the wait are therefore never exercised: DescribeElasticsearchDomainConfig -> DomainConfig.AutoTuneOptions.Options (DesiredState "DISABLED" and 100 stored schedules matching the requested days/durations), and DescribeElasticsearchDomain on the REFUSED 101-schedule name (must be 400 ResourceNotFoundException, message "Domain not found: <domainName>").
7. The check re-replays green only when a created es domain is observably settled — Created=true, Processing=false, DomainProcessingStatus="Active", with its Endpoint published — on the read a client makes after the create, and the stored Auto-Tune options then read back as requested.
