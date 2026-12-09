Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactFormc3e4e164"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactFormc3e4e164"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormd3d6e27e"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormd3d6e27e"].modifiedAt
Issue-Commit: 984f052db7c2c3454d41748bb00baebfef87aebd

# ExportForms entities omit createdAt and modifiedAt for every exported form

> _Note: this issue was identified against the code base at commit `984f052db7c2c3454d41748bb00baebfef87aebd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
ONE cause.

Cause 1 of 1: the ExportForms page projects each exported form without the createdAt/modifiedAt pair the recorded service returns, so every entity of the export comes back with both members absent.

AWS: recorded behavior only. The Smithy model's Form shape declares NO timestamp member at all (smithy_query query=shape shape=Form -> appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator), and ExportForms returns FormList of that same Form shape (smithy_query query=operation operation=ExportForms -> output entities: FormList, GET /export/app/{appId}/environment/{environmentName}/forms, 200). The recording nevertheless carries, on EVERY exported form entity, a createdAt date-time and - for any form that has been read or written after its create - a modifiedAt date-time. So AWS publishes two date-time members on the exported Form that the model does not declare. The status is 200 in the recording and 200 from the emulator; only members diverge, and the recorded timestamp values themselves are per-run and not asserted.

Emulator: the 200 export body carries each form with createdAt and modifiedAt absent. Replay reports, for every exported form in the page, "$.entities[name=\"<formName>\"].createdAt: missing (expected '<shaped-not-asserted>', got None)" and the same for .modifiedAt. The form record holds no timestamps to report in the first place: crate::state::StoredForm has no created_at/modified_at field (its doc states none is held because Form models none), and StoredForm::to_form therefore sets neither.

Why: an export is what a client checks into a project or diffs against a previous export. With both timestamps null, a client cannot record a form's provenance, cannot order or age the exported set, and cannot tell a form changed since the last export - every re-export looks unchanged. Code generated or gated on modifiedAt silently takes the "no change" branch.

Fix: the form record and its projection - StoredForm plus StoredForm::to_form in the service's src/state.rs - together with the Form output schema the ExportForms serializer walks, which today cannot emit a member the model does not declare. The ExportForms page walk itself (state.rs page_of) is correct; it is the per-form projection it reports that is short two members.

Related open issue: 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md describes this same root cause and lists an ExportForms named-entity cause. It does NOT cover this cluster: the replay keys it carries embed the generated form names of an earlier run (entities[name="Sim2realContactForma934bded"], entities[name="Sim2realNoteForme042d4b7"]), while this run's page keys on entities[name="Sim2realNoteFormd3d6e27e"] and entities[name="Sim2realContactFormc3e4e164"], so replay reports this cluster as owned by nothing. The form names are per-run values and are not part of the requirement; the requirement is that EVERY exported form entity carries createdAt, and modifiedAt once the form has been modified. Fixing the shared projection closes both.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200), verdict mismatch, cluster service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactFormc3e4e164"].createdAt,$.entities[name="Sim2realContactFormc3e4e164"].modifiedAt,$.entities[name="Sim2realNoteFormd3d6e27e"].createdAt,$.entities[name="Sim2realNoteFormd3d6e27e"].modifiedAt. Expected status 200, actual status 200 - no status or error-code divergence.

Detail, verbatim:
  $.entities[name="Sim2realNoteFormd3d6e27e"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteFormd3d6e27e"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactFormc3e4e164"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactFormc3e4e164"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

Expected (recorded wire): each element of entities[] is a Form carrying createdAt, and modifiedAt for a form touched after its create, as date-time strings. Actual (emulator): both members absent on every element; all other asserted members of each entity matched.

Model evidence: smithy_query query=shape shape=Form - no createdAt/modifiedAt member declared; smithy_query query=operation operation=ExportForms - output entities targets FormList (list of Form), paginated on nextToken, http GET /export/app/{appId}/environment/{environmentName}/forms, success 200. Code evidence: StoredForm in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs declares no created_at/modified_at field and StoredForm::to_form reports only the modelled members.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with distinct valid formToCreate payloads (two forms in one app environment) -> 200 each.
2. GET /export/app/{appId}/environment/{environmentName}/forms -> 200.
3. Inspect each element of entities[]: the emulator's elements carry no createdAt and no modifiedAt member, where the recorded wire carries both date-time members on every exported form.
4. Replay fixture amplifyuibuilder-export-forms-reflects-environment-set, step task#4, to see the cluster.
