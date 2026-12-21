Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values ram__ssm.share-missing-a-declared-template-value-rejected
Issue-Key: ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values|run#14|AssertionError|assert declared == [("stage", "STRING"), ("teams", "STRING_LIST")], (
Issue-Key: ram__ssm.share-missing-a-declared-template-value-rejected|_refusal#12|AssertionError|raise AssertionError(f"the request was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing com.amazonaws.ssm#AmazonSSM
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ram__ssm: 2 net-new divergences — CreatePermission drops permissionTemplateParameters, and CreateResourceShare accepts a share missing a declared template value

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePermission

## Description
Cause 1 of 2: a customer managed permission's template parameters are not stored.
AWS: recorded behavior only. CreatePermission with permissionTemplateParameters (e.g. stage: STRING and teams: STRING_LIST) makes GetPermission report those declarations under permissionTemplateParameters with their names and types, while the stored policy keeps its @{placeholder} condition unresolved; supplying values renders the placeholders (a STRING_LIST with two values renders a list, a single value renders a string) without changing the stored template.
Emulator: GetPermission reports no template parameters at all — the declarations are lost on create — so nothing downstream can render or validate them.
Why: parameterized managed permissions are unusable: a consumer cannot discover which values a permission requires, and the rendering path the feature exists for cannot be exercised.
Fix: the CreatePermission handler and permission state (persist permissionTemplateParameters and return them from GetPermission).
Traces: ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values.

Cause 2 of 2: CreateResourceShare accepts permissionTemplateParameters that omit a declared parameter.
AWS: recorded behavior only. A share that supplies only some of the permission's declared template parameters (here 'unit' but not 'tier') is refused HTTP 400 InvalidParameterException with message "The specified managed permission template parameter names do not match for <permissionArn>" — fixed text plus the permission ARN from the request — and no share is created; supplying every declared value creates the share.
Emulator: the create succeeds and returns a resourceShareArn, leaving a live share whose permission has an unrendered placeholder.
Why: a share is created whose permission policy still contains @{tier}, granting access on a condition that can never match (or matching more broadly than intended), and the caller is never told a required value was missing.
Fix: the CreateResourceShare handler's cross-check of permissionTemplateParameters against the permission's declared parameters.
Traces: ram__ssm.share-missing-a-declared-template-value-rejected.

## Evidence
Cause 1 — AssertionError: GetPermission declares template parameters [], expected stage and teams (i.e. [('stage','STRING'), ('teams','STRING_LIST')]).
Cause 2 — AssertionError: the request was expected to be refused but succeeded: 'arn:aws:ram:us-west-2:000000000000:resource-share/<uuid>'; expected ('InvalidParameterException', 'The specified managed permission template parameter names do not match for <permissionArn>').

## Steps to Reproduce
1. ram.create_permission(resourceType='ssm:Parameter', policyTemplate=<policy with @{stage}/@{teams} conditions>, permissionTemplateParameters=[{'name':'stage','type':'STRING'},{'name':'teams','type':'STRING_LIST'}]) then ram.get_permission and read permissionTemplateParameters.
2. ram.create_resource_share(resourceArns=[<ssm parameter arn>], permissionArns=[<perm arn>], permissionTemplateParameters=[{'permissionArn':<perm>,'permissionTemplateParameters':[{'name':'unit','values':['billing']}]}]) for a permission declaring both unit and tier. Re-run both checks in trace_ids.
