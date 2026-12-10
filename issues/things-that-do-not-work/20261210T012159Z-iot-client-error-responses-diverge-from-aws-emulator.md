Issue-Source: trace-sweep-divergence
Issue-Trace: iot-fleet-index-percentiles-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-fleet-index-percentiles-refusals percentiles-unknown-index-rejected iot-job-template-delete-id-validation iot-managed-job-template-list-filter-refusals iot-register-certificate-without-ca-status-refusals iot-describe-audit-suppression-invalid-identifier iot-update-audit-suppression-conflicting-expiry iot-continuous-job-associate-added-thing-group iot-describe-audit-mitigation-task-id-bounds
Issue-Shape-Id: com.amazonaws.iot#AWSIotService
Issue-Key: iot|GetPercentiles|4xx->4xx|$.message
Issue-Key: iot|DeleteJobTemplate|4xx->4xx|$.message
Issue-Key: iot|ListManagedJobTemplates|4xx->4xx|$.message
Issue-Key: iot|RegisterCertificateWithoutCA|4xx->4xx|$.message
Issue-Key: iot|DescribeAuditSuppression|4xx->4xx|$.message
Issue-Key: iot|AssociateTargetsWithJob|4xx->4xx|$.message
Issue-Key: iot|DescribeAuditMitigationActionsTask|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.iot#AWSIotService
Issue-Trace-Services: com.amazonaws.iot#AWSIotService
Issue-Commit: 377ebcb95de471a947adc8e28736f6da6d1c3e07

# iot client-error responses diverge from AWS: emulator-authored messages, a validation template that drops the offending value, and an XML-namespaced x-amzn-errortype

