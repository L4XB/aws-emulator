Issue-Source: trace-sweep-divergence
Issue-Trace: audit-related-resources-finding-id-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: audit-related-resources-finding-id-length-edge iot-audit-related-resources-finding-id-charset iot-cancel-job-reason-code-length-bound iot-confirm-topic-rule-destination-token-length-edge iot-create-thing-name-and-type-name-length-edge iot-delete-job-id-length-edge iot-delete-job-id-pattern-edge iot-describe-job-template-id-length-edge iot-describe-job-template-id-pattern-edge iot-describe-managed-job-template-name-length-edge iot-describe-managed-job-template-version-pattern-edge iot-get-command-execution-id-and-target-length-edges iot-list-things-attribute-filter-charset iot-mitigation-action-name-length-bound iot-mitigation-action-name-pattern-bound
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|ListRelatedResourcesForAuditFinding|4xx->4xx|$.message
Issue-Key: iot|CancelJob|4xx->4xx|$.message
Issue-Key: iot|ConfirmTopicRuleDestination|4xx->4xx|$.message
Issue-Key: iot|CreateThing|4xx->4xx|$.message
Issue-Key: iot|DeleteJob|4xx->4xx|$.message
Issue-Key: iot|DescribeJobTemplate|4xx->4xx|$.message
Issue-Key: iot|DescribeManagedJobTemplate|4xx->4xx|$.message
Issue-Key: iot|GetCommandExecution|4xx->4xx|$.message
Issue-Key: iot|ListThings|4xx->4xx|$.message
Issue-Key: iot|CreateMitigationAction|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: d20d75a97716a8fdab75f33e5fa7bb1db3da4582

# iot validation messages drop the offending value for string input members

> _Note: this issue was identified against the code base at commit `d20d75a97716a8fdab75f33e5fa7bb1db3da4582`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateThing

## Description
TEN distinct net-new causes, all in the iot input-validation message path, all found by replaying the wire corpus (trace set simparity-wire-aws-v1) against the emulator built from this checkout. In every one of them the HTTP status (400) and the error CODE are already correct and only the message text is wrong: AWS's constraint-violation sentence quotes the submitted value, the emulator's does not. An error message is a requirement, not a cosmetic: client regexes and operator surfaces key on its fixed text, and callers recover the rejected value out of it. ALL TEN must be closed before this issue is submitted.

Shared shape of the defect. For a @length or @pattern violation on a STRING member, AWS's message template is the fixed text "1 validation error detected: Value '", then the value the request submitted, then "' at '", the member name, "' failed to satisfy constraint: Member must have length less than or equal to ", the modeled maximum (or "' failed to satisfy constraint: Member must satisfy regular expression pattern: " and the modeled pattern). The ONLY variable part is the submitted value; the member name, the limit and the pattern come from the model and are fixed for that member. The emulator renders "Value at '<member>'" — the "Value '<submitted value>' " clause is dropped entirely. The service identity used throughout is Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

Open issue 20261210T012159Z-iot-client-error-responses-diverge-from-aws-emulator.md records this same formatter defect for GetPercentiles, DeleteJobTemplate and ListManagedJobTemplates and carries their replay keys; it does NOT cover any of the ten operations below, and the replay reports every cluster here as unowned, so they are filed with their own fixture/step bindings. Note the deliberate inversion recorded in the sibling bundle 'iot Commands package and enum validation messages use the wrong template': for INTEGER @range and ENUM members AWS omits the value, so the fix must be member-kind aware rather than always quoting.

=== Cause 1 of 10: ListRelatedResourcesForAuditFinding findingId length message omits the value ===
AWS: Smithy ListRelatedResourcesForAuditFinding input findingId @length max 128; refusal HTTP 400. Message: "1 validation error detected: Value '<submitted findingId>' at 'findingId' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: 400 with "1 validation error detected: Value at 'findingId' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: a caller sweeping many audit findings cannot tell which finding id was refused.
Fix: the findingId validation in the ListRelatedResourcesForAuditFinding handler's input validation (shared constraint-report formatter).
Traces: audit-related-resources-finding-id-length-edge#task#1 (representative; cluster also covers iot-audit-related-resources-finding-id-charset#task#1).

=== Cause 2 of 10: CancelJob reasonCode length message omits the value ===
AWS: Smithy CancelJob input reasonCode @length max 128; refusal HTTP 400 with the same template, member name 'reasonCode', limit 128.
Emulator: "1 validation error detected: Value at 'reasonCode' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: the operator-supplied cancellation reason that was refused is not identifiable from the error.
Fix: CancelJob input validation / the shared formatter.
Traces: iot-cancel-job-reason-code-length-bound#task#3.

