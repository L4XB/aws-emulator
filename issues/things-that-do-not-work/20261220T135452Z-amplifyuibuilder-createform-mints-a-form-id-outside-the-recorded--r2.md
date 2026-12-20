Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-create-list-export
Issue-Step: task#2
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-create-list-export
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# CreateForm mints a form id outside the recorded identifier shape

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateForm

## Description
This issue carries ONE cause.

Cause 1 of 1: CreateForm answers 200 with a Form payload whose `$.id` is not an acceptable instance of the identifier shape the recorded AWS create response carries. Fixture amplifyuibuilder-form-create-list-export, step task#2 (cluster of 1).
  AWS: recorded behavior only. Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateForm is POST /app/{appId}/environment/{environmentName}/forms, http code 200 (codeDefaulted), @idempotent, input { appId @httpLabel @required, environmentName @httpLabel @required, clientToken @httpQuery(clientToken) @idempotencyToken, formToCreate @httpPayload @required -> CreateFormData }, output { entity @httpPayload -> Form }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402). Because the output is a single @httpPayload member, the response body IS the Form, so the asserted `$.id` is `Form$id`. `Form$id` is @required targeting `Uuid` (doc: "The unique ID of the form."), and shape `Uuid` is a bare {"type": "string"} with NO @length, NO @pattern and no format trait — the model states nothing at all about an id's spelling, so the recorded wire is the only source of the requirement. The corpus records the create response's `id` as a shaped value (`<shaped-not-asserted>`) and asserts the served value against that shape rather than against one run's literal. The status (200) and every other Form member agree with the recording.
  Emulator: answers 200 with the form payload, and the replay reports `$.id: value_mismatch (expected '<shaped-not-asserted>', got 'ece48faf-8d49-41c3-91c3-4c1dc88df376')`. That literal is THIS run's value and is NOT itself the requirement; it is quoted only to identify the value space the emulator draws from — a canonical lower-case RFC 4122 version-4 UUID (8-4-4-4-12 hex with the version and variant nibbles set) minted by the service's one shared id minter. No other key diverges on this step, and the status does not diverge (expected 200, actual 200). Hypothesis: the identifier the recorded wire carries for a newly created form is not drawn the way the emulator draws one, so the minted value is not an instance of the recorded identifier shape; neither the model nor the recording states the generator, so only the divergence itself is asserted.
  Why: the id a create hands back is the only handle a client has on the new form. GetForm, UpdateForm and DeleteForm all address it through the @httpLabel `id` in their URIs, ListForms and ExportForms project it, and the form ARN the tagging surface parses is built from it. A client that stores the create's id, or that correlates it against ids recorded from the real service, is handed an identifier from a different value space than AWS issues, so request sequences recorded against AWS — create then list then export, exactly what this fixture records — do not replay.
  Fix: the form create handler's id minting and the Form payload serializer that reports it — specifically the shared minter the create calls (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, `mint_unused_id` / `next_uuid`), not the handler's own body assembly.
  Traces: amplifyuibuilder-form-create-list-export#task#2.

Related open issues that do NOT cover this cause: "Component and codegen-job ids are minted outside the recorded identifier shape" (20261220T082813Z-amplifyuibuilder-component-and-codegen-job-ids-are-minted-outside.md) carries the SAME fault in the same shared minter, but for CreateComponent and StartCodegenJob only; it does not carry the CreateForm replay key and the replay reports the CreateForm cluster with an EMPTY `owned_by` and an EMPTY `stub_path`, so no open issue carries it. That issue's prose names a CreateForm sibling (20261217T045535Z-amplifyuibuilder-createform-mints-a-form-id-outside-the-recorded.md); no such issue exists in the open set, and a resolved issue never covers a failure, so this cause is filed here. "CreateForm body-rejection document words the admitted enum values differently from the recorded refusal" (20261213T022536Z-...) is a different fault on the same operation (a 400 refusal document) and owns its own replay key (amplifyuibuilder-form-create-list-export#task#6). "TagResource accepts reserved aws: tag keys instead of refusing them with InvalidParameterException" (20261216T210421Z-...) is unrelated and owns its own replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :37961 data listener accepts"), bootstrap_signal false, 16 fixtures replayed, 138 steps total, 130 passed, 8 mismatched, 0 blocked, 0 errored, score 94.2%, 5 divergence clusters. amplifyuibuilder is serving (get_bootstrap_status reports an EMPTY pending list, so no amplifyuibuilder bootstrap gap is outstanding).

The cause's cluster (this issue's representative binding):
- operation CreateForm, service amplifyuibuilder, fixture amplifyuibuilder-form-create-list-export, step task#2
- divergence_key: service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id
- verdict mismatch; expected_status 200, actual_status 200 (the status MATCHES)
- detail: "$.id: value_mismatch (expected '<shaped-not-asserted>', got 'ece48faf-8d49-41c3-91c3-4c1dc88df376')"
- affected_count 1: amplifyuibuilder-form-create-list-export#task#2
- stub_path empty; owned_by EMPTY (no open issue carries this replay key)

Expected vs actual: expected an `id` that is an instance of the shape the recorded 200 create response carries; actual a store-minted canonical version-4 UUID. The status, the error-free outcome and every other member of the Form payload agree with the recording, so the divergence is confined to the identifier's value space. The quoted UUID is a per-run value and is not itself a requirement.

Model evidence (smithy_query, model_path services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
- CreateForm: POST /app/{appId}/environment/{environmentName}/forms, code 200 (codeDefaulted), @idempotent, input_shape CreateFormRequest, output_shape CreateFormResponse, output { entity @httpPayload -> Form }, errors InternalServerException(500), InvalidParameterException(400), ResourceConflictException(409), ServiceQuotaExceededException(402).
- shape Form: member `id` @required -> Uuid, doc "The unique ID of the form." (other required members: appId, environmentName, name -> FormName @length(1,255), formActionType -> FormActionType enum, style, dataType, fields, sectionalElements, schemaVersion).
- shape Uuid: { "type": "string" } — no length, no pattern, no format trait, so the model constrains nothing about an id's spelling and the recording is the only source of the requirement.

Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — `mint_unused_id` is documented as the one place the service's minting rule lives for every resource addressed by (appId, environmentName, id), and draws candidates from `next_uuid`, documented as a version-4 UUID whose free bits come from a SHA-256 digest over the store's seed, a counter and the clock, shared by every `Uuid` the service mints. The form id therefore comes from the same generator as the component and codegen-job ids filed in 20261220T082813Z-....

## Steps to Reproduce
1. Build the emulator from this checkout and boot it (the replay reports /__admin/health 200 and the data listener accepting).
2. Replay fixture amplifyuibuilder-form-create-list-export from trace set simparity-wire-aws-v1.
3. Step task#2 issues POST /app/{appId}/environment/{environmentName}/forms with a valid formToCreate payload. The emulator answers 200 and the response payload's `$.id` fails the corpus's shaped-id assertion: detail "$.id: value_mismatch (expected '<shaped-not-asserted>', got '<a version-4 UUID minted by the store>')". verdict mismatch, expected status 200, actual status 200, sole diverging key `$.id`; cluster key service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id, 1 step affected.
4. After a fix, re-replay amplifyuibuilder-form-create-list-export#task#2 to confirm the served form id is an instance of the recorded identifier shape (and that the subsequent list/export steps of that fixture still pass).