> _Note: this issue was identified against the code base at commit `377ebcb95de471a947adc8e28736f6da6d1c3e07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPercentiles (bundle also covers DeleteJobTemplate, ListManagedJobTemplates, RegisterCertificateWithoutCA, DescribeAuditSuppression, AssociateTargetsWithJob, DescribeAuditMitigationActionsTask)

## Description
NINE distinct root causes in the iot client-error path, all found by replaying the wire corpus against the emulator. Every one of them is a case where the HTTP status and the error CODE are already right and the emulator's own wording, or its error-type header, is wrong. An error message and an x-amzn-errortype header are requirements, not cosmetics: SDK error typing keys on the header, and operator surfaces and client regexes key on the message's fixed text. All nine must be closed before this issue is submitted.

Service identity used throughout (Smithy, services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json): AWSIotService, apiVersion 2015-05-28, protocol restJson1, sigv4Name iot.

=== Cause 1 of 9: GetPercentiles range-validation message omits the submitted value, indexes a list member, and reports only the violated half of @range ===
AWS: Smithy GetPercentiles (POST /indices/percentiles) input percents -> PercentList whose member Percent is a double with @range min 0, max 100; refusal is HTTP 400. Recorded behavior: AWS reports the LIST as the offending value at the LIST's member path, and enumerates BOTH bounds of the constraint. Message template: fixed text "1 validation error detected: Value '", then the submitted percents list rendered as a bracketed list, then "' at 'percents' failed to satisfy constraint: Member must satisfy constraint: [Member must have value less than or equal to 100, Member must have value greater than or equal to 0]". The only variable part is the submitted list; the member path 'percents' and both bound clauses are fixed text.
Emulator: returns 400 with "1 validation error detected: Value at 'percents.1.member' failed to satisfy constraint: Member must have value less than or equal to 100" — the offending value is dropped entirely, the path is an element path ('percents.1.member') rather than the member name, and only the breached upper bound is listed instead of the constraint's full bracketed pair.
Why: a client that logs or surfaces the refusal cannot tell WHICH percentile value was rejected, and a client matching AWS's documented sentence (or parsing the value out of it) sees a non-match and treats a well-classified 400 as an unknown failure.
Fix: the percents validation in the GetPercentiles handler's input validation must render AWS's template — quote the submitted list, report it at 'percents', and emit the whole constraint set for an @range member rather than only the breached bound.
Traces: iot-fleet-index-percentiles-refusals#task#1 (representative), plus iot-fleet-index-percentiles-refusals#task#2 and percentiles-unknown-index-rejected#task#1 in the same cluster.

=== Cause 2 of 9: DeleteJobTemplate length-validation message omits the offending value ===
AWS: Smithy DeleteJobTemplate input jobTemplateId with @length min 1 max 64; refusal is HTTP 400. Recorded message template: fixed text "1 validation error detected: Value '", then the submitted jobTemplateId, then "' at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64". Variable part: the submitted id (and the member name/limit, which come from the model).
Emulator: "1 validation error detected: Value at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64" — the "Value '<submitted id>' " clause is missing.
Why: the request that was refused is not identifiable from the error; batch callers that submit several ids cannot attribute the refusal, and clients asserting AWS's sentence break.
Fix: the shared constraint-report formatter used by this crate's input validation must always emit the "Value '<submitted value>' at '<member>'" prefix for @length violations, not just "Value at '<member>'".
Traces: iot-job-template-delete-id-validation#task#1 (cluster also covers #task#2).

=== Cause 3 of 9: ListManagedJobTemplates length-validation message omits the offending value ===
AWS: Smithy ListManagedJobTemplates input templateName @length max 64; refusal HTTP 400 with the same template as Cause 2 — "1 validation error detected: Value '<submitted templateName>' at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64".
Emulator: "1 validation error detected: Value at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64" — value clause dropped.
Why: same as Cause 2. It is listed separately because this operation's validation is reached through its own handler, so fixing one does not necessarily fix the other unless the shared formatter is corrected.
Fix: same shared constraint-report formatter / this operation's input validation.
Traces: iot-managed-job-template-list-filter-refusals#task#2.

=== Cause 4 of 9: RegisterCertificateWithoutCA enum-validation message quotes a value AWS omits and publishes a short enum value set ===
AWS: Smithy RegisterCertificateWithoutCA (POST /certificate/register-no-ca) input status -> CertificateStatus; refusal HTTP 400. The on-disk model lists CertificateStatus as [ACTIVE, INACTIVE, REVOKED, PENDING_TRANSFER, REGISTER_INACTIVE, PENDING_ACTIVATION], while the recording shows the live service advertising a seventh member and a specific ORDER: recorded message is the fixed sentence "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [TRANSITION_TO_TRUST_CHAIN, ACTIVE, REGISTER_INACTIVE, INACTIVE, PENDING_TRANSFER, PENDING_ACTIVATION, REVOKED]". Note the inversion relative to Causes 2/3: for an ENUM violation AWS does NOT quote the rejected value, and the value set it prints is fixed text taken from the service's enum, not from the request.
Emulator: "1 validation error detected: Value 'SUSPENDED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [ACTIVE, REGISTER_INACTIVE, INACTIVE, PENDING_TRANSFER, PENDING_ACTIVATION, REVOKED]" — it quotes the rejected value where AWS omits it, and its value set lacks TRANSITION_TO_TRUST_CHAIN and is in a different order.
Why: the advertised value set is how a client discovers what it may send, so a short list makes TRANSITION_TO_TRUST_CHAIN look unsupported; and the extra quoted value makes the sentence a non-match for any client asserting AWS's wording. (Sibling open issue 20261209T082312Z-iotwireless-validationexception-enum-messages-list-truncated-value-sets.md records the same class of defect in iotwireless and does not cover this iot operation.)
Fix: the enum-constraint arm of this crate's validation-message builder must omit the offending value and print the service's full CertificateStatus value set in AWS's order; the accepted-value check itself must accept TRANSITION_TO_TRUST_CHAIN.
Traces: iot-register-certificate-without-ca-status-refusals#task#5.

=== Cause 5 of 9: RegisterCertificateWithoutCA CertificateStateException message describes an update, not a registration ===
AWS: Smithy RegisterCertificateWithoutCA models CertificateStateException with httpError 406. Recorded behavior: registering with a status the operation will not accept answers HTTP 406 / CertificateStateException with the message "Not allowed to register certificate with <status> status" — fixed text "Not allowed to register certificate with " and " status", with the request's status value as the only variable part.
Emulator: answers 406 / CertificateStateException (correct) with "Not allowed to update to <status> status using RegisterCertificateWithoutCA call" — the wording of a status-UPDATE refusal, with a different fixed text and an operation name spliced in that AWS does not include.
Why: the refusal mis-describes the rejected action (register, not update), so operator-facing surfaces and any client matching AWS's sentence mis-handle a correctly classified 406.
Fix: the status guard in the RegisterCertificateWithoutCA handler must raise CertificateStateException with the register-path sentence instead of reusing the UpdateCertificate status-transition message helper.
Traces: iot-register-certificate-without-ca-status-refusals#task#3 (cluster also covers #task#4, a second rejected status value).

=== Cause 6 of 9: DescribeAuditSuppression invalid-check-name refusal is emulator-authored and leaks the submitted name ===
AWS: Smithy DescribeAuditSuppression (POST /audit/suppressions/describe) input checkName -> AuditCheckName required; errors include InvalidRequestException 400. Recorded behavior: an unrecognised audit check name is refused with HTTP 400 and the FIXED sentence "Request contains an invalid Audit Check Name." — there are no variable parts; AWS deliberately does not echo the name.
Emulator: 400 with "Invalid audit check name: DEVICE_CERTIFICATE_UNKNOWN_CHECK" — entirely different fixed text, plus the submitted check name appended.
Why: clients that branch on AWS's sentence do not recognise the refusal; the divergence is the whole message, not a value inside it.
Fix: the audit-check-name validation shared by the audit-suppression family must emit AWS's fixed sentence.
Traces: iot-describe-audit-suppression-invalid-identifier#task#2 (cluster also covers #task#3 and #task#4).

=== Cause 7 of 9: DescribeAuditSuppression not-found message names only the check name and drops the resourceIdentifier half of the suppression's identity ===
AWS: Smithy DescribeAuditSuppression requires BOTH checkName and resourceIdentifier, so a suppression is identified by that pair; ResourceNotFoundException is modeled at httpError 404. Recorded behavior: the message is "Audit Suppression with CheckName=<checkName> and ResourceIdentifier=<resourceIdentifier as compact JSON> does not exist" — fixed text "Audit Suppression with CheckName=", " and ResourceIdentifier=", " does not exist"; variable parts are the request's checkName and its resourceIdentifier object rendered as compact JSON (in the recording a deviceCertificateId member, whose value comes from the request, never from a particular run).
Emulator: answers 404 / ResourceNotFoundException (correct) with "Resource checkName=<checkName> was not found" — generic single-key wording with the resourceIdentifier never mentioned.
Why: every missing suppression under one audit check produces the same sentence, so a caller managing one suppression per noncompliant certificate cannot attribute the failure to a resource. Open behavioral issue 20261207T080932Z-iot-resourcenotfoundexception-for-a-missing-audit-suppression-is.md describes this same wording defect but carries NO wire replay key (the replay reports this cluster as unowned), so this cause is filed here with the fixture/step binding that reproduces it.
Fix: the family's not-found message builder (today given only the check name) must take the whole suppression key — checkName plus resourceIdentifier — and render AWS's sentence with the resourceIdentifier as compact JSON; every call site in the audit-suppression family must pass the full key. Status and code already match and must not change.
Traces: iot-describe-audit-suppression-invalid-identifier#task#1 (cluster also covers iot-update-audit-suppression-conflicting-expiry#teardown#7, i.e. UpdateAuditSuppression shares the same helper).

=== Cause 8 of 9: AssociateTargetsWithJob thing-group not-found message is reworded and leaks the internal account-prefixed key ===
AWS: Smithy AssociateTargetsWithJob models ResourceNotFoundException at httpError 404. Recorded behavior: a target thing group that does not exist is refused with HTTP 404 and the message "Thing Group <thingGroupName> cannot be found." — fixed text "Thing Group " and " cannot be found.", with the thing-group NAME from the request as the only variable part.
Emulator: 404 / ResourceNotFoundException (correct) with "ThingGroup <accountId>:<thingGroupName> not found." — different fixed text, the resource type spelled without the space, and the emulator's internal storage key (account id, colon, name) printed where AWS prints only the requested name.
Why: the message exposes an internal key format that is not part of the API, and a client that matches or parses AWS's sentence to recover the group name extracts the wrong token. The account id in the recording is an environment value, not a requirement — the requirement is that no account prefix appears at all.
Fix: the thing-group lookup failure in the AssociateTargetsWithJob handler must build its message from the request's thing-group name using AWS's sentence, rather than formatting the state map's composite key.
Traces: iot-continuous-job-associate-added-thing-group#task#6.

=== Cause 9 of 9: the x-amzn-errortype header carries an XML namespace suffix on a restJson1 service ===
AWS: Smithy service_info reports protocols [restJson1] for AWSIotService, and DescribeAuditMitigationActionsTask models InvalidRequestException at httpError 400. Under restJson1 the x-amzn-errortype header value is the error SHAPE NAME — here "InvalidRequestException" — with no XML namespace attached; the recording asserts the header's shape and the emulator's value fails it.
Emulator: answers 400 with the correct body but sets x-amzn-errortype to "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/", i.e. the shape name plus a colon and the awsQuery/restXml-style namespace URI. The namespace URI is fixed emulator text, not a per-run value.
Why: x-amzn-errortype is the primary error-typing channel for restJson1 clients. Any client, proxy or assertion that compares the header to the shape name, or that logs it, sees a value no AWS endpoint produces; this affects every modeled error of this service, not only this operation, because the header is written by the shared error serializer.
Fix: the restJson1 error serializer for this crate must emit only the error shape name in x-amzn-errortype and never append the service's xmlNamespace URI.
Traces: iot-describe-audit-mitigation-task-id-bounds#task#2 (cluster also covers #task#3).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (196 fixtures, 1299 steps, 94 mismatched). Nine unowned mismatch clusters, none stub-blocked:

Cause 1 — fixture iot-fleet-index-percentiles-refusals step task#1, GetPercentiles, expected 400 / actual 400:
  $.message expected "1 validation error detected: Value '[100.5]' at 'percents' failed to satisfy constraint: Member must satisfy constraint: [Member must have value less than or equal to 100, Member must have value greater than or equal to 0]"
  got        "1 validation error detected: Value at 'percents.1.member' failed to satisfy constraint: Member must have value less than or equal to 100"
  (the '[100.5]' literal is this recording's submitted list, i.e. a variable part; the bracketed two-bound constraint clause and the 'percents' path are the fixed text.)

Cause 2 — iot-job-template-delete-id-validation#task#1, DeleteJobTemplate, 400 vs 400:
  expected "1 validation error detected: Value '<jobTemplateId>' at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'jobTemplateId' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 3 — iot-managed-job-template-list-filter-refusals#task#2, ListManagedJobTemplates, 400 vs 400:
  expected "1 validation error detected: Value '<templateName>' at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64"
  got      "1 validation error detected: Value at 'templateName' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 4 — iot-register-certificate-without-ca-status-refusals#task#5, RegisterCertificateWithoutCA, 400 vs 400:
  expected "1 validation error detected: Value at 'status' failed to satisfy constraint: Member must satisfy enum value set: [TRANSITION_TO_TRUST_CHAIN, ACTIVE, REGISTER_INACTIVE, INACTIVE, PENDING_TRANSFER, PENDING_ACTIVATION, REVOKED]"
  got      "1 validation error detected: Value 'SUSPENDED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [ACTIVE, REGISTER_INACTIVE, INACTIVE, PENDING_TRANSFER, PENDING_ACTIVATION, REVOKED]"
  ('SUSPENDED' is this recording's submitted status; the requirement is that no value is quoted and that the printed set is the full seven-member one.)

Cause 5 — iot-register-certificate-without-ca-status-refusals#task#3, RegisterCertificateWithoutCA, 406 vs 406:
  expected "Not allowed to register certificate with PENDING_TRANSFER status"
  got      "Not allowed to update to PENDING_TRANSFER status using RegisterCertificateWithoutCA call"

Cause 6 — iot-describe-audit-suppression-invalid-identifier#task#2, DescribeAuditSuppression, 400 vs 400:
  expected "Request contains an invalid Audit Check Name."
  got      "Invalid audit check name: DEVICE_CERTIFICATE_UNKNOWN_CHECK"

Cause 7 — iot-describe-audit-suppression-invalid-identifier#task#1, DescribeAuditSuppression, 404 vs 404:
  expected "Audit Suppression with CheckName=DEVICE_CERTIFICATE_SHARED_CHECK and ResourceIdentifier={\"deviceCertificateId\":\"<certId>\"} does not exist"
  got      "Resource checkName=DEVICE_CERTIFICATE_SHARED_CHECK was not found"

Cause 8 — iot-continuous-job-associate-added-thing-group#task#6, AssociateTargetsWithJob, 404 vs 404:
  expected "Thing Group <thingGroupName> cannot be found."
  got      "ThingGroup 000000000000:<thingGroupName> not found."

Cause 9 — iot-describe-audit-mitigation-task-id-bounds#task#2, DescribeAuditMitigationActionsTask, 400 vs 400:
  $headers.x-amzn-errortype expected the restJson1 shape-name form; got "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/" (shape_mismatch).

## Steps to Reproduce
All steps are against the emulator's data listener with any sigv4 credentials; replay the named fixture/step to confirm.

Cause 1: iot.get_percentiles(indexName='AWS_Things', queryString='*', aggregationField=<numeric field>, percents=[100.5]) -> 400; compare Message to AWS's template (value quoted at 'percents', both @range bounds listed).
Cause 2: iot.delete_job_template(jobTemplateId=<a 65+ character id>) -> 400; Message omits "Value '<id>' ".
Cause 3: iot.list_managed_job_templates(templateName=<a 65+ character name>) -> 400; Message omits "Value '<name>' ".
Cause 4: iot.register_certificate_without_ca(certificatePem=<any PEM>, status='SUSPENDED') -> 400; Message quotes 'SUSPENDED' and lists only six enum values. Then retry with status='TRANSITION_TO_TRUST_CHAIN' -> must be accepted, not refused.
Cause 5: iot.register_certificate_without_ca(certificatePem=<fresh PEM>, status='PENDING_TRANSFER') -> 406 CertificateStateException; Message is the update-path sentence.
Cause 6: iot.describe_audit_suppression(checkName='DEVICE_CERTIFICATE_UNKNOWN_CHECK', resourceIdentifier={'deviceCertificateId': <64-hex>}) -> 400; Message is "Invalid audit check name: ..." instead of "Request contains an invalid Audit Check Name.".
Cause 7: iot.describe_audit_suppression(checkName='DEVICE_CERTIFICATE_SHARED_CHECK', resourceIdentifier={'deviceCertificateId': <64-hex with no suppression>}) -> 404; Message names only the check name. Repeat with update_audit_suppression for the same pair.
Cause 8: create a continuous job, then iot.associate_targets_with_job(jobId=<job>, targets=['arn:aws:iot:<region>:<account>:thinggroup/<nonexistent>']) -> 404; Message prints '<account>:<name>'.
Cause 9: iot.describe_audit_mitigation_actions_task(taskId=<a task id violating the member's length bound>) -> 400; inspect the response's x-amzn-errortype header and observe the ':http://iot.amazonaws.com/doc/2015-10-02/' suffix.
