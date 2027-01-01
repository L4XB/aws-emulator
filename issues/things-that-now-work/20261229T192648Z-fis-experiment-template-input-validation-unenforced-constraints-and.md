Issue-Source: trace-sweep-divergence
Issue-Trace: fis-create-experiment-template-action-description-length-bound
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fis-create-experiment-template-action-description-length-bound fis-create-experiment-template-report-pre-experiment-duration-pattern fis-create-template-action-name-whitespace-refused fis-create-template-report-bucket-name-length-bounds fis-create-template-target-resource-type-unregistered-refused fis-create-template-action-id-whitespace-refused fis-update-template-refuses-invalid-name-and-bucket fis-create-experiment-template-report-dashboard-identifier-length-bound fis-create-experiment-template-stop-condition-value-length-bound
Issue-Shape-Id: com.amazonaws.fis#FaultInjectionSimulator
Issue-Key: fis|CreateExperimentTemplate|4xx->4xx|$.message
Issue-Key: fis|CreateExperimentTemplate|4xx->4xx|$.__type
Issue-Key: fis|CreateExperimentTemplate|4xx->4xx|status
Issue-Key: fis|UpdateExperimentTemplate|4xx->4xx|$.message
Issue-Key: fis|CreateExperimentTemplate|4xx->2xx|$.__type
Issue-Key: fis|CreateExperimentTemplate|4xx->2xx|$.message
Issue-Key: fis|CreateExperimentTemplate|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.fis#FaultInjectionSimulator
Issue-Trace-Services: com.amazonaws.fis#FaultInjectionSimulator
Issue-Commit: f6e8c24038d83ed7be619495bd09c2cd2e40e5d2

# fis experiment-template input validation: unenforced constraints and wrong refusal class/wording

> _Note: this issue was identified against the code base at commit `f6e8c24038d83ed7be619495bd09c2cd2e40e5d2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateExperimentTemplate

## Description
Four distinct causes in the FIS experiment-template write path. All four are about how the emulator decides and words a refusal: three refusals come back with the wrong body (and in one case the wrong HTTP status and error type), and one whole class of constraint is not checked at all, so the request is accepted with 200. A fixer must close ALL FOUR before submitting.

Cause 1 of 4 — CreateExperimentTemplate length-constraint refusals carry emulator-authored text instead of AWS's per-field sentence.
AWS: Smithy model com.amazonaws.fis#CreateExperimentTemplate, member `description` -> ExperimentTemplateDescription @length(min 0, max 512); error ValidationException, httpError 400. The recorded AWS response is 400 with `__type` ValidationException and a message naming the offending element and the bound, e.g. for an action description: `Description for action "<actionName>" cannot be more than <max> characters.` Fixed text: `Description for action "`, `" cannot be more than `, ` characters.`; variable parts: the action name taken from the request's `actions` map key and the modeled maximum (512). The same cluster covers the other recorded CreateExperimentTemplate 400 bodies whose message is likewise emulator-authored (report pre-experiment-duration pattern, action-name whitespace, report S3 bucket-name length bounds, unregistered target resourceType).
Emulator: answers 400 with the right status but the message `Maximum length exceeded: description` — a generic, AWS-unlike sentence that names neither the containing element nor the limit, and does not use AWS's wording for any of the clustered refusals.
Why: a client that matches or surfaces the service's validation sentence (console text, log scrapers, tests asserting the documented message) sees text AWS never emits, and the message does not identify WHICH action/target/output the violation is in, so the caller cannot locate the offending element in a multi-action template.
Fix: the CreateExperimentTemplate request-validation layer of the fis service crate — the per-member constraint checks must emit FIS's element-scoped sentences rather than a generic Smithy-style "Maximum length exceeded: <member>".
Traces: fis-create-experiment-template-action-description-length-bound#task#4 (representative); also fis-create-experiment-template-report-pre-experiment-duration-pattern#task#6, fis-create-template-action-name-whitespace-refused#task#2, fis-create-template-report-bucket-name-length-bounds#task#3, fis-create-template-report-bucket-name-length-bounds#task#4, fis-create-template-target-resource-type-unregistered-refused#task#2.

Cause 2 of 4 — an unresolvable actionId is refused as a 400 constraint violation instead of 404 ResourceNotFoundException.
AWS: Smithy: CreateExperimentTemplate errors include ResourceNotFoundException (httpError 404) and ValidationException (httpError 400); the action id lives in actions.<name>.actionId. The recording shows AWS resolving the action id against its action catalog and answering 404 with `__type` ResourceNotFoundException and message `Invalid actionId in action '<actionName>'.` Fixed text: `Invalid actionId in action '` and `'.`; variable part: the action map key from the request. AWS reaches that catalog lookup even when the supplied id contains whitespace, i.e. the not-found verdict takes precedence over the member's pattern check.
Emulator: answers 400 with `__type` ValidationException and `1 validation error detected: Value '<value>' at 'actions.<name>.member.actionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\S]+$` — wrong status, wrong error type, and a Smithy-generated constraint report in place of the service sentence (its member path `actions.<name>.member.actionId` is also not a path AWS emits).
Why: the error type is the client's branch point. SDK callers catching ResourceNotFoundException to mean "this action id does not exist in the FIS action catalog" instead receive ValidationException/400, so retry-and-report logic takes the wrong arm and the caller is told its syntax is wrong rather than that the action does not exist.
Fix: the CreateExperimentTemplate handler's action-resolution step — resolve every actions[*].actionId against the action catalog and raise ResourceNotFoundException with the FIS sentence, ordering that lookup ahead of the generic pattern validation.
Traces: fis-create-template-action-id-whitespace-refused#task#2.

