Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-collaboration-change-request-listing
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-collaboration-change-request-listing cleanrooms-collaboration-update-and-member-status-listing cleanrooms-membership-update-and-leave cleanrooms-schema-analysis-rule-read cleanrooms-batch-get-collaboration-analysis-template-found-and-missing cleanrooms-batch-get-schema-found-missing-and-removed
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|ListCollaborationChangeRequests|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|ListCollaborationChangeRequests|4xx->4xx|$.message
Issue-Key: cleanrooms|ListCollaborations|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|ListCollaborations|4xx->4xx|$.message
Issue-Key: cleanrooms|UpdateMembership|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|UpdateMembership|4xx->4xx|$.message
Issue-Key: cleanrooms|GetSchemaAnalysisRule|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|GetSchemaAnalysisRule|4xx->4xx|$.message
Issue-Key: cleanrooms|BatchGetCollaborationAnalysisTemplate|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|BatchGetCollaborationAnalysisTemplate|4xx->4xx|$.message
Issue-Key: cleanrooms|BatchGetSchema|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|BatchGetSchema|4xx->4xx|$.message
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# cleanrooms ValidationException fieldList text re-words AWS enum and list-length constraints (6 causes)

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCollaborationChangeRequests

## Description
Clean Rooms refuses constraint violations with the right status (400) and the right error class (ValidationException), but the emulator writes its own sentence into both `$.message` and `$.fieldList[0].message`. Two templates are wrong, across six operations. This issue bundles SIX causes; all six must be closed.

For every cause below the requirement is the same shape of sentence. AWS's enum template is, with fixed text exactly as written and only the quoted value and the member name taken from the request:
  fieldList[0].message = "Value '<value>' at '<memberName>' failed to satisfy constraint: Member is not a valid entry in the enum value set"
  message = "The following request parameter is invalid: <that same sentence>."
AWS does NOT enumerate the permitted enum values in the message. The emulator instead appends its own clause "Member must satisfy enum value set: [ ... ]" with the modeled value list, which is both different text and a disclosure AWS does not make.

AWS's collection-length template is:
  fieldList[0].message = "Value '<renderedValue>' at '<memberName>' failed to satisfy constraint: Member must have length greater than or equal to <min>"
  message = "The following request parameter is invalid: <that same sentence>."
where `<renderedValue>` is the offending collection rendered as its literal JSON form — an empty list renders as `[]`. The emulator renders a count summary (`0 items`) instead.

