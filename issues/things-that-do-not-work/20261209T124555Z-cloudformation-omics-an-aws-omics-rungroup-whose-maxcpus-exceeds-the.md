Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__omics.deploy-run-group-max-cpus-over-limit-rolls-back
Issue-Key: cloudformation__omics.deploy-run-group-max-cpus-over-limit-rolls-back|run#21|AssertionError|assert rows == want_rows, f"validation rows {rows!r}, expected {want_rows!r}"
Issue-Commit: 874b032cdb8ed60c425a1e1c16720db642269156

# An AWS::Omics::RunGroup whose MaxCpus exceeds the schema maximum produces no PROPERTY_VALIDATION row

> _Note: this issue was identified against the code base at commit `874b032cdb8ed60c425a1e1c16720db642269156`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Cause 1 of 1: CloudFormation does not range-check AWS::Omics::RunGroup's MaxCpus, so the stack reports no property-validation failure.
AWS: MaxCpus on AWS::Omics::RunGroup has a schema maximum of 100000. A template that sets it higher produces a property-validation failure before provisioning: a validation row whose ResourceIdentifier is the logical id, Type `PROPERTY_VALIDATION`, Status `FAILED`, EvaluationResult `FAIL`, reason `#/MaxCpus: <value> is not less or equal to 100000` and PropertyPath `/Resources/<LogicalId>/Properties/MaxCpus`, and the stack rolls back. The fixed text is `#/MaxCpus: ` + the submitted value + ` is not less or equal to 100000`; the logical id and property path come from the request's template.
Emulator: the validation rows are empty (`[]`) — no PROPERTY_VALIDATION failure is recorded at all.
Why: a client that reads the stack's validation rows (or relies on the pre-provision schema check) to catch an out-of-range value before anything is created gets a clean result for an invalid template; the limit is enforced only, if at all, deep inside provisioning, so the early, cheap failure AWS gives is lost.
Fix: the AWS::Omics::RunGroup resource schema's numeric range constraints and the CloudFormation pre-provision property validator that emits PROPERTY_VALIDATION rows. The open issue 20261109T113556Z-cloudformation-omics-createstack-refuses-every-aws-omics-resource.md owns the unregistered AWS::Omics::* types and does not cover this validation row.
Traces: cloudformation__omics.deploy-run-group-max-cpus-over-limit-rolls-back.

## Evidence
`AssertionError: validation rows [], expected [('CpuCappedGroup', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '#/MaxCpus: 100001 is not less or equal to 100000', '/Resources/CpuCappedGroup/Properties/MaxCpus')]`.

## Steps to Reproduce
1. Replay cloudformation__omics.deploy-run-group-max-cpus-over-limit-rolls-back.
2. CreateStack (or CreateChangeSet) with an AWS::Omics::RunGroup whose MaxCpus is 100001.
3. Read the stack's property-validation rows; observe none instead of the PROPERTY_VALIDATION/FAILED row naming /Resources/<LogicalId>/Properties/MaxCpus.
