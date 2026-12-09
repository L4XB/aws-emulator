Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-slot-and-slot-type-listing
Issue-Step: task#16
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-slot-and-slot-type-listing lex-models-v2-test-execution-sort-and-id-bounds lex-models-v2-test-execution-result-surfaces-refusals
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListSlotTypes|4xx->4xx|$.message
Issue-Key: lexv2-models|ListTestExecutions|4xx->4xx|$.message
Issue-Key: lexv2-models|ListTestExecutionResultItems|4xx->4xx|$.message
Issue-Key: lexv2-models|ListTestExecutions|4xx->4xx|$.Message
Issue-Key: lexv2-models|ListTestExecutions|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# lexv2-models ValidationException bodies print enum value sets in the wrong order and re-word the integer-coercion failure

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTestExecutions

## Description
Four divergence clusters, 4 causes. Each step was correctly refused with HTTP 400, but the body's message text diverges from AWS's: three print the enum value set in a different order and one replaces AWS's deserialization sentence with the emulator's own.

AWS's enum-constraint message has the fixed form "<N> validation error detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]" — the count, the member path and the offending member come from the request, and the bracketed value list is a fixed property of the enum. The emulator prints that list in the order the Smithy model declares the enum's members; AWS prints a different, stable order for each of these three enums (recorded behavior only — the order is not expressed in the model, only the membership is). The list order is part of the message, so the message is wrong even though the membership is right.

Cause 1 of 4: ListSlotTypes rejects a bad filter name with the value set in the wrong order.
AWS: Smithy SlotTypeFilterName enum = [SlotTypeName, ExternalSourceType]; the recorded refusal prints "...Member must satisfy enum value set: [ExternalSourceType, SlotTypeName]" for a filters list whose second entry carries an unknown name.
Emulator: the same 400 with the list printed as "[SlotTypeName, ExternalSourceType]" (model declaration order).
Why: SDKs and test suites surface this sentence verbatim and operators diff it against AWS; a client that parses the bracketed list to offer the legal values presents them in an order AWS never emits, and exact-match assertions on the refusal fail.
Fix: the enum-constraint message formatter used by the lexmodelsv2 request validators — emit AWS's per-enum ordering rather than the model's member order.
Traces: lex-models-v2-slot-and-slot-type-listing#task#16.

Cause 2 of 4: ListTestExecutions rejects a bad sortBy.attribute with the value set in the wrong order.
AWS: Smithy TestExecutionSortAttribute enum = [TestSetName, CreationDateTime]; the recorded refusal prints "Value at 'sortBy.attribute' failed to satisfy constraint: Member must satisfy enum value set: [CreationDateTime, TestSetName]".
Emulator: "[TestSetName, CreationDateTime]".
Why and Fix: as cause 1.
Traces: lex-models-v2-test-execution-sort-and-id-bounds#task#2 (the cluster also covers task#3 of the same fixture).

Cause 3 of 4: ListTestExecutionResultItems rejects a bad resultFilterBy.resultTypeFilter with the value set in the wrong order.
AWS: Smithy TestResultTypeFilter enum = [OverallTestResults, ConversationLevelTestResults, IntentClassificationTestResults, SlotResolutionTestResults, UtteranceLevelResults]; the recorded refusal prints "[IntentClassificationTestResults, UtteranceLevelResults, ConversationLevelTestResults, OverallTestResults, SlotResolutionTestResults]".
Emulator: the model's declaration order.
Why and Fix: as cause 1.
Traces: lex-models-v2-test-execution-result-surfaces-refusals#task#5.