Cause 3 of 4 — UpdateExperimentTemplate name-format refusal uses emulator prose instead of AWS's name-format sentence.
AWS: Smithy: UpdateExperimentTemplate errors ValidationException (httpError 400); the request's actions map keys are the names being validated. The recording shows 400 with the message `The name "<name>" is not in valid format, only alphanumeric characters, hyphen, and underscore are allowed, and it must start with a letter.` Fixed text: everything outside the quotes; variable part: the rejected name, copied from the request. The rule itself — alphanumerics, hyphen and underscore only, must start with a letter — is the requirement.
Emulator: answers 400 but with `actions: an action name carries no whitespace; this request carries "stop step".` — emulator-authored prose that states a narrower rule (whitespace only) and does not match AWS's sentence. The same cluster covers the second refusal in that fixture (the invalid report S3 bucket name), which is worded by the emulator the same way.
Why: the message is the only place the caller learns the allowed character class; a client shown "carries no whitespace" will retry with another illegal name (e.g. `stop.step`) and be refused again, and any assertion on AWS's documented sentence fails.
Fix: the UpdateExperimentTemplate validation layer — share the name-format and report-output validators with CreateExperimentTemplate and emit FIS's sentences.
Traces: fis-update-template-refuses-invalid-name-and-bucket#task#3, fis-update-template-refuses-invalid-name-and-bucket#task#4.

