Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set amplifyuibuilder-form-listing-and-tags amplifyuibuilder-form-update-list-delete amplifyuibuilder-form-create-list-export amplifyuibuilder-component-list-membership
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.createdAt
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.createdAt
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.modifiedAt
Issue-Key: amplifyuibuilder|ListForms|2xx->2xx|$.entities[*].createdAt
Issue-Key: amplifyuibuilder|ListForms|2xx->2xx|$.entities[*].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForma934bded"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForma934bded"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForme042d4b7"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForme042d4b7"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[*].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[*].modifiedAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="FooterText"].createdAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="FooterText"].modifiedAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="HeaderText"].createdAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="HeaderText"].modifiedAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[*].createdAt
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[*].modifiedAt
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# Form and component projections omit the createdAt and modifiedAt the recorded wire returns

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateForm

## Description
This bundle carries EIGHT causes that share one fault: every read projection of a FORM, and the summary projection of a COMPONENT, is built without the createdAt/modifiedAt pair the recorded service returns, so each of the eight replayed shapes comes back with those members absent. All eight must be closed before this issue is submitted.

Shared root cause. The Smithy model's Form shape declares NO timestamp member at all (smithy_query query=shape shape=Form -> appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta, labelDecorator), and neither FormSummary nor ComponentSummary declares one (smithy_query query=shape shape=FormSummary,ComponentSummary). The recorded wire nevertheless carries createdAt (and modifiedAt on every read after the create) on all of them, so this is recorded behavior only: AWS returns two date-time members the model does not publish. The emulator's store keeps no timestamps for a form at all (crate::state::StoredForm has no created_at/modified_at field, and StoredForm::to_form sets none), and the two summary projections drop the timestamps a component does keep (StoredComponent::created_at/modified_at exist but ComponentSummary carries neither).

Cause 1 of 8 - CreateForm omits createdAt.
AWS: recorded behavior only - the CreateForm 200 response carries a createdAt date-time for the form just minted (value is per-run and not asserted).
Emulator: returns the Form body with no createdAt member ($.createdAt: missing).
Why: a client that records when a form was created, or sorts forms by creation time, reads null straight out of the create response.
Fix: the form record and its projection (StoredForm plus StoredForm::to_form in src/state.rs) and the Form output schema the CreateForm serializer walks, which today cannot emit a member the model does not declare.
Traces: amplifyuibuilder-export-forms-reflects-environment-set#setup#2 (also setup#3, amplifyuibuilder-form-listing-and-tags#task#2, amplifyuibuilder-form-update-list-delete#task#3).

