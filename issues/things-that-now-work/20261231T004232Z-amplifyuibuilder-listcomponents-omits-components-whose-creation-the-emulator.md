Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realEmpty04092d81"]
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realOverac2e3605"]
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: ce4866198497ac59887e7cd28334a2ca25947dce

# amplifyuibuilder ListComponents omits components whose creation the emulator refused

> _Note: this issue was identified against the code base at commit `ce4866198497ac59887e7cd28334a2ca25947dce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListComponents

## Description
This issue carries 1 cause.

Cause 1 of 1: ListComponents answers HTTP 200 with a listing that is missing every component whose CreateComponent the emulator refused, so the enumeration is silently short rather than erroring (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8).

AWS: Smithy (services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json) models ListComponents as GET /app/{appId}/environment/{environmentName}/components, success 200 (codeDefaulted), @readonly, @paginated (inputToken nextToken / outputToken nextToken / pageSize maxResults / items entities), errors InvalidParameterException (client, httpError 400) and InternalServerException (server, httpError 500). Its output member `entities` is @required and targets ComponentSummaryList, i.e. one ComponentSummary per component that exists in that app/environment, each carrying id, name, appId, environmentName, createdAt, modifiedAt and (when set) componentType. CreateComponent (POST on the same URI, success 200, componentToCreate bound as the @httpPayload CreateComponentData) is the only way those entities come into existence. Recorded behavior only for the preceding creates: the recording shows the AWS frontend ACCEPTS a CreateComponent whose componentToCreate.componentType is one character past ComponentType's modeled @length max of 255, and likewise accepts one whose componentType is the empty string, answering each 200 with the created Component. Consequently the recorded ListComponents for that app/environment carries a ComponentSummary for BOTH of those components. Nothing in the model makes either create a modeled refusal, so the acceptance — and hence the two-row listing — is recorded behavior only.

Emulator: the listing step itself returns HTTP 200, but $.entities contains neither component. The replay reports $.entities[name="<empty-type component>"] missing (expected a ComponentSummary with id, name, appId, environmentName, createdAt and modifiedAt, got None) and $.entities[name="<long-type component>"] missing (expected the same members plus componentType, got None). The emulator had answered both CreateComponent calls HTTP 400 from its request-validation layer, so no entity was ever stored and the read-back enumerates an app/environment the emulator believes is empty.

Why: the failure is silent at the point a client notices it. The caller gets a well-formed 200 with a @required entities list, not an error, so a client that creates components and then enumerates them — a design-source importer reconciling what it just pushed, or a CI step that lists before exporting — concludes the components do not exist and either re-creates them or reports the import as having produced nothing. Pagination makes it worse: a caller walking nextToken sees a consistent, shorter corpus and has no signal that rows were dropped at write time.

Fix: this is a state consequence, not a serialization bug in the listing itself. It belongs with CreateComponent's request-validation step in this service's validation layer (the body-member length check applied to componentToCreate.componentType), which must stop refusing what the recorded frontend admits; once the creates are admitted and the components enter state, ListComponents' handler and serializer need no separate change. The listing is the observable that proves the state is wrong.

Related but NOT covering: open issue 20261229T225532Z-amplifyuibuilder-refuses-requests-aws-accepts-modeled-length-and.md describes the same family of refusals and discusses a ListComponents consequence, but the replay reports owned_by [] for this cluster — its recorded Issue-Key entries name component names from a different run (Sim2realEmpty11844811 / Sim2realOver455f9902) rather than the names this replay exercised, so that issue does not carry this cluster's replay key and closing it would not exercise this step.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false, steps_total 234, steps_passed 201, score_pct 85.9).

Divergence cluster (verdict "mismatch", stub_path "", owned_by []):
  divergence_key: service=amplifyuibuilder|ListComponents|status=200->200|keys=$.entities[name="Sim2realEmpty04092d81"],$.entities[name="Sim2realOverac2e3605"]
  fixture_id: amplifyuibuilder-create-component-type-length-unenforced
  step_key: task#8
  operation: ListComponents, service: amplifyuibuilder
  expected_status 200 / actual_status 200
  affected_count 1 (amplifyuibuilder-create-component-type-length-unenforced#task#8)
  detail: $.entities[name="<empty-type component>"]: missing (expected {'id': <component id>, 'name': <that component's name>, 'appId': <app id>, 'environmentName': <environment name>, 'createdAt': <shaped-not-asserted>, 'modifiedAt': <shaped-not-asserted>}, got None)
           $.entities[name="<long-type component>"]: missing (expected the same members plus 'componentType': <the submitted 256-character type string>, got None)

Expected vs actual: AWS returns a 200 whose @required entities list contains one ComponentSummary per component created in that app/environment — here both of them. The emulator returns a 200 whose entities list contains neither. No status or error code differs; the whole divergence is the absent rows.

Upstream in the same fixture, steps task#4 and task#5 (CreateComponent) were answered 400 by the emulator where the recording shows 200, which is why no component exists to list. Those create steps are reported as a separate cluster.

Model evidence (smithy_query, query="operation", model_path=services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - ListComponents: GET /app/{appId}/environment/{environmentName}/components, code 200 (codeDefaulted), readonly, paginated{inputToken nextToken, outputToken nextToken, pageSize maxResults, items entities}; output entities -> ComponentSummaryList, required true; errors InvalidParameterException (400), InternalServerException (500).
  - CreateComponent: POST on the same URI, code 200 (codeDefaulted), input componentToCreate -> CreateComponentData (httpPayload, required); errors InvalidParameterException (400), ResourceConflictException (409), ServiceQuotaExceededException (402), InternalServerException (500). No modeled error corresponds to the componentType lengths the recording shows accepted.

The component names, ids and timestamps above are per-run values from this recording and are not part of the requirement; the requirement is that every component the service accepted appears in the listing.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout, then replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Observe the divergence cluster for fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8, operation ListComponents, service amplifyuibuilder.
3. By hand, against the emulator's data listener:
   a. CreateApp / create an environment so an appId and environmentName exist (fixture setup#1..task#3 do this).
   b. POST /app/<appId>/environment/<env>/components with componentToCreate.componentType set to a string one character longer than 255, all other required members well-formed. AWS answers 200 with the created Component; the emulator answers 400.
   c. POST the same URI again with componentToCreate.componentType set to the empty string. AWS answers 200; the emulator answers 400.
   d. GET /app/<appId>/environment/<env>/components.
4. Expected: HTTP 200 whose entities list carries a ComponentSummary (id, name, appId, environmentName, createdAt, modifiedAt, and componentType where set) for BOTH components created in steps 3b and 3c.
   Actual: HTTP 200 whose entities list carries neither summary.
5. Re-replay amplifyuibuilder-create-component-type-length-unenforced#task#8 and confirm both summaries are present before closing this issue.
