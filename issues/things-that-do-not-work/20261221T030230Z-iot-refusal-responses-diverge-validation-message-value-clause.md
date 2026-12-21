Issue-Source: trace-sweep-divergence
Issue-Trace: iot-certificate-provider-length-edges
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-certificate-provider-length-edges iot-reject-certificate-transfer-reason-length-bound iot-reject-certificate-transfer-refusals iot-list-command-executions-namespace-and-status-enum-edges iot-describe-audit-mitigation-task-id-bounds
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|CreateCertificateProvider|4xx->4xx|$.message
Issue-Key: iot|RejectCertificateTransfer|4xx->4xx|$.message
Issue-Key: iot|ListCommandExecutions|4xx->4xx|$.message
Issue-Key: iot|DescribeAuditMitigationActionsTask|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 076909bfdacadd83505446ae299614ee6cad67b7

# iot refusal responses diverge: validation-message value clause and x-amzn-errortype header

> _Note: this issue was identified against the code base at commit `076909bfdacadd83505446ae299614ee6cad67b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateProvider

## Description
FOUR distinct net-new causes in the iot client-error response path, found by replaying the wire corpus (simparity-wire-aws-v1) against the emulator built from this checkout. In all four the HTTP status (400) and the error class are already correct; what diverges is the refusal's SERIALIZED CONTENT — three times the validation message's value clause (twice quoted where AWS redacts it, once redacted where AWS quotes it) and once the x-amzn-errortype header's value. An HTTP status, an error code and an error message are requirements: client regexes, SDK error dispatch and operator surfaces key on their fixed text. ALL FOUR must be closed before this issue is submitted. Service identity: Smithy services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json, AWSIotService, protocol restJson1.

Related open issues cover NONE of the four: 20261217T153115Z-iot-commands-package-and-enum-validation-messages-use.md records the same value-clause formatter for TEN OTHER operations (CreateCommand, DeleteCommand, GetCommand, DeletePackageVersion, ListCommands, UpdateCommand, UpdateThingType, UpdateAuditSuppression, ListAttachedPolicies, UpdateDomainConfiguration), and 20261217T153115Z-iot-refusals-diverge-invalid-input-accepted-wrong-status.md records status/error-class faults. The replay reports all four clusters below with empty stub_path and empty owned_by.

=== Cause 1 of 4: CreateCertificateProvider quotes the submitted certificateProviderName where AWS redacts it ===
AWS: Smithy CreateCertificateProvider input certificateProviderName (httpLabel, required) -> CertificateProviderName @length min 1 max 128, @pattern ^[\w=,@-]+$; the operation models InvalidRequestException at httpError 400. Recorded behavior: the refusal body message is a WHOLLY FIXED sentence with no variable part — "1 validation error detected: Value at 'certificateProviderName' failed to satisfy constraint: Member must have length less than or equal to 128". The counted prefix, the literal "Value at '", the member name and the limit are all fixed text taken from the model; AWS prints NO value clause for this member.
Emulator: status 400 and the error class are right, but the message is "1 validation error detected: Value '<the submitted certificateProviderName>' at 'certificateProviderName' failed to satisfy constraint: Member must have length less than or equal to 128" — the formatter inserts a "Value '<submitted value>' " clause where AWS emits "Value at". (The long probe name in the recording is that run's submitted value, not part of the requirement.)
Why: a client asserting AWS's wording for an over-long provider name never matches, and a surface that logs the message leaks the whole rejected label where AWS deliberately redacts it.
Fix: the CreateCertificateProvider handler's input validation / the value-clause arm of the shared constraint-message formatter — the value clause must be omitted for this member.
Traces: iot-certificate-provider-length-edges#task#1 (cluster also covers iot-certificate-provider-length-edges#task#3).

=== Cause 2 of 4: RejectCertificateTransfer quotes the submitted rejectReason where AWS redacts it ===
AWS: Smithy RejectCertificateTransfer input rejectReason -> Message @length min 0 max 128, @pattern ^[\s\S]*$; the operation models InvalidRequestException at httpError 400. Recorded behavior: the message is the fully fixed sentence "1 validation error detected: Value at 'rejectReason' failed to satisfy constraint: Member must have length less than or equal to 128" — again no value clause.
Emulator: 400 with the right class but "1 validation error detected: Value '<the submitted rejectReason, as sent>' at 'rejectReason' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: as Cause 1 — and here the echoed value is free-text operator prose, so the divergence also widens what the error response discloses.
Fix: RejectCertificateTransfer input validation / the same value-clause arm. Filed as its own cause because this operation reaches validation through its own handler and a per-member decision.
Traces: iot-reject-certificate-transfer-reason-length-bound#task#2 (cluster also covers iot-reject-certificate-transfer-refusals#task#2).

=== Cause 3 of 4: ListCommandExecutions DROPS the rejected status value where AWS quotes it (inverse direction) ===
AWS: Smithy ListCommandExecutions input status -> CommandExecutionStatus, an enum whose values are [CREATED, IN_PROGRESS, SUCCEEDED, FAILED, REJECTED, TIMED_OUT]; the operation models ValidationException at httpError 400. Recorded behavior: "1 validation error detected: Value '<the submitted status>' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, TIMED_OUT, IN_PROGRESS, CREATED, FAILED, REJECTED]" — the prefix, member name and the service's value-set rendering (in that order) are fixed text; the quoted status is the variable part taken from the request ('CANCELED' in this recording).
Emulator: "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, TIMED_OUT, IN_PROGRESS, CREATED, FAILED, REJECTED]" — the value set is already correct; the "Value '<submitted status>' " clause is missing.
Why: the rejected enum member is not recoverable from the error, so a caller filtering executions cannot tell which of its inputs was refused.
Fix: the enum arm of the validation-message builder for ListCommandExecutions. NOTE the direction: this is the INVERSE of UpdateDomainConfiguration (cause 10 of 20261217T153115Z-iot-commands-package-and-enum-validation-messages-use.md), where AWS redacts the enum value. The value clause is therefore per-operation and must be taken from the recording, not globalised either way — a fix that always redacts enum values breaks this cause, and one that always quotes breaks that one.
Traces: iot-list-command-executions-namespace-and-status-enum-edges#task#4.

=== Cause 4 of 4: the refusal's x-amzn-errortype header carries a namespace URI appended to the error code ===
AWS: Smithy DescribeAuditMitigationActionsTask (GET /audit/mitigationactions/tasks/{taskId}) input taskId @length min 1 max 128, @pattern ^[a-zA-Z0-9_-]+$; refusal 400 InvalidRequestException. restJson1 identifies the modeled error by the x-amzn-errortype header, and the recorded refusal's header is the BARE exception name for that shape (recorded behavior: the fixture asserts the header's shape, i.e. an error-code token, not a per-run value, and the emulator's value is not of that shape).
Emulator: sends x-amzn-errortype: 'InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/' — the error code with a ':<namespace URI>' suffix glued on. Hypothesis: the error serializer builds the header from a legacy Coral/AWS-Query style error identifier (the same shape visible in other iot refusal bodies as __type 'AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/') instead of the restJson1 error shape name.
Why: the error-type header is how a client maps a 400 onto the modeled exception; a value that is not the bare error code makes strict clients fall back to a generic error and lose the InvalidRequestException branch, and anything matching the header exactly never matches.
Fix: the restJson1 error serializer for iot (the component that populates x-amzn-errortype) — emit the error shape's name only, with no namespace or URI suffix.
Traces: iot-describe-audit-mitigation-task-id-bounds#task#2 (cluster also covers iot-describe-audit-mitigation-task-id-bounds#task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 252 fixtures, 1558 steps, 1454 passed, 104 mismatched, 26 clusters, score 93.3%. All four clusters below are verdict=mismatch with empty stub_path and empty owned_by. Long probe names/reasons and the 'CANCELED' status are each recording's submitted values (variable parts); prefixes, member names, limits and enum sets are fixed text.

Cause 1 - iot-certificate-provider-length-edges#task#1, CreateCertificateProvider, expected 400 / actual 400, key $.message (cluster affected_count 2):
  expected "1 validation error detected: Value at 'certificateProviderName' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value 'sim2real-probe-iot-cpl-3999278a768a61bc3nnnn...nnn' at 'certificateProviderName' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 2 - iot-reject-certificate-transfer-reason-length-bound#task#2, RejectCertificateTransfer, 400 vs 400, key $.message (cluster affected_count 2):
  expected "1 validation error detected: Value at 'rejectReason' failed to satisfy constraint: Member must have length less than or equal to 128"
  got      "1 validation error detected: Value 'transfer refused by the receiving fleet owner; transfer refused by the receiving fleet owner; transfer refused by the receiving f' at 'rejectReason' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 3 - iot-list-command-executions-namespace-and-status-enum-edges#task#4, ListCommandExecutions, 400 vs 400, key $.message (INVERSE direction):
  expected "1 validation error detected: Value 'CANCELED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, TIMED_OUT, IN_PROGRESS, CREATED, FAILED, REJECTED]"
  got      "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [SUCCEEDED, TIMED_OUT, IN_PROGRESS, CREATED, FAILED, REJECTED]"

Cause 4 - iot-describe-audit-mitigation-task-id-bounds#task#2, DescribeAuditMitigationActionsTask, 400 vs 400, key $headers.x-amzn-errortype (cluster affected_count 2):
  shape_mismatch: expected '<shaped-not-asserted>' (an error-code token), got 'InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/'

## Steps to Reproduce
All against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm. The status and error class are already correct in every case - compare only the message text / the header value.

Cause 1: iot.create_certificate_provider(certificateProviderName=<a 129+ character name>, lambdaFunctionArn=<any>, accountDefaultForOperations=['CreateCertificateFromCsr']) -> 400; observe the "Value '<name>' at 'certificateProviderName'" clause where AWS prints "Value at 'certificateProviderName'". Replay iot-certificate-provider-length-edges#task#1.
Cause 2: iot.reject_certificate_transfer(certificateId=<any 64-hex id>, rejectReason=<a 129+ character reason>) -> 400; observe the quoted reason. Replay iot-reject-certificate-transfer-reason-length-bound#task#2.
Cause 3: iot.list_command_executions(namespace='AWS-IoT', status='CANCELED') -> 400; observe the MISSING "Value 'CANCELED' " clause. Replay iot-list-command-executions-namespace-and-status-enum-edges#task#4.
Cause 4: iot.describe_audit_mitigation_actions_task(taskId=<a 129+ character or pattern-violating task id>) -> 400; inspect the response headers and observe x-amzn-errortype carrying ':http://iot.amazonaws.com/doc/2015-10-02/' after the error code. Replay iot-describe-audit-mitigation-task-id-bounds#task#2.
