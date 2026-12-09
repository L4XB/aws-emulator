Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: es.autotune-maintenance-schedules-limit-101-rejected-100-stored
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es.autotune-maintenance-schedules-limit-101-rejected-100-stored|run#10|AssertionError|assert message == _OVER_MESSAGE, f"101 schedules refusal message was {message!r}"
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644

# es ValidationException message omits the rendered offending value on the AutoTuneOptions.MaintenanceSchedules list-length refusal (1 cause)

> _Note: this issue was identified against the code base at commit `19b91fa0864f0e69d26d5ff03b73a3c9c2f3d644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateElasticsearchDomain

## Description
One net-new divergence on the elasticsearchservice (es) request-validation path. The emulator does answer, and with the right status and error code, but the ValidationException message it renders drops the "Value '<rendered value>'" clause head that AWS puts at the front of every constraint-violation sentence. ONE cause must be closed before this issue is fixed.

Cause 1 of 1: CreateElasticsearchDomain — the list-length ValidationException message omits the rendered offending value for AutoTuneOptions.MaintenanceSchedules.

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): CreateElasticsearchDomain.AutoTuneOptions targets AutoTuneOptionsInput, whose MaintenanceSchedules member targets AutoTuneMaintenanceScheduleList with @length {min: 0, max: 100}; the operation models ValidationException (httpError 400). Over-long input is refused 400 ValidationException with AWS's constraint template. Its FIXED text is: "<n> validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Its VARIABLE parts come from the request and the model: the error count (1 here), the rendered offending value (the submitted list, rendered in brackets — the check masks this run's timestamps as '<list>' because each schedule carries run-specific StartAt values), the member path built from the request's own shape path ('autoTuneOptions.maintenanceSchedules'), and the bound taken from the @length trait (100). No single run's timestamps, domain name or list rendering is part of the requirement — only the template and the slots.

Emulator: answers status 400 with code ValidationException (both correct) but $.message is "1 validation error detected: Value at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100" — the "Value '<rendered value>'" clause head is collapsed to a bare "Value", so the rejected value is dropped entirely from the sentence.

Why: a client, SDK error renderer, CLI or log-scraping test that parses AWS's constraint message to recover WHICH value was rejected finds no value in the sentence; the refusal no longer identifies the offending input, and any assertion on AWS's documented message text fails even though status and error code match.

Fix: the es shared request-validation message builder — the constraint-violation clause formatter used by the length/range/enum checks — must render the offending value into the clause head for collection members, not only the member path. This is the same formatter defect already described for other es operations in the open issue 20261209T192748Z-es-refusal-responses-carry-the-wrong-status-error.md (its Cause 1 and Cause 2, on DescribeInboundCrossClusterSearchConnections.Filters[].Values and DescribePackages.Filters[].Value, both @length MIN violations). That issue does NOT carry this check or the CreateElasticsearchDomain/AutoTuneOptions path, and its replay keys are wire fixtures for other operations, so this list-MAXIMUM clause head on the create path is net-new work: whoever fixes the formatter must make the fix cover the max-length clause and the AutoTuneOptions path too, and re-replay this check.

Traces: behavioral check es.autotune-maintenance-schedules-limit-101-rejected-100-stored.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 10/11 passed, 1 mismatch, all in service es.

[mismatch] es.autotune-maintenance-schedules-limit-101-rejected-100-stored
  CreateElasticsearchDomain with AutoTuneOptions={DesiredState: DISABLED, MaintenanceSchedules: <101 one-hour windows>}
  status: 400 (expected 400) — OK
  Error.Code: ValidationException (expected ValidationException) — OK
  expected Error.Message (run-specific list rendering masked to '<list>'):
    "1 validation error detected: Value '<list>' at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100"
  actual Error.Message:
    "1 validation error detected: Value at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100"
  assertion: check_es_autotune_maintenance_schedules_limit_101_rejected_100_stored.py:107
    AssertionError: 101 schedules refusal message was "1 validation error detected: Value at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100"

Fixed vs variable text in the expected message: fixed — "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to "; variable — the rendered rejected list value (from the request), the member path 'autoTuneOptions.maintenanceSchedules' (from the request's shape path), and the bound 100 (from the @length trait).

Model evidence: AutoTuneOptionsInput.MaintenanceSchedules -> AutoTuneMaintenanceScheduleList, @length {min 0, max 100}; CreateElasticsearchDomain models ValidationException (400).

The remainder of the check passed, confirming only the message text diverges: the refusal was a ValidationException, the same create with exactly 100 schedules succeeded, the config stored all 100 windows with their requested days and one-hour durations, and DescribeElasticsearchDomain for the refused name answered ResourceNotFoundException "Domain not found: <DomainName>".

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Call es CreateElasticsearchDomain with ElasticsearchVersion 7.10, a t3.small.elasticsearch single-node ElasticsearchClusterConfig, a gp3 EBSOptions, and AutoTuneOptions={"DesiredState": "DISABLED", "MaintenanceSchedules": [101 entries, each {"StartAt": <a distinct future instant>, "Duration": {"Value": 1, "Unit": "HOURS"}}]}.
3. Observe the refusal: status 400 and Error.Code ValidationException are correct, but Error.Message reads "1 validation error detected: Value at 'autoTuneOptions.maintenanceSchedules' failed to satisfy constraint: Member must have length less than or equal to 100" — AWS's sentence instead begins "1 validation error detected: Value '<the submitted list rendered in brackets>' at 'autoTuneOptions.maintenanceSchedules' ...".
4. Re-replay behavioral check es.autotune-maintenance-schedules-limit-101-rejected-100-stored to confirm the fix; the check masks the run-specific timestamps inside the rendered list, so only the presence and shape of the "Value '<...>'" clause head is asserted.
