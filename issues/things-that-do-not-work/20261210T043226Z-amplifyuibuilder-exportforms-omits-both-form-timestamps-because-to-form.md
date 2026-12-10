Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForme56ded1e"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForme56ded1e"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormfd6e3cb0"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormfd6e3cb0"].modifiedAt
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 17a84906390594f7e96f127a55e0b404f0025cf9

# ExportForms omits both form timestamps because to_form projects none

> _Note: this issue was identified against the code base at commit `17a84906390594f7e96f127a55e0b404f0025cf9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
ONE cause. Replay of trace set simparity-wire-aws-v1 reports exactly one net-new divergence cluster for this service that no open issue's replay key covers (stub_path empty, owned_by empty), and it is this one.

Cause 1 of 1 (fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4): the ExportForms 200 page projects every exported form with NO createdAt and NO modifiedAt member, for each entity in the page.

AWS: recorded behavior only for these two members; the model for everything around them. smithy_query(model_path=services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json, query=operation, operation=ExportForms) gives GET /export/app/{appId}/environment/{environmentName}/forms, success 200, output entities: FormList (@required), paginated(inputToken=nextToken, outputToken=nextToken, items=entities); smithy_query(query=shape, shape=Form) declares appId, environmentName, id (Uuid), name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator and NO timestamp member at all. The recording nevertheless carries, on EVERY exported form entity, a createdAt date-time, and a modifiedAt date-time for a form written since its create — i.e. AWS publishes two date-time members on an exported Form that the model does not declare, rendered the way Component$createdAt / Component$modifiedAt are modelled (target Timestamp, timestampFormat date-time; smithy_query query=shape shape=Component). Status is 200 in the recording and 200 from the emulator, so no status, no error code and no error message diverges here — only members. The instants themselves are per-run values and are NOT asserted: the requirement is that each entity CARRIES createdAt, and carries modifiedAt once the form has been written since its create.

Emulator: the 200 export body carries each form with both members absent. Replay reports, per exported form, "$.entities[name=\"<formName>\"].createdAt: missing (expected '<shaped-not-asserted>', got None)" and the same for .modifiedAt. The record has nothing to project: crate::state::StoredForm (services/.../src/state.rs, struct at line 656) declares app_id, environment_name, id, name, form_action_type, style, data_type, fields, sectional_elements, schema_version, tags, cta, label_decorator and cursor — no created_at / modified_at, unlike StoredComponent (line 437), which carries both and is stamped under the store lock by CreateComponent (src/ops/create_component.rs lines 217, 288-292). StoredForm::to_form (state.rs line 688) therefore builds a Form without them, and src/ops/export_forms.rs line 168-175 hands exactly that projection (crate::state::StoredForm::to_form) to the shared page walk crate::state::page_of.

Why: an export is what a client checks into a project, diffs against a previous export, or re-imports. With both timestamps absent a client cannot record a form's provenance, cannot age or order the exported set, and cannot tell that a form changed since the last export — every re-export looks unchanged, so code generation or a sync gated on modifiedAt silently takes the "nothing changed" branch.

Fix: the form record and its projection — StoredForm plus StoredForm::to_form in the service's src/state.rs — and the Form output schema the ExportForms serializer walks, which today cannot emit a member the model does not declare. The page walk itself (state.rs page_of) is correct; it is the per-form projection it is handed that is short two members.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4 (verdict mismatch, 200->200, affected_count 1, stub_path empty, owned_by empty).

Related open issues, NONE of which owns this cluster (replay reports owned_by empty for it): 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md, 20261209T213429Z-amplifyuibuilder-exportforms-page-projects-every-exported-form-without-createdat.md, 20261209T225940Z-amplifyuibuilder-storedform-keeps-no-timestamps-so-exported-forms-lack.md and 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md (whose keys cover the entities[0] form of other fixtures). Their replay keys embed the GENERATED form names of EARLIER runs (e.g. entities[name="Sim2realContactForma934bded"], entities[name="Sim2realNoteForme042d4b7"], entities[name="Sim2realContactForm1be60c73"]), while this run's page keys on entities[name="Sim2realNoteFormfd6e3cb0"] and entities[name="Sim2realContactForme56ded1e"] — so this cluster is reported as owned by nothing and a fixer replaying any of those keys never exercises it. The form names are per-run values and are NOT part of the requirement; one fix to the shared projection closes all of them.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up true, /__admin/health answered 200 and the data listener accepts; steps_total 138, steps_passed 82, steps_mismatched 43, steps_blocked 13, score_pct 59.4, divergence_count 26).

Cluster key: service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactForme56ded1e"].createdAt,$.entities[name="Sim2realContactForme56ded1e"].modifiedAt,$.entities[name="Sim2realNoteFormfd6e3cb0"].createdAt,$.entities[name="Sim2realNoteFormfd6e3cb0"].modifiedAt. Expected status 200, actual status 200 — no status and no error-code divergence. verdict mismatch; affected_count 1 (amplifyuibuilder-export-forms-reflects-environment-set#task#4); stub_path empty; owned_by empty.

Detail, verbatim from the replay:
  $.entities[name="Sim2realNoteFormfd6e3cb0"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteFormfd6e3cb0"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForme56ded1e"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForme56ded1e"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

Expected (recorded wire): every element of entities[] carries createdAt, and carries modifiedAt for a form written since its create, as date-time strings (shape asserted only; the instants and the generated form names are per-run and not asserted). Actual (emulator): both members absent on every element; every other asserted member of each entity matched.

Model evidence: Form declares no createdAt/modifiedAt member (smithy_query query=shape shape=Form); Component declares createdAt (@required, timestampFormat date-time) and modifiedAt, which is the rendering the recorded export uses; ExportForms output is entities: FormList (@required), 200, paginated.

Code evidence (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder): src/state.rs struct StoredForm (line 656) has no created_at/modified_at field and its doc states none is held; StoredForm::to_form (line 688) returns a Form built from exactly the modelled members; src/ops/export_forms.rs lines 168-175 pass StoredForm::to_form as the page projection to crate::state::page_of; by contrast StoredComponent (state.rs line 437) carries both instants and src/ops/create_component.rs (lines 217, 288-292) stamps them under the store lock.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with two distinct valid formToCreate payloads, so one app environment holds two forms -> 200 each.
2. Optionally update one of them, so the recorded wire would also carry modifiedAt for that form.
3. GET /export/app/{appId}/environment/{environmentName}/forms -> 200.
4. Inspect each element of entities[]: the emulator's elements carry neither createdAt nor modifiedAt, where the recorded wire carries createdAt on every exported form and modifiedAt on one written since its create.
5. Replay fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4, to see the cluster.