Cause 2 of 8 - CreateForm omits createdAt on the second recorded create path.
AWS: recorded behavior only - same as cause 1; the 200 body carries createdAt.
Emulator: $.createdAt missing. (This step's other reported key, $.id, is a per-run generated identifier and is NOT part of this issue.)
Why: same as cause 1.
Fix: same component as cause 1.
Traces: amplifyuibuilder-form-create-list-export#task#2.

Cause 3 of 8 - GetForm omits createdAt and modifiedAt.
AWS: recorded behavior only - a GetForm 200 for a live form carries both createdAt and modifiedAt date-times.
Emulator: both members absent.
Why: a client polling a form for change detection has no modifiedAt to compare, so every re-read looks unchanged.
Fix: same component as cause 1, on the GetForm read path.
Traces: amplifyuibuilder-form-create-list-export#task#3 (also amplifyuibuilder-form-update-list-delete#task#4).

Cause 4 of 8 - ListForms entries omit createdAt and modifiedAt.
AWS: recorded behavior only - each entities[] element of a ListForms 200 carries createdAt and modifiedAt even though FormSummary declares neither.
Emulator: entities[0].createdAt and entities[0].modifiedAt absent.
Why: a listing cannot be ordered or aged by the client.
Fix: StoredForm::to_summary in src/state.rs plus the FormSummary output schema.
Traces: amplifyuibuilder-form-create-list-export#task#4 (also amplifyuibuilder-form-update-list-delete#task#5).

Cause 5 of 8 - ExportForms entries omit createdAt and modifiedAt (named-entity page).
AWS: recorded behavior only - every exported Form entity carries both timestamps.
Emulator: for each exported form, entities[name=...].createdAt and .modifiedAt absent.
Why: an export is what a client checks into a project; the exported entities lose their provenance timestamps.
Fix: same projection as cause 1, reached through the ExportForms page.
Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

Cause 6 of 8 - ExportForms entries omit createdAt and modifiedAt (positional page).
AWS: recorded behavior only - as cause 5.
Emulator: entities[0].createdAt and entities[0].modifiedAt absent.
Why: as cause 5.
Fix: as cause 5.
Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#7 (also amplifyuibuilder-form-create-list-export#task#5).

Cause 7 of 8 - ListComponents entries omit createdAt and modifiedAt (named-entity page).
AWS: recorded behavior only - each ComponentSummary in a ListComponents 200 carries createdAt and modifiedAt, although the modelled ComponentSummary declares only appId, environmentName, id, name, componentType. Component itself DOES model createdAt (@required) and modifiedAt, so the data exists in the record.
Emulator: entities[name=...].createdAt and .modifiedAt absent for every listed component.
Why: a client listing components cannot tell new from stale ones.
Fix: StoredComponent::to_summary in src/state.rs plus the ComponentSummary output schema; the values are already on the record.
Traces: amplifyuibuilder-component-list-membership#task#4.

Cause 8 of 8 - ListComponents entries omit createdAt and modifiedAt (page after a delete).
AWS: recorded behavior only - as cause 7.
Emulator: entities[0].createdAt and entities[0].modifiedAt absent.
Why: as cause 7.
Fix: as cause 7.
Traces: amplifyuibuilder-component-list-membership#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch on all eight clusters, status matched (200 -> 200) in every one; only members diverged.

- CreateForm, amplifyuibuilder-export-forms-reflects-environment-set#setup#2 (4 steps affected): "$.createdAt: missing (expected '<shaped-not-asserted>', got None)".
- CreateForm, amplifyuibuilder-form-create-list-export#task#2: "$.createdAt: missing" (plus a per-run $.id, excluded).
- GetForm, amplifyuibuilder-form-create-list-export#task#3 (2 steps): "$.createdAt: missing ... $.modifiedAt: missing".
- ListForms, amplifyuibuilder-form-create-list-export#task#4 (2 steps): "$.entities[0].createdAt: missing ... $.entities[0].modifiedAt: missing".
- ExportForms, amplifyuibuilder-export-forms-reflects-environment-set#task#4: "$.entities[name=\"Sim2realNoteForme042d4b7\"].createdAt: missing ... .modifiedAt: missing" and the same pair for the second exported form.
- ExportForms, amplifyuibuilder-export-forms-reflects-environment-set#task#7 (2 steps): "$.entities[0].createdAt: missing ... $.entities[0].modifiedAt: missing".
- ListComponents, amplifyuibuilder-component-list-membership#task#4: "$.entities[name=\"HeaderText\"].createdAt: missing ... .modifiedAt: missing" and the same pair for FooterText.
- ListComponents, amplifyuibuilder-component-list-membership#task#6: "$.entities[0].createdAt: missing ... $.entities[0].modifiedAt: missing".

Model evidence: smithy_query query=shape shape=Form,FormSummary,ComponentSummary - none of the three declares createdAt or modifiedAt; Component declares createdAt (@required, timestampFormat date-time) and modifiedAt. Code evidence: src/state.rs StoredForm (no timestamp fields) and StoredForm::to_form / to_summary; StoredComponent::to_summary.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms with a valid formToCreate -> 200: body has no createdAt.
2. GET /app/{appId}/environment/{environmentName}/forms/{id} -> 200: body has no createdAt or modifiedAt.
3. GET .../forms and GET .../export/forms -> 200: no entities[].createdAt / modifiedAt.
4. POST .../components then GET .../components -> 200: no entities[].createdAt / modifiedAt.
Replay fixtures amplifyuibuilder-export-forms-reflects-environment-set, amplifyuibuilder-form-create-list-export and amplifyuibuilder-component-list-membership to see all eight clusters.