Cause 1 of 6: ListCollaborationChangeRequests, `status` query member.
  AWS: Smithy: ListCollaborationChangeRequests input member `status` targets an enum; error ValidationException (httpError 400). Recorded response: 400 with fieldList[0].message "Value 'FINISHED' at 'status' failed to satisfy constraint: Member is not a valid entry in the enum value set" and message that sentence wrapped in "The following request parameter is invalid: ... .". Fixed text: everything except the quoted value (from the request's `status`) and the member name `status`.
  Emulator: same status/class, but "... failed to satisfy constraint: Member must satisfy enum value set: [PENDING, APPROVED, CANCELLED, DENIED, COMMITTED]" in both fields.
  Why: a client matching or logging the refusal sentence (or asserting AWS does not leak the admissible set) sees text AWS never emits.
  Fix: the shared ValidationException enum-constraint message builder used by this operation's input validation.
  Traces: cleanrooms-collaboration-change-request-listing#task#7 (ListCollaborationChangeRequests).

Cause 2 of 6: ListCollaborations, `memberStatus` query member — same enum template defect; emulator emits "Member must satisfy enum value set: [INVITED, ACTIVE]" where AWS emits "Member is not a valid entry in the enum value set".
  AWS: Smithy: ListCollaborations input member `memberStatus` targets an enum; error ValidationException (400). Recorded 400 message as in the template above.
  Emulator: value-set clause substituted.
  Why: as cause 1.
  Fix: same message builder, reached from ListCollaborations validation.
  Traces: cleanrooms-collaboration-update-and-member-status-listing#task#8.

Cause 3 of 6: UpdateMembership, `queryLogStatus` body member — emulator emits "Member must satisfy enum value set: [ENABLED, DISABLED]".
  AWS: Smithy: UpdateMembership input `queryLogStatus` targets MembershipQueryLogStatus (enum); error ValidationException (400). Recorded 400 uses the enum template above.
  Emulator: value-set clause substituted.
  Why: as cause 1.
  Fix: same builder, reached from UpdateMembership validation.
  Traces: cleanrooms-membership-update-and-leave#task#8.

Cause 4 of 6: GetSchemaAnalysisRule, `type` path member — emulator emits "Member must satisfy enum value set: [AGGREGATION, LIST, CUSTOM, ID_MAPPING_TABLE]".
  AWS: Smithy: GetSchemaAnalysisRule input `type` is an httpLabel targeting an analysis-rule-type enum; error ValidationException (400). Recorded 400 uses the enum template above.
  Emulator: value-set clause substituted.
  Why: as cause 1.
  Fix: same builder, reached from GetSchemaAnalysisRule validation.
  Traces: cleanrooms-schema-analysis-rule-read#task#14.

Cause 5 of 6: BatchGetCollaborationAnalysisTemplate, `analysisTemplateArns` minimum length.
  AWS: Smithy: the list member has a minimum length of 1; error ValidationException (400). Recorded 400 renders the offending collection as its JSON literal: "Value '[]' at 'analysisTemplateArns' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text is the whole sentence except the rendered value, the member name and the limit.
  Emulator: renders "Value '0 items' at 'analysisTemplateArns' ..." in both `$.message` and `$.fieldList[0].message`.
  Why: a client that parses or asserts on the offending value gets a human-readable count instead of the JSON value AWS echoes.
  Fix: the value-rendering helper of the length-constraint message builder (collections must render as JSON, not as a count).
  Traces: cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#task#6.

Cause 6 of 6: BatchGetSchema, `names` minimum length — same `0 items` vs `[]` rendering defect.
  AWS: Smithy: BatchGetSchema input `names` list has minimum length 1; error ValidationException (400). Recorded 400: "Value '[]' at 'names' failed to satisfy constraint: Member must have length greater than or equal to 1".
  Emulator: "Value '0 items' at 'names' ...".
  Why: as cause 5.
  Fix: same value-rendering helper, reached from BatchGetSchema validation.
  Traces: cleanrooms-batch-get-schema-found-missing-and-removed#task#11.

Related but NOT covering these: the resolved issue "cleanrooms ValidationException omits reason and fieldList and uses generic validation wording" added the envelope; the per-constraint sentence text is still wrong.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout, all six steps 400 -> 400 with a diverging body:

1) cleanrooms-collaboration-change-request-listing#task#7 ListCollaborationChangeRequests
   expected $.fieldList[0].message: "Value 'FINISHED' at 'status' failed to satisfy constraint: Member is not a valid entry in the enum value set"
   actual:                          "Value 'FINISHED' at 'status' failed to satisfy constraint: Member must satisfy enum value set: [PENDING, APPROVED, CANCELLED, DENIED, COMMITTED]"
   (same divergence in $.message, wrapped as "The following request parameter is invalid: ... .")

2) cleanrooms-collaboration-update-and-member-status-listing#task#8 ListCollaborations
   expected: "Value 'LEFT' at 'memberStatus' failed to satisfy constraint: Member is not a valid entry in the enum value set"
   actual:   "... Member must satisfy enum value set: [INVITED, ACTIVE]"

3) cleanrooms-membership-update-and-leave#task#8 UpdateMembership
   expected: "Value 'VERBOSE' at 'queryLogStatus' failed to satisfy constraint: Member is not a valid entry in the enum value set"
   actual:   "... Member must satisfy enum value set: [ENABLED, DISABLED]"

4) cleanrooms-schema-analysis-rule-read#task#14 GetSchemaAnalysisRule
   expected: "Value 'LISTING' at 'type' failed to satisfy constraint: Member is not a valid entry in the enum value set"
   actual:   "... Member must satisfy enum value set: [AGGREGATION, LIST, CUSTOM, ID_MAPPING_TABLE]"

5) cleanrooms-batch-get-collaboration-analysis-template-found-and-missing#task#6 BatchGetCollaborationAnalysisTemplate
   expected: "Value '[]' at 'analysisTemplateArns' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual:   "Value '0 items' at 'analysisTemplateArns' failed to satisfy constraint: Member must have length greater than or equal to 1"

6) cleanrooms-batch-get-schema-found-missing-and-removed#task#11 BatchGetSchema
   expected: "Value '[]' at 'names' failed to satisfy constraint: Member must have length greater than or equal to 1"
   actual:   "Value '0 items' at 'names' failed to satisfy constraint: Member must have length greater than or equal to 1"

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: GET /collaborations/.../changeRequests?status=FINISHED (a value outside the modeled enum) and compare $.message and $.fieldList[0].message against the fixture.
3. Cause 2: GET /collaborations?memberStatus=LEFT.
4. Cause 3: PATCH /memberships/{id} with queryLogStatus=VERBOSE.
5. Cause 4: GET /collaborations/{id}/schemas/{name}/analysisRule/{type} with type=LISTING.
6. Cause 5: POST /collaborations/{id}/batch-analysistemplates with analysisTemplateArns=[].
7. Cause 6: POST /collaborations/{id}/batch-schema with names=[].
In every case the status (400) and class (ValidationException) match; only the sentence text diverges.