=== Cause 3 of 10: ConfirmTopicRuleDestination confirmationToken length message omits the value ===
AWS: Smithy ConfirmTopicRuleDestination input confirmationToken with a modeled @length maximum; refusal HTTP 400 quoting the submitted token in the same template.
Emulator: drops the "Value '<token>' " clause.
Why: the confirmation handshake is driven by an opaque token; a refusal that does not echo it cannot be correlated to the destination being confirmed.
Fix: ConfirmTopicRuleDestination input validation / the shared formatter.
Traces: iot-confirm-topic-rule-destination-token-length-edge#task#2.

=== Cause 4 of 10: CreateThing thingName length message omits the value ===
AWS: Smithy CreateThing input thingName (httpLabel) @length max 128; refusal HTTP 400 quoting the submitted thingName.
Emulator: "1 validation error detected: Value at 'thingName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: bulk provisioning loops that create many things cannot attribute the refusal to a thing.
Fix: CreateThing input validation / the shared formatter.
Traces: iot-create-thing-name-and-type-name-length-edge#task#1 (cluster also covers #task#4, the thingTypeName member of the same request).

=== Cause 5 of 10: DeleteJob jobId length message omits the value ===
AWS: Smithy DeleteJob input jobId (httpLabel) @length max 64, pattern ^[a-zA-Z0-9_-]+$; refusal HTTP 400 quoting the submitted jobId.
Emulator: "1 validation error detected: Value at 'jobId' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: same as Cause 4, for job teardown.
Fix: DeleteJob input validation / the shared formatter.
Traces: iot-delete-job-id-length-edge#task#1 (cluster also covers iot-delete-job-id-pattern-edge#task#1).

=== Cause 6 of 10: DescribeJobTemplate jobTemplateId length message omits the value ===
AWS: Smithy DescribeJobTemplate input jobTemplateId @length max 64; refusal HTTP 400 quoting the submitted id.
Emulator: "1 validation error detected: Value at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: as above. Listed separately from the already-filed DeleteJobTemplate cause because this operation reaches validation through its own handler.
Fix: DescribeJobTemplate input validation / the shared formatter.
Traces: iot-describe-job-template-id-length-edge#task#3 (cluster also covers iot-describe-job-template-id-pattern-edge#task#2).

=== Cause 7 of 10: DescribeManagedJobTemplate templateName length message omits the value ===
AWS: Smithy DescribeManagedJobTemplate input templateName (httpLabel) @length min 1 max 64; refusal HTTP 400 quoting the submitted templateName.
Emulator: "1 validation error detected: Value at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: as above.
Fix: DescribeManagedJobTemplate input validation / the shared formatter.
Traces: iot-describe-managed-job-template-name-length-edge#task#2 (cluster also covers iot-describe-managed-job-template-version-pattern-edge#task#2).

=== Cause 8 of 10: GetCommandExecution executionId length message omits the value ===
AWS: Smithy GetCommandExecution input executionId (httpLabel) @length min 1 max 64, pattern ^[a-zA-Z0-9_-]+$; refusal HTTP 400 quoting the submitted executionId.
Emulator: "1 validation error detected: Value at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64".
Why: command executions are polled in bulk; the refused execution id must be recoverable from the error.
Fix: GetCommandExecution input validation / the shared formatter.
Traces: iot-get-command-execution-id-and-target-length-edges#task#2.

=== Cause 9 of 10: ListThings attributeName pattern message omits the value ===
AWS: Smithy ListThings input attributeName with a modeled @pattern; refusal HTTP 400 with "1 validation error detected: Value '<submitted attributeName>' at 'attributeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.,@/:#-]+". Here the emulator already prints the pattern clause correctly — only the value clause is missing.
Emulator: "1 validation error detected: Value at 'attributeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.,@/:#-]+".
Why: a filter built from user input is refused with no indication of which character sequence was rejected.
Fix: the @pattern arm of the shared constraint-report formatter must emit the value clause too, not only the @length arm.
Traces: iot-list-things-attribute-filter-charset#task#2 (cluster also covers #task#3).

