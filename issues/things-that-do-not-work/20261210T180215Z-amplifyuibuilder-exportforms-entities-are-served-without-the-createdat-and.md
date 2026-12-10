Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm47dc0827"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm47dc0827"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormcb308a2b"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormcb308a2b"].modifiedAt
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# ExportForms entities are served without the createdAt and modifiedAt the recorded wire carries

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
This issue carries ONE cause.

Cause 1 of 1: the ExportForms 200 page projects every exported form WITHOUT the createdAt/modifiedAt pair the recorded wire returns, for each entity on the page.

AWS: recorded behavior only. The on-disk Smithy model declares no timestamp member on the exported shape at all (smithy_query query="shape" shape="Form" on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json lists appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator and nothing else), and ExportForms is modelled as GET /export/app/{appId}/environment/{environmentName}/forms -> 200 with a required entities: FormList. So the requirement cannot be read off the model: the RECORDING is the only source, and it shows every entity of an ExportForms 200 carrying a createdAt and a modifiedAt date-time string. Only the PRESENCE and the date-time shape of those two members are the requirement; the recorded instants, and the generated form names the assertions are addressed by, are per-run values and are not part of it. Status is 200 on both sides and no error code or message is involved.

Emulator: the 200 page is served with both members absent from every exported entity. Replay reports, once per form on the page, '$.entities[name="<formName>"].createdAt: missing (expected <shaped-not-asserted>, got None)' and the same for .modifiedAt.

Why: an export is what a client checks into a project or diffs against a previous export. With no createdAt/modifiedAt the exported entities lose their provenance: a client cannot tell a freshly created form from one untouched for weeks, cannot order or age an export, and reads null where AWS hands it a timestamp — and any round-trip that re-imports an export silently drops the creation history.

Fix: the form record and its projection — StoredForm and StoredForm::to_form in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, which keeps no created_at/modified_at field for a form at all — plus the Form output schema the ExportForms page serializer walks, which today cannot emit a member the model does not declare. The ExportForms handler itself only has to report what the projection carries. The fix must be keyed on the entity-name-independent rule (EVERY exported form entity carries both timestamps), not on any recorded form name.

Relation to open issues (none of which carries this step's replay key, so replay reports this failure as owned by nothing): 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md describes the same root cause and its cause 5 names this same fixture and step, but its recorded Issue-Keys pin the per-run form names of an EARLIER run (entities[name="Sim2realContactForma934bded"] etc.), so this run's cluster — whose generated form names differ — matched none of them. The same applies to 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md, 20261209T213429Z-amplifyuibuilder-exportforms-page-projects-every-exported-form-without-createdat.md, 20261209T225940Z-amplifyuibuilder-storedform-keeps-no-timestamps-so-exported-forms-lack.md, 20261210T043226Z-amplifyuibuilder-exportforms-omits-both-form-timestamps-because-to-form.md and 20261210T084617Z-amplifyuibuilder-exportforms-named-entity-page-omits-createdat-and-modifiedat.md, all open on this same fault. One fix to StoredForm plus the Form projection closes this issue and all of those; because the cluster key embeds a per-run generated form name, this divergence will keep re-presenting as unowned until the projection itself is fixed.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, 16 fixtures replayed, 138 steps, score 59.4%).

Cluster: divergence_key service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactForm47dc0827"].createdAt,$.entities[name="Sim2realContactForm47dc0827"].modifiedAt,$.entities[name="Sim2realNoteFormcb308a2b"].createdAt,$.entities[name="Sim2realNoteFormcb308a2b"].modifiedAt — verdict mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.

detail, verbatim:
  $.entities[name="Sim2realNoteFormcb308a2b"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteFormcb308a2b"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm47dc0827"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm47dc0827"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

Expected (AWS, recorded): each ExportForms entity carries createdAt and modifiedAt as date-time strings.
Actual (emulator): each entity carries neither member.
The two form names above are per-run generated values that only say WHICH entity of the page each assertion addresses; they are not part of the requirement.

Model evidence: smithy_query query="operation" operation="ExportForms" -> output entities: FormList (required), http GET /export/app/{appId}/environment/{environmentName}/forms, code 200; smithy_query query="shape" shape="Form" -> no createdAt or modifiedAt member declared (hence 'recorded behavior only').
Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs — the StoredForm struct (around line 656) declares app_id, environment_name, id, name, form_action_type, ... and no created_at/modified_at, its doc states outright that the shape 'models no timestamps ... so none is held', and StoredForm::to_form (around line 688) builds the Form from exactly those fields.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with valid formToCreate bodies (two differently named forms) -> two 200s.
2. GET /export/app/{appId}/environment/{environmentName}/forms -> 200 with both forms in entities[].
3. Observe that no entity of the page carries createdAt or modifiedAt, where the recorded AWS response carries both date-time members on every entity.
Or: replay fixture amplifyuibuilder-export-forms-reflects-environment-set and inspect step task#4.