Cause 4 of 4: a non-numeric maxResults is reported as the emulator's JSON-coercion text under ValidationException.
AWS: Smithy ListTestExecutions.maxResults targets MaxResults (integer, range 1..1000). A request whose maxResults is a JSON string fails in protocol deserialization before any constraint check: AWS answers 400 with the body member "Message" (capital M) holding the fixed sentence "STRING_VALUE can not be converted to an Integer" and an x-amzn-errortype that is NOT ValidationException (the recording does not assert the header's exact value, only that it is not the ValidationException the emulator sends). The sentence has no variable part — "STRING_VALUE" is literal text, not the submitted value.
Emulator: 400 with "Message": "expected number, got string" and x-amzn-errortype: ValidationException, i.e. its own serializer-level wording promoted to the service's modeled validation error.
Why: a client cannot tell a malformed request body from a request that violated a modeled constraint — the two have different remediations (fix the serializer vs. fix the value), and retry logic keyed on ValidationException misclassifies a protocol error.
Fix: the JSON deserializer for integer members in the lexmodelsv2 crate's protocol layer — emit AWS's deserialization error class and sentence instead of raising a ValidationException with internal text.
Traces: lex-models-v2-test-execution-sort-and-id-bounds#task#5.

No open issue carries these causes. 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md covers ListTestExecutions' unsupported-sortBy acceptance (a different step of a different fixture, excluded here as owned) and DeleteCustomVocabulary only.

## Evidence
Replay of simparity-wire-aws-v1; all four steps answered 400 -> 400 (cause 4's header class also diverges).

Cause 1 — lex-models-v2-slot-and-slot-type-listing task#16 ListSlotTypes: "$.message: value_mismatch (expected \"1 validation error detected: Value at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [ExternalSourceType, SlotTypeName]\", got \"1 validation error detected: Value at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [SlotTypeName, ExternalSourceType]\")". Fixed text: "1 validation error detected: Value at '" + path + "' failed to satisfy constraint: Member must satisfy enum value set: [" + values + "]"; variable parts: the count and the member path 'filters.1.member.name' (from the request's filter index).

Cause 2 — lex-models-v2-test-execution-sort-and-id-bounds task#2 (and task#3) ListTestExecutions: expected "...Value at 'sortBy.attribute' failed to satisfy constraint: Member must satisfy enum value set: [CreationDateTime, TestSetName]"; got "...[TestSetName, CreationDateTime]".

Cause 3 — lex-models-v2-test-execution-result-surfaces-refusals task#5 ListTestExecutionResultItems: expected "...Value at 'resultFilterBy.resultTypeFilter' failed to satisfy constraint: Member must satisfy enum value set: [IntentClassificationTestResults, UtteranceLevelResults, ConversationLevelTestResults, OverallTestResults, SlotResolutionTestResults]"; got "...[OverallTestResults, ConversationLevelTestResults, IntentClassificationTestResults, SlotResolutionTestResults, UtteranceLevelResults]".

Cause 4 — lex-models-v2-test-execution-sort-and-id-bounds task#5 ListTestExecutions: "$.Message: value_mismatch (expected 'STRING_VALUE can not be converted to an Integer', got 'expected number, got string')" and "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')".

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): SlotTypeFilterName = [SlotTypeName, ExternalSourceType]; TestExecutionSortAttribute = [TestSetName, CreationDateTime]; TestResultTypeFilter = [OverallTestResults, ConversationLevelTestResults, IntentClassificationTestResults, SlotResolutionTestResults, UtteranceLevelResults]; ListTestExecutions.maxResults -> MaxResults integer range 1..1000; ValidationException httpError 400 on all three operations. The declared member order matches the emulator's output exactly in all three cases, which is why the formatter must not use it.

## Steps to Reproduce
Cause 1: ListSlotTypes(botId, "DRAFT", localeId, filters=[{name:"SlotTypeName",values:[...],operator:"CO"},{name:"NotAFilter",values:[...],operator:"EQ"}]) -> expect 400 with "...Value at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy enum value set: [ExternalSourceType, SlotTypeName]".
Cause 2: ListTestExecutions(sortBy={attribute:"NotAnAttribute", order:"Ascending"}) -> expect the set printed as [CreationDateTime, TestSetName].
Cause 3: ListTestExecutionResultItems(testExecutionId, resultFilterBy={resultTypeFilter:"NotAType"}) -> expect the set printed as [IntentClassificationTestResults, UtteranceLevelResults, ConversationLevelTestResults, OverallTestResults, SlotResolutionTestResults].
Cause 4: POST /testexecutions with a body whose maxResults is the JSON string "ten" -> expect 400, body member "Message" == "STRING_VALUE can not be converted to an Integer", and an x-amzn-errortype that is not ValidationException.