Cause 4 of 4 — several CreateExperimentTemplate constraints are not enforced at all: the request is accepted with 200 where AWS refuses 400.
AWS: Smithy: ExperimentTemplateReportConfigurationCloudWatchDashboard.dashboardIdentifier -> ReportConfigurationCloudWatchDashboardIdentifier @length(min 0, max 512) @pattern ^[\S]+$, documented as "The Amazon Resource Name (ARN) of the CloudWatch dashboard to include in the experiment report"; error ValidationException (httpError 400). The recording shows AWS refusing an unusable dashboard identifier with 400, `__type` ValidationException and the fixed message `The dashboardIdentifier parameter value for the experimentReportConfiguration is invalid. Specify a valid Amazon CloudWatch dashboard ARN and try again.` (no variable parts). The same cluster covers the other recorded CreateExperimentTemplate requests AWS refuses and the emulator accepts — a stop-condition `value` beyond its length bound and an action name containing whitespace.
Emulator: answers 200 with a created experiment template; the response has no `__type` and no `message` at all, so the template is persisted and returned for input AWS never admits.
Why: this is the worst shape of divergence for a test estate — a template AWS would reject is created, so a suite that asserts the refusal passes vacuously against the emulator and the caller then operates on a template whose dashboard data source, stop-condition value or action name could never exist in AWS.
Fix: the CreateExperimentTemplate validation layer — add the dashboardIdentifier ARN-form check, the stop-condition value length bound and the action-name format check, each raising ValidationException/400 with the FIS sentence, before the template is written to state.
Traces: fis-create-experiment-template-report-dashboard-identifier-length-bound#task#6 (representative); also fis-create-experiment-template-report-dashboard-identifier-length-bound#task#7, fis-create-experiment-template-stop-condition-value-length-bound#task#5, fis-create-experiment-template-stop-condition-value-length-bound#task#6, fis-create-template-action-name-whitespace-refused#task#3.

## Evidence
Cause 1 — CreateExperimentTemplate, expected 400 / actual 400, body differs:
  expected $.message = 'Description for action "hold" cannot be more than 512 characters.'
  actual   $.message = 'Maximum length exceeded: description'
  (cluster also covers 6 further CreateExperimentTemplate 400 bodies: report pre-experiment duration pattern, action-name whitespace, report bucket-name length x2, unregistered target resourceType)

Cause 2 — CreateExperimentTemplate, expected 404 / actual 400:
  expected $.__type = 'ResourceNotFoundException', $.message = "Invalid actionId in action 'pause'."
  actual   $.__type = 'ValidationException', $.message = "1 validation error detected: Value 'aws:fis: wait' at 'actions.pause.member.actionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\\S]+$"

Cause 3 — UpdateExperimentTemplate, expected 400 / actual 400, body differs:
  expected $.message = 'The name "stop step" is not in valid format, only alphanumeric characters, hyphen, and underscore are allowed, and it must start with a letter.'
  actual   $.message = 'actions: an action name carries no whitespace; this request carries "stop step".'

Cause 4 — CreateExperimentTemplate, expected 400 / actual 200:
  expected $.__type = 'ValidationException', $.message = 'The dashboardIdentifier parameter value for the experimentReportConfiguration is invalid. Specify a valid Amazon CloudWatch dashboard ARN and try again.'
  actual   status 200, no $.__type, no $.message — template created

Model evidence: Smithy com.amazonaws.fis — CreateExperimentTemplate errors {ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ValidationException 400}; description @length(0,512); ReportConfigurationCloudWatchDashboardIdentifier @length(0,512) @pattern ^[\S]+$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the fis wire fixtures.
2. Cause 1: replay fis-create-experiment-template-action-description-length-bound step task#4 — POST /experimentTemplates with an action whose description exceeds 512 characters; compare $.message against the recorded sentence.
3. Cause 2: replay fis-create-template-action-id-whitespace-refused step task#2 — POST /experimentTemplates with actions.pause.actionId = 'aws:fis: wait'; expect 404 ResourceNotFoundException, observe 400 ValidationException.
4. Cause 3: replay fis-update-template-refuses-invalid-name-and-bucket steps task#3 and task#4 — PATCH /experimentTemplates/{id} with an action named 'stop step'; compare $.message.
5. Cause 4: replay fis-create-experiment-template-report-dashboard-identifier-length-bound steps task#6 and task#7, fis-create-experiment-template-stop-condition-value-length-bound steps task#5/task#6 and fis-create-template-action-name-whitespace-refused step task#3 — each expects 400 ValidationException; the emulator answers 200 and creates the template.