=== Cause 10 of 10: CreateMitigationAction actionName length message omits the value ===
AWS: Smithy CreateMitigationAction input actionName (httpLabel) @length max 128; refusal HTTP 400 quoting the submitted actionName.
Emulator: "1 validation error detected: Value at 'actionName' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: as above.
Fix: CreateMitigationAction input validation / the shared formatter.
Traces: iot-mitigation-action-name-length-bound#task#3 (cluster also covers iot-mitigation-action-name-pattern-bound#task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures replayed, 1558 steps, 146 mismatched, 44 divergence clusters, score 90.6%. The ten clusters below are all verdict=mismatch, stub_path empty, owned_by empty. In every quoted pair the long identifier is THIS recording's submitted value (a variable part of the template); the member name, the limit and the pattern are the fixed text.

Cause 1 — audit-related-resources-finding-id-length-edge#task#1, ListRelatedResourcesForAuditFinding, expected 400 / actual 400, key $.message:
  expected "1 validation error detected: Value 'edgefindffff...f' at 'findingId' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value at 'findingId' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 2 — iot-cancel-job-reason-code-length-bound#task#3, CancelJob, 400 vs 400:
  expected "1 validation error detected: Value 'SITE_RECALL_SITE_RECALL_...' at 'reasonCode' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value at 'reasonCode' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 3 — iot-confirm-topic-rule-destination-token-length-edge#task#2, ConfirmTopicRuleDestination, 400 vs 400:
  expected "1 validation error detected: Value 'aaaa...a' at 'confirmationToken' failed to satisfy constraint: Member must have length less than or equal to <modeled max>"
  got      the same sentence with the "Value '<token>' " clause absent

Cause 4 — iot-create-thing-name-and-type-name-length-edge#task#1, CreateThing, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-edge-78a2b529aaa...b' at 'thingName' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value at 'thingName' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 5 — iot-delete-job-id-length-edge#task#1, DeleteJob, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-deljob-ad4f58d8e177f00c2e02dd2f89387b956c3da36' at 'jobId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'jobId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 6 — iot-describe-job-template-id-length-edge#task#3, DescribeJobTemplate, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-jtlen-5423ce8fc357e2aeb0043a11cc985737414a8cda' at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 7 — iot-describe-managed-job-template-name-length-edge#task#2, DescribeManagedJobTemplate, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-mjtlen-b18c364987e0d862bb9f76d7cce51acd23c6cea' at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 8 — iot-get-command-execution-id-and-target-length-edges#task#2, GetCommandExecution, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-680f0e40b295c45989c2c86795e58842292094510b1a05' at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'executionId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 9 — iot-list-things-attribute-filter-charset#task#2, ListThings, 400 vs 400:
  expected "1 validation error detected: Value 'zone$site' at 'attributeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.,@/:#-]+"
  got      "1 validation error detected: Value at 'attributeName' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_.,@/:#-]+"

Cause 10 — iot-mitigation-action-name-length-bound#task#3, CreateMitigationAction, 400 vs 400:
  expected "1 validation error detected: Value 'sim2real-probe-iot-mitigation-action-name-at-length-limit-xxxxxx...y' at 'actionName' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value at 'actionName' failed to satisfy constraint: Member must have length less than or equal to 128"

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm. In each case the response status is 400 and the error code is already correct — compare only the message text.

Cause 1: iot.list_related_resources_for_audit_finding(findingId=<a 129+ character id>) -> 400; message omits "Value '<id>' ".
Cause 2: create a job, then iot.cancel_job(jobId=<job>, reasonCode=<a 129+ character code>) -> 400; message omits "Value '<code>' ".
Cause 3: iot.confirm_topic_rule_destination(confirmationToken=<a token past the modeled maximum>) -> 400; message omits the token.
Cause 4: iot.create_thing(thingName=<a 129+ character name>) -> 400; message omits "Value '<name>' ". Repeat with a thingTypeName past 128 for the second cluster member.
Cause 5: iot.delete_job(jobId=<a 65+ character id>) -> 400. Also iot.delete_job(jobId=<an id violating ^[a-zA-Z0-9_-]+$>).
Cause 6: iot.describe_job_template(jobTemplateId=<a 65+ character id>) -> 400.
Cause 7: iot.describe_managed_job_template(templateName=<a 65+ character name>) -> 400.
Cause 8: iot.get_command_execution(executionId=<a 65+ character id>, targetArn=<any thing arn>) -> 400.
Cause 9: iot.list_things(attributeName='zone$site', attributeValue=<any>) -> 400; message omits "Value 'zone$site' ".
Cause 10: iot.create_mitigation_action(actionName=<a 129+ character name>, roleArn=<any>, actionParams=<any>) -> 400.
