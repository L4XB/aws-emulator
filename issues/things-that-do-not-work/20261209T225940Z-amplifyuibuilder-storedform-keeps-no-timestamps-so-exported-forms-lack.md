Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm1be60c73"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm1be60c73"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForm3c2b20c4"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForm3c2b20c4"].modifiedAt
Issue-Commit: b68495b6487e8a3728bca36b1dceb7c88718c26c

# StoredForm keeps no timestamps, so exported forms lack createdAt and modifiedAt

> _Note: this issue was identified against the code base at commit `b68495b6487e8a3728bca36b1dceb7c88718c26c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
ONE cause.

Cause 1 of 1 (fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4): the ExportForms 200 page projects every exported form with no createdAt and no modifiedAt member, because the form record the projection reads from holds neither instant.

AWS: recorded behavior only for the two members, plus the model for everything around them. The Smithy model declares NO timestamp member on the exported shape at all (smithy_query model_path=services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json query=shape shape=Form -> appId, environmentName, id (Uuid), name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator; query=operation operation=ExportForms -> output entities: FormList (list of Form), @required, GET /export/app/{appId}/environment/{environmentName}/forms, success 200, paginated(inputToken=nextToken, outputToken=nextToken, items=entities)). The recording nevertheless carries, on EVERY exported form entity, a createdAt date-time and - for a form touched after its create - a modifiedAt date-time. So AWS publishes two date-time members on an exported Form that the model does not declare, in the same rendering Component$createdAt / Component$modifiedAt are modelled with (target Timestamp, timestampFormat date-time; smithy_query query=shape shape=Component). Status is 200 in the recording and 200 from the emulator, so no status, no error code and no message diverges here - only members. The instants themselves are per-run values and are not asserted: the requirement is that each entity CARRIES createdAt, and carries modifiedAt once the form has been written since its create.

Emulator: the 200 export body carries each form with both members absent. Replay reports, for every form in the page, "$.entities[name=\"<formName>\"].createdAt: missing (expected '<shaped-not-asserted>', got None)" and the same for .modifiedAt. The record has nothing to project: crate::state::StoredForm declares no created_at / modified_at field - unlike StoredComponent, which carries both and stamps them under the store lock - and StoredForm::to_form therefore builds a Form without them, for ExportForms as for CreateForm, GetForm and UpdateForm.

Why: an export is what a client checks into a project, diffs against a previous export, or re-imports. With both timestamps absent a client cannot record a form's provenance, cannot age or order the exported set, and cannot tell that a form changed since the last export: every re-export looks unchanged, and code generation or a sync gated on modifiedAt silently takes the "nothing changed" branch.

Fix: the form record and its projection - StoredForm plus StoredForm::to_form in the service's src/state.rs - and the Form output schema the ExportForms serializer walks, which today cannot emit a member the model does not declare. The page walk itself (state.rs page_of) is correct; it is the per-form projection it reports that is short two members.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4 (cluster verdict mismatch, 200->200, affected_count 1, stub_path empty, owned_by empty).

Related open issues, NEITHER of which owns this cluster: 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md, 20261209T213429Z-amplifyuibuilder-exportforms-page-projects-every-exported-form-without-createdat.md, and 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md (whose replay key covers the entities[0] form of other fixtures). Their replay keys embed the GENERATED form names of earlier runs (e.g. entities[name="Sim2realContactFormf4c94bdb"], entities[name="Sim2realNoteFormfc13b88b"]), while this run's page keys on entities[name="Sim2realNoteForm3c2b20c4"] and entities[name="Sim2realContactForm1be60c73"] - so replay reports this cluster as owned by nothing and a fixer replaying any of those keys never exercises it. The form names are per-run values and are NOT part of the requirement. One fix to the shared projection closes all of them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up true, /__admin/health 200, data listener accepting; steps_total 138, steps_passed 82, steps_mismatched 43, score 59.4%).

Cluster key: service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactForm1be60c73"].createdAt,$.entities[name="Sim2realContactForm1be60c73"].modifiedAt,$.entities[name="Sim2realNoteForm3c2b20c4"].createdAt,$.entities[name="Sim2realNoteForm3c2b20c4"].modifiedAt. Expected status 200, actual status 200 - no status and no error-code divergence. verdict mismatch; affected_count 1 (amplifyuibuilder-export-forms-reflects-environment-set#task#4); stub_path empty; owned_by empty.

Detail, verbatim from the replay:
  $.entities[name="Sim2realNoteForm3c2b20c4"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteForm3c2b20c4"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm1be60c73"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm1be60c73"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

Expected (recorded wire): each element of entities[] carries createdAt, and modifiedAt for a form written since its create, as date-time strings (shape asserted only, values per-run). Actual (emulator): both members absent on every element; every other asserted member of each entity matched.

Model evidence: Form declares no createdAt/modifiedAt member (query=shape shape=Form); Component declares createdAt (@required, timestampFormat date-time) and modifiedAt (timestampFormat date-time), which is the rendering the recorded export uses. Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs - struct StoredForm (line 656) has fields app_id, environment_name, id, name, form_action_type, style, data_type, fields, sectional_elements, schema_version, tags, cta, label_decorator, cursor and NO created_at/modified_at; StoredForm::to_form (line 688) returns a Form built from exactly those fields; StoredComponent (line 437) by contrast carries created_at/modified_at and CreateComponent (src/ops/create_component.rs, lines 217 and 288-292) stamps both under the store lock.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with two distinct valid formToCreate payloads (two forms in one app environment) -> 200 each.
2. Optionally update one of them, so the recorded wire would also carry modifiedAt for that form.
3. GET /export/app/{appId}/environment/{environmentName}/forms -> 200.
4. Inspect each element of entities[]: the emulator's elements carry neither createdAt nor modifiedAt, where the recorded wire carries createdAt on every exported form and modifiedAt on one that was written since its create.
5. Replay fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4, to see the cluster.
