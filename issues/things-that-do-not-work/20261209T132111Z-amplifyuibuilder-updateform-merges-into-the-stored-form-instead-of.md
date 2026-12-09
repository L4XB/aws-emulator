Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-form-update-list-delete
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-form-update-list-delete
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.dataType
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.formActionType
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.schemaVersion
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.sectionalElements
Issue-Key: amplifyuibuilder|GetForm|2xx->2xx|$.style
Issue-Related: 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# UpdateForm merges into the stored form instead of replacing it, so GetForm reports dropped members

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetForm

## Description
One cause.

AWS: recorded behavior only. The model marks Form$style, $dataType, $formActionType, $sectionalElements and $schemaVersion @required (smithy_query query=shape shape=Form), so the model alone does not state what an update does to a member it does not carry; the recorded GetForm 200 taken after an UpdateForm on that form carries createdAt and modifiedAt and carries NONE of dataType, formActionType, schemaVersion, sectionalElements or style. Hypothesis: UpdateForm REPLACES the stored form with what the update names, so a member the update did not carry is no longer part of the form and is not reported afterwards.
Emulator: GetForm after the same UpdateForm still reports the values the create stored - dataType {dataSourceType, dataTypeName}, formActionType, schemaVersion, the sectionalElements map and the style map - and omits createdAt and modifiedAt. src/state.rs documents the merge explicitly ("`UpdateForm` merges into it"), which is the behavior that leaves the pre-update members in place.
Why: a client that updates a form and re-reads it sees configuration AWS has dropped. Generated form source, and any client that renders the form from the read-back record, then carries sections, a style and a data-source binding the updated form no longer has - and conditional logic keyed on the ABSENCE of those members takes the wrong branch. The missing createdAt/modifiedAt on this read is the same fault as the form-timestamp issue filed separately for CreateForm/GetForm/ListForms/ExportForms; fixing that one covers the timestamp half of this step, but the stale members are this issue's own.
Fix: the UpdateForm handler's write into the form record and the StoredForm projection it reports through (src/state.rs StoredForm / StoredForm::to_form and the update path in src/ops/update_form.rs): a member the update does not name must not survive into the stored form.
Traces: amplifyuibuilder-form-update-list-delete#task#7.

## Evidence
Replay of trace set simparity-wire-aws-v1, GetForm, fixture amplifyuibuilder-form-update-list-delete, step task#7, verdict mismatch, status matched 200 -> 200:

  "$.createdAt: missing (expected '<shaped-not-asserted>', got None)"
  "$.modifiedAt: missing (expected '<shaped-not-asserted>', got None)"
  "$.dataType: unexpected_present (expected None, got {'dataSourceType': 'Custom', 'dataTypeName': 'Ticket'})"
  "$.formActionType: unexpected_present (expected None, got 'create')"
  "$.schemaVersion: unexpected_present (expected None, got '1.0')"
  "$.sectionalElements: unexpected_present (expected None, got {'heading': {'type': 'Heading', 'position': {'fixed': 'first'}, 'text': 'Open a ticket', 'level': 2}})"
  "$.style: unexpected_present (expected None, got {'horizontalGap': {'value': '8px'}})"

(The concrete values above are the ones the create in that fixture stored; the requirement is that members the update did not carry are gone, not these particular values.)

Code evidence: src/state.rs module docs - "`CreateForm` mints a form, `UpdateForm` merges into it, `GetForm` reports it from the single `StoredForm` record"; StoredForm::to_form (src/state.rs:688) reports every stored member and no timestamps.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms with a formToCreate carrying dataType, formActionType, schemaVersion, sectionalElements and style -> 200.
2. PATCH/POST the form's update endpoint with an updatedForm that does NOT name those members.
3. GET /app/{appId}/environment/{environmentName}/forms/{id} -> emulator still reports the pre-update dataType, formActionType, schemaVersion, sectionalElements and style (and no createdAt/modifiedAt); the recording reports none of those five.
Replay fixture amplifyuibuilder-form-update-list-delete.
