Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm1270b039"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm1270b039"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormb9a3bcd3"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteFormb9a3bcd3"].modifiedAt
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: 96042de12ad5fde2c96731b5a036649e714839ca

# ExportForms named-entity page omits createdAt and modifiedAt on every exported form

> _Note: this issue was identified against the code base at commit `96042de12ad5fde2c96731b5a036649e714839ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
This issue carries ONE cause.

Cause 1 of 1: the ExportForms 200 page projects each exported form without the createdAt/modifiedAt pair the recorded wire returns, for every form on the page.

AWS: recorded behavior only. The Smithy model's Form shape declares no timestamp member at all (smithy_query query=shape shape=Form on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json lists appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator), so the requirement cannot be read off the model. The recording nevertheless shows every entity of an ExportForms 200 carrying a createdAt and a modifiedAt date-time (the instants are per-run values, so only their presence and date-time shape are the requirement, never the recorded literals). Status is 200 on both sides; no error code or message is involved.

Emulator: the 200 page is served with those two members absent from each exported entity. Replay reports, for the two forms on the page, '$.entities[name="<formName>"].createdAt: missing (expected <shaped-not-asserted>, got None)' and the same for .modifiedAt - once per exported form.

Why: an export is what a client checks into a project or diffs against a previous export; with no createdAt/modifiedAt the exported entities lose their provenance, so a client cannot tell a freshly created form from one untouched for weeks, cannot order an export by age, and sees null where AWS hands it a timestamp.

Fix: the form record and its projection - StoredForm and StoredForm::to_form in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, which keeps no created_at/modified_at for a form at all - plus the Form output schema the ExportForms page serializer walks, which today cannot emit a member the model does not declare. The ExportForms handler itself only needs to report what the projection carries.

Relation to open issues (none of which carries this step's replay key, so this failure is owned by nothing): 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md describes the same root cause and its cause 5 names this same fixture and step, but its recorded Issue-Keys pin the per-run form names of an earlier run (entities[name="Sim2realContactForma934bded"] etc.) so this run's cluster - whose generated form names are different - matched none of them. 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md, 20261209T213429Z-amplifyuibuilder-exportforms-page-projects-every-exported-form-without-createdat.md, 20261209T225940Z-amplifyuibuilder-storedform-keeps-no-timestamps-so-exported-forms-lack.md and 20261210T043226Z-amplifyuibuilder-exportforms-omits-both-form-timestamps-because-to-form.md are open issues on the same fault. One fix to StoredForm plus the Form projection closes this issue and all of those; a fixer should key the fix on the entity-name-independent rule (every exported form entity carries both timestamps) rather than on any recorded form name.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout. Cluster service=amplifyuibuilder|ExportForms|status=200->200, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1, stub_path empty, owned_by empty.

detail, verbatim:
  $.entities[name="Sim2realNoteFormb9a3bcd3"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteFormb9a3bcd3"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm1270b039"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm1270b039"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

The two form names above are per-run generated values that merely identify which entity of the page each assertion addresses; the requirement is that EVERY entity of the page carries createdAt and modifiedAt, not these names or any particular instant.

Expected (AWS, recorded): each ExportForms entity carries createdAt and modifiedAt as date-time strings.
Actual (emulator): each entity carries neither member.

Model evidence: smithy_query query=shape shape=Form -> no createdAt/modifiedAt member declared (so this is recorded behavior only). Code evidence: src/state.rs StoredForm holds no created_at/modified_at field and StoredForm::to_form sets none; the module doc of src/state.rs states outright that 'Form models no timestamps ... so none is held'.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with valid formToCreate bodies (two differently named forms) -> two 200s.
2. GET /export/app/{appId}/environment/{environmentName}/forms -> 200 with both forms in entities[].
3. Observe that no entity in the page carries createdAt or modifiedAt, where the recorded AWS response carries both date-time members on every entity.
Or: replay fixture amplifyuibuilder-export-forms-reflects-environment-set and inspect step task#4.
