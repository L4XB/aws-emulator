Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactFormf4c94bdb"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactFormf4c94bdb"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormfc13b88b"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormfc13b88b"].modifiedAt
Issue-Commit: b96a3124c4dc2f4c366ccf893e59dbbf3ef07503

# ExportForms page projects every exported form without createdAt or modifiedAt

> _Note: this issue was identified against the code base at commit `b96a3124c4dc2f4c366ccf893e59dbbf3ef07503`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
ONE cause.

Cause 1 of 1: the ExportForms 200 page projects each exported form without the createdAt/modifiedAt pair the recorded service returns, so EVERY entity of the export comes back with both members absent.

AWS: recorded behavior only. The Smithy model declares NO timestamp member on the exported shape at all (smithy_query model_path=services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json query=shape shape=Form -> appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator; smithy_query query=operation operation=ExportForms -> output entities: FormList (list of Form), @required, paginated on nextToken, GET /export/app/{appId}/environment/{environmentName}/forms, success 200). The recording nevertheless carries, on every exported form entity, a createdAt date-time and - for a form touched after its create - a modifiedAt date-time. So AWS publishes two date-time members on the exported Form that the model does not declare. Status is 200 in the recording and 200 from the emulator: no status, error code or message diverges here, only members. The recorded timestamp values themselves are per-run instants and are not asserted; the requirement is that each entity CARRIES the member, rendered as a date-time instant (the format Component$createdAt/modifiedAt are modelled with, timestampFormat date-time).

Emulator: the 200 export body carries each form with createdAt and modifiedAt absent. Replay reports, for every exported form in the page, "$.entities[name=\"<formName>\"].createdAt: missing (expected '<shaped-not-asserted>', got None)" and the same for .modifiedAt. The record has no timestamps to project in the first place: crate::state::StoredForm (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, struct at ~line 656) declares no created_at/modified_at field - unlike StoredComponent (~line 437), which does - and StoredForm::to_form therefore sets neither.

Why: an export is what a client checks into a project, diffs against a previous export, or re-imports. With both timestamps absent, a client cannot record a form's provenance, cannot order or age the exported set, and cannot tell that a form changed since the last export - every re-export looks unchanged, and code generation gated on modifiedAt silently takes the "no change" branch.

Fix: the form record and its projection - StoredForm plus StoredForm::to_form in the service's src/state.rs - together with the Form output schema the ExportForms serializer walks, which today cannot emit a member the model does not declare. The ExportForms page walk itself (state.rs page_of) is correct; it is the per-form projection it reports that is short two members.

Related open issues, neither of which covers this cluster: 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md (its cause 5 is the ExportForms named-entity page) and 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md. Both carry replay keys that embed the GENERATED form names of earlier runs (entities[name="Sim2realContactForma934bded"], entities[name="Sim2realNoteForme042d4b7"], entities[name="Sim2realContactFormc3e4e164"], entities[name="Sim2realNoteFormd3d6e27e"]), while this run's page keys on entities[name="Sim2realNoteFormfc13b88b"] and entities[name="Sim2realContactFormf4c94bdb"] - so replay reports this cluster as owned by nothing and a fixer replaying either issue's key never exercises it. The form names are per-run values and are NOT part of the requirement; the requirement is that every exported form entity carries createdAt, and modifiedAt once the form has been modified. One fix to the shared projection closes all three.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator (emulator_up true, /__admin/health 200, data listener accepting), verdict mismatch, cluster key service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactFormf4c94bdb"].createdAt,$.entities[name="Sim2realContactFormf4c94bdb"].modifiedAt,$.entities[name="Sim2realNoteFormfc13b88b"].createdAt,$.entities[name="Sim2realNoteFormfc13b88b"].modifiedAt. Expected status 200, actual status 200 - no status and no error-code divergence; affected_count 1 (fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4); stub_path empty, owned_by empty.

Detail, verbatim from the replay:
  $.entities[name="Sim2realNoteFormfc13b88b"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteFormfc13b88b"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactFormf4c94bdb"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactFormf4c94bdb"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

Expected (recorded wire): each element of entities[] is a Form that carries createdAt, and modifiedAt for a form touched after its create, as date-time strings (values per-run, shape asserted only). Actual (emulator): both members absent on every element; every other asserted member of each entity matched.

Model evidence: smithy_query query=shape shape=Form - no createdAt/modifiedAt member declared; smithy_query query=operation operation=ExportForms - output entities targets FormList, http GET /export/app/{appId}/environment/{environmentName}/forms, code 200, paginated(inputToken=nextToken, outputToken=nextToken, items=entities). Code evidence: StoredForm in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs holds no created_at/modified_at field (StoredComponent, same file, does), so StoredForm::to_form has nothing to report.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with two distinct valid formToCreate payloads (two forms in one app environment) -> 200 each.
2. Optionally read or update one of them, so the recorded wire would also carry modifiedAt for it.
3. GET /export/app/{appId}/environment/{environmentName}/forms -> 200.
4. Inspect each element of entities[]: the emulator's elements carry no createdAt and no modifiedAt member, where the recorded wire carries both date-time members on every exported form.
5. Replay fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4, to see the cluster.
