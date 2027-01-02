Issue-Source: trace-sweep-divergence
Issue-Trace: assurance-single-control-assessment-run
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assurance-single-control-assessment-run assurance-control-assessment-start-read-and-list assurance-document-evidence-annotation-read assurance-framework-assessment-dispatch-and-filters
Issue-Shape-Id: com.amazonaws.assurance#Assurance
Issue-Key: assurance|StartAssessment|2xx->2xx|$.assessmentId
Issue-Key: assurance|GetAssessment|4xx->4xx|$.__type
Issue-Key: assurance|GetAssessment|4xx->4xx|$.message
Issue-Key: assurance|GetAssessment|4xx->4xx|status
Issue-Key: assurance|GetAssessment|2xx->2xx|$.result
Issue-Key: assurance|StartAssessment|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.assurance#Assurance
Issue-Trace-Services: com.amazonaws.assurance#Assurance
Issue-Commit: a3cb227a0b2c9ac6f1f22c101d281c8c966fb51c

# Assurance assessment identity and GetAssessment response diverge from AWS

> _Note: this issue was identified against the code base at commit `a3cb227a0b2c9ac6f1f22c101d281c8c966fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAssessment, GetAssessment

## Description
FIVE separate causes, all in the assurance service's assessment lifecycle (StartAssessment / GetAssessment): the identifier a run is minted with, the validation and wording of the errors that identifier produces, and the members the two operations put on the wire. Each cause is a defect on its own and EACH of the five must be closed before this issue is submitted.

Cause 1 of 5 - StartAssessment mints an assessmentId in a form AWS does not use (UUID instead of an all-digit identifier). Fixture assurance-single-control-assessment-run, step task#8.
AWS: Smithy (services/service-com-amazonaws-assurance-assurance/smithy-model/com-amazonaws-assurance-assurance.json) models StartAssessmentOutput$assessmentId as AssessmentId, @length 1..128, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$, documented "The identifier of the newly started assessment" - the pattern admits several forms, so the FORM AWS actually issues is recorded behavior only. The corpus records it twice over: the value-shape assertion on $.assessmentId in this step rejects a UUID-shaped value, and GetAssessment's own error behaviour (causes 2 and 3) shows AWS treating a UUID-shaped assessmentId as a FORMAT error while treating an all-digit identifier as merely absent. So the recorded AWS identifier for an assessment run is an all-digit string, not a UUID. Hypothesis: it is an epoch-millisecond-like 13-digit number, which is the width the corpus' well-formed-but-absent probe uses; only "digits, not a UUID" is established by the recording.
Emulator: answers HTTP 200 with $.assessmentId = a UUID built from an internal counter (the recorded run shows 'a0000001-0000-4000-8000-000000000001'; that exact literal is this run's sequence filling the emulator's template, not a requirement). It is minted by next_assessment_identity() in this service's state module, which formats the sequence as "a{:07x}-0000-4000-8000-{:012x}" on the stated assumption that "AWS names a run with a UUID".
Why: the identifier is the handle every later call uses. A client that stores, logs, indexes, parses or range-checks an assessmentId (or validates it against the format AWS enforces on input, see cause 2) gets a token of the wrong shape from the emulator, and any client-side or downstream format check of that id fails against the emulator while passing against AWS.
Fix: the assessment-identity minter in this service's state module (the assessmentId half of next_assessment_identity), which must issue AWS's all-digit form; the environment-id minter beside it is a different identifier and must not be changed.
Traces: assurance-single-control-assessment-run#task#8.

Cause 2 of 5 - GetAssessment does not validate the FORMAT of assessmentId: a malformed id is answered with a 404 not-found instead of AWS's 400 ValidationException. Fixture assurance-control-assessment-start-read-and-list, step task#11.
AWS: the model declares ValidationException (errorKind client, httpError 400) and ResourceNotFoundException (errorKind client, httpError 404) for GetAssessment, and constrains GetAssessmentInput$assessmentId to AssessmentId; the recording shows AWS applying a narrower format rule than the modelled pattern and applying it BEFORE any lookup. Recorded AWS response for an assessmentId that is not in AWS's identifier form (a UUID-shaped value) is HTTP 400, __type 'com.amazon.truenorthfrontendservice#ValidationException', message exactly 'Invalid assessmentId format'. Message anatomy: the whole sentence is FIXED text for this error class - 'assessmentId' is the input member name the rule is about, and nothing from the request (in particular not the rejected value) is interpolated.
Emulator: accepts any value the modelled pattern admits, goes straight to the store, fails the lookup and answers HTTP 404 with __type 'com.amazon.truenorthfrontendservice#ResourceNotFoundException' and message 'Assessment not found: <assessmentId>'. The lookup arm is GetAssessment's handler (services/service-com-amazonaws-assurance-assurance/src/ops/get_assessment.rs:242-254); no format check runs ahead of it.
Why: the status, the error class AND the message all differ, so a client cannot tell a malformed identifier from an absent one. Code that branches on ValidationException to report "you passed a bad id" and on ResourceNotFoundException to report "it is gone" takes the wrong branch, and retry logic that treats 404 as a transient/eventually-consistent read retries a request AWS rejects outright.
Fix: input validation for GetAssessment - an assessmentId-format check in the operation's validation, ahead of the store lookup, returning the modelled 400 ValidationException with AWS's fixed sentence. It must agree with the form cause 1 makes the minter issue.
Traces: assurance-control-assessment-start-read-and-list#task#11.

Cause 3 of 5 - GetAssessment's not-found message appends the requested id to AWS's fixed sentence. Fixture assurance-control-assessment-start-read-and-list, step task#12.
AWS: recorded behavior only for the text - the model states GetAssessment answers ResourceNotFoundException (errorKind client, httpError 404) but gives no sentence. Recorded AWS response for a well-formed assessmentId that no assessment carries is HTTP 404 with message exactly 'Assessment not found'. Message anatomy: the message is ENTIRELY fixed text; it has NO variable part, and in particular the requested assessmentId is not interpolated into it.
Emulator: returns HTTP 404 with the correct error class but a request-derived suffix: 'Assessment not found: <assessmentId>' (one recorded run shows 'Assessment not found: 1000000000000'; that number is the request's probe value filling the emulator's template, not part of any requirement). The text comes from assessment_not_found_message(assessment_id) at services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs:475-477, called from the GetAssessment handler's lookup arm.
Why: a client comparing, logging or surfacing the not-found message never matches AWS's 'Assessment not found', because the emulator's text varies with every request; assertions and error-mapping tables keyed on the AWS sentence break, and the emulator echoes the requested identifier in a message AWS keeps identifier-free.
Fix: the assessment not-found message builder in this service's state module (assessment_not_found_message) and its use by the GetAssessment handler - the message must be the fixed sentence with no interpolated identifier. NOTE: open issue 20261228T164257Z-assurance-not-applicable-and-not-found-error-messages.md covers the SAME family of defect for GetControlStatus and PutControlStatusOverride and does NOT cover GetAssessment and does not carry this fixture's replay key; these builders should be corrected together.
Traces: assurance-control-assessment-start-read-and-list#task#12.

Cause 4 of 5 - GetAssessment never returns the result member. Fixture assurance-control-assessment-start-read-and-list, step task#9 (cluster also covers assurance-document-evidence-annotation-read#task#10 and assurance-single-control-assessment-run#task#9).
AWS: Smithy models GetAssessmentOutput$result as AssessmentResult (string, @sensitive), documented "The detailed result of the assessment". The recording shows AWS populating it on a successful read of an assessment: the corpus asserts $.result is present and shaped (its text is not asserted, it being sensitive). It is not a required member, but AWS emits it for a settled run.
Emulator: answers HTTP 200 with every other member and $.result absent - the handler hard-codes result: None at services/service-com-amazonaws-assurance-assurance/src/ops/get_assessment.rs:267-271, on the stated reasoning that no modelled member says what the text holds.
Why: a client that reads the detailed result of an assessment (to display it, store it, or assert that a run produced one) gets nothing from the emulator for every assessment, so any code path keyed on result being present is never exercised and code that unwraps it fails.
Fix: the GetAssessment handler's output construction, plus whatever the assessment record must carry in this service's assessment state for it to report a detailed result for a settled run (the per-requirement outcomes it already scores are the material).
Traces: assurance-control-assessment-start-read-and-list#task#9 (also assurance-document-evidence-annotation-read#task#10, assurance-single-control-assessment-run#task#9).

Cause 5 of 5 - StartAssessment returns an assessmentId for a FRAMEWORK-WIDE dispatch, where AWS returns an empty body. Fixture assurance-framework-assessment-dispatch-and-filters, step task#8.
AWS: Smithy models StartAssessmentOutput$assessmentId as OPTIONAL (the only member, not @required), and StartAssessmentInput$controlId as "Optional. If omitted, the operation applies to the full framework". The recorded AWS response to a StartAssessment that names NO controlId is HTTP 200 with an EMPTY body ({}) - no assessmentId member at all - whereas a start that names one control carries the member (cause 1's step). Hypothesis: a framework-wide dispatch starts an assessment per control and so has no single identifier to answer, which is why the member is modelled optional.
Emulator: answers HTTP 200 with {"assessmentId": "<minted id>"} for the framework-wide start too - the handler unconditionally returns StartAssessmentOutput { assessment_id: Some(assessment_id) } at services/service-com-amazonaws-assurance-assurance/src/ops/start_assessment.rs:284-286, because it models a framework-wide run as one run covering every leaf control.
Why: a client cannot distinguish the two dispatch modes: against AWS the absent member tells it this start has no single assessment to poll, while the emulator hands it an identifier that exists only in the emulator, so polling/branching written against AWS's empty response is never exercised and the identifier is treated as meaningful.
Fix: the StartAssessment handler's output construction - the assessmentId member must be omitted for a start that named no controlId, and the run-identity bookkeeping in this service's assessment state must not depend on a caller-visible id for that case.
Traces: assurance-framework-assessment-dispatch-and-filters#task#8.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true; /__admin/health answered 200; 975 steps, 762 passed). Five divergence clusters, all service=assurance, none blocked by an unimplemented stub and none owned by an open issue:

Cause 1 - divergence key service=assurance|StartAssessment|status=200->200|keys=$.assessmentId
  fixture assurance-single-control-assessment-run, step task#8
  verdict: mismatch; expected HTTP 200, actual HTTP 200
  $.assessmentId: value_mismatch (expected '<shaped-not-asserted>', got 'a0000001-0000-4000-8000-000000000001')
  i.e. the recorded AWS value's SHAPE (an all-digit identifier) is asserted, not its literal text, and the emulator's UUID-shaped value does not satisfy it.
  Emulator source: next_assessment_identity() at services/service-com-amazonaws-assurance-assurance/src/state.rs:704-724 ("a{:07x}-0000-4000-8000-{:012x}").

Cause 2 - divergence key service=assurance|GetAssessment|status=400->404|keys=$.__type,$.message,status
  fixture assurance-control-assessment-start-read-and-list, step task#11
  verdict: mismatch; expected HTTP 400, actual HTTP 404
  status: expected 400, got 404
  $.__type: expected 'com.amazon.truenorthfrontendservice#ValidationException', got 'com.amazon.truenorthfrontendservice#ResourceNotFoundException'
  $.message: expected 'Invalid assessmentId format', got 'Assessment not found: 039b61b7-0bad-4c5c-bc4e-a26e4a58b8db'
  Fixed text vs variables: AWS's sentence is fixed in full ('assessmentId' is the input member name); the emulator's trailing id is the request's value filling its own template.
  Emulator source: the store lookup at services/service-com-amazonaws-assurance-assurance/src/ops/get_assessment.rs:242-254, reached with no preceding format check.

Cause 3 - divergence key service=assurance|GetAssessment|status=404->404|keys=$.message
  fixture assurance-control-assessment-start-read-and-list, step task#12
  verdict: mismatch; expected HTTP 404, actual HTTP 404
  $.message: expected 'Assessment not found', got 'Assessment not found: 1000000000000'
  Fixed text vs variables: AWS's message has NO variable part; '1000000000000' is the probe id this run requested.
  Emulator source: assessment_not_found_message() at services/service-com-amazonaws-assurance-assurance/src/state/assessments.rs:475-477.

Cause 4 - divergence key service=assurance|GetAssessment|status=200->200|keys=$.result
  fixture assurance-control-assessment-start-read-and-list, step task#9 (cluster affects 3 steps: assurance-control-assessment-start-read-and-list#task#9, assurance-document-evidence-annotation-read#task#10, assurance-single-control-assessment-run#task#9)
  verdict: mismatch; expected HTTP 200, actual HTTP 200
  $.result: missing (expected '<shaped-not-asserted>', got None)
  Emulator source: result: None at services/service-com-amazonaws-assurance-assurance/src/ops/get_assessment.rs:267-271.

Cause 5 - divergence key service=assurance|StartAssessment|status=200->200|keys=$
  fixture assurance-framework-assessment-dispatch-and-filters, step task#8
  verdict: mismatch; expected HTTP 200, actual HTTP 200
  $: value_mismatch (expected {}, got {'assessmentId': 'a0000001-0000-4000-8000-000000000001'})
  i.e. the whole recorded AWS body for a controlId-less start is empty; the literal id shown is the emulator's minted value for this run.
  Emulator source: services/service-com-amazonaws-assurance-assurance/src/ops/start_assessment.rs:284-286.

In causes 1, 4 and 5 the HTTP status matches AWS and only the body diverges; in cause 2 the status, error class and message all diverge; in cause 3 the status and error class match and only the message diverges.

## Steps to Reproduce
Common setup (every cause): CreateEnvironment and capture environmentArn; CreateProject under it; CreateFramework, CreateControlGroup, CreateControl (with at least one requirement), PublishFramework, EnableFramework for that project.

Cause 1 (StartAssessment, fixture assurance-single-control-assessment-run step task#8):
1. Call StartAssessment with that environmentArn/project/framework/frameworkVersion and the controlId of the leaf control.
2. Observe $.assessmentId is a UUID-shaped value ('a<hex>-0000-4000-8000-<hex>') instead of AWS's all-digit assessment identifier.

Cause 2 (GetAssessment, fixture assurance-control-assessment-start-read-and-list step task#11):
1. With the same setup, call GetAssessment passing a UUID-shaped assessmentId (a value that is not AWS's identifier form) together with the valid environmentArn/project/framework/frameworkVersion/controlId.
2. Observe HTTP 404 / ResourceNotFoundException 'Assessment not found: <id>' instead of AWS's HTTP 400 / ValidationException 'Invalid assessmentId format'.

Cause 3 (GetAssessment, fixture assurance-control-assessment-start-read-and-list step task#12):
1. Call GetAssessment with a well-formed assessmentId that no assessment carries (e.g. an all-digit id).
2. Observe HTTP 404 / ResourceNotFoundException with message 'Assessment not found: <assessmentId>' instead of AWS's fixed 'Assessment not found'.

Cause 4 (GetAssessment, fixture assurance-control-assessment-start-read-and-list step task#9):
1. StartAssessment for the control, wait for the run to settle, then call GetAssessment with the returned assessmentId.
2. Observe HTTP 200 whose body omits $.result entirely, where AWS reports the detailed result of the assessment.

Cause 5 (StartAssessment, fixture assurance-framework-assessment-dispatch-and-filters step task#8):
1. Call StartAssessment with environmentArn/project/framework/frameworkVersion and NO controlId (a framework-wide dispatch).
2. Observe HTTP 200 carrying {"assessmentId": "..."} instead of AWS's empty body {}.

Re-replay assurance-single-control-assessment-run#task#8, assurance-control-assessment-start-read-and-list#task#11, assurance-control-assessment-start-read-and-list#task#12, assurance-control-assessment-start-read-and-list#task#9 and assurance-framework-assessment-dispatch-and-filters#task#8 to confirm all five causes are closed.
