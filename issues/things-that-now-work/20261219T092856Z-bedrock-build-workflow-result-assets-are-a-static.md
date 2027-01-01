Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-automated-reasoning-import-build-assets-and-annotations
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-automated-reasoning-import-build-assets-and-annotations bedrock-automated-reasoning-scenarios-and-test-results bedrock-reasoning-policy-import-build-lifecycle bedrock-reasoning-policy-refine-annotations reasoning-policy-rename-variable-name-length
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.assetManifest.entries[*]
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyDefinition.rules[*].alternateExpression
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyDefinition.rules[*].expression
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.qualityReport.disjointRuleSets[*]
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyScenarios.policyScenarios[*]
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyDefinition.rules[*]
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyDefinition.variables[name="breakfastIncluded"]
Issue-Key: bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|2xx->2xx|$.buildWorkflowAssets.policyDefinition.variables[*]
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3

# bedrock build-workflow result assets are a static template, not projected from the policy (6 causes)

> _Note: this issue was identified against the code base at commit `9d25d24a3bf21a7ad72aaa7e730b9d1a7538d3c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflowResultAssets

## Description
Six net-new causes on bedrock GetAutomatedReasoningPolicyBuildWorkflowResultAssets. They share one root fault: the operation answers 200 with assets assembled from a fixed template keyed off the asset type, instead of projecting them from the policy definition, the annotations applied to it, and the analysis the build workflow actually performed. Every cause below is a separate asset type / separate recorded step and must be closed on its own.

Cause 1 of 6 - ASSET_MANIFEST entries are typed-only and incomplete. Fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#5 (cluster also covers bedrock-automated-reasoning-scenarios-and-test-results#task#4).
  AWS: Smithy (services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice) binds GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets, returning the union AutomatedReasoningPolicyBuildResultAssets; for assetType=ASSET_MANIFEST the member is AutomatedReasoningPolicyBuildResultAssetManifest with a @required `entries` list of AutomatedReasoningPolicyBuildResultAssetManifestEntry {assetType (@required, enum BUILD_LOG|QUALITY_REPORT|POLICY_DEFINITION|GENERATED_TEST_CASES|POLICY_SCENARIOS|FIDELITY_REPORT|ASSET_MANIFEST|SOURCE_DOCUMENT), assetName, assetId}; the entry doc says assetName is "A human-readable name for the asset" and assetId is the id "to use when requesting specific assets through the API". The manifest's membership is recorded behavior only: the recording returns one entry per artifact the workflow actually produced, each carrying the artifact's file name in assetName (the recorded run lists BUILD_LOG/mutation_log.json, POLICY_DEFINITION/policy.json, QUALITY_REPORT/quality_report.json, in assetName order).
  Emulator: returns fewer entries than the workflow produced, each carrying assetType alone with assetName and assetId absent, and in a different order (the recorded step expects 3 entries, the emulator serves 2 - QUALITY_REPORT then POLICY_DEFINITION - with no BUILD_LOG entry and no names).
  Why: the manifest is the catalog a client walks to discover which assets exist and what id to pass back as assetId. With no assetName and a short entry list, a client cannot name or fetch the artifacts the build produced, and a BUILD_LOG retrieval it should be able to discover is invisible.
  Fix: the ASSET_MANIFEST branch of the handler - build the manifest from the build workflow's recorded asset state (one entry per produced artifact, with its name and id) instead of emitting a constant typed list.
  Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#5, bedrock-automated-reasoning-scenarios-and-test-results#task#4.

Cause 2 of 6 - rule alternateExpression duplicates the formal expression, and expression loses its formatting. Fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#6 (cluster also covers bedrock-reasoning-policy-import-build-lifecycle#task#4).
  AWS: Smithy AutomatedReasoningPolicyDefinitionRule.expression is "The formal logic expression of the rule" and .alternateExpression is "The human-readable form of the rule expression, often in natural language or simplified notation". The recorded POLICY_DEFINITION asset accordingly carries two DIFFERENT renderings per rule: a pretty-printed formal expression (multi-line, with newline plus indentation at each nested operand) and a natural-language sentence (e.g. the recorded implication rule renders as the sentence form "if <var> is true, then <var> is equal to <value>").
  Emulator: emits the same single-line S-expression in both members, so alternateExpression is a verbatim copy of expression and expression's line breaks/indentation are gone.
  Why: a console or client that shows users the human-readable rule shows raw formal logic instead, and nothing in the response ever carries the natural-language form the API promises.
  Fix: the POLICY_DEFINITION projection - render alternateExpression as the natural-language form of the rule and keep the formal expression's pretty-printed layout.
  Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#6, bedrock-reasoning-policy-import-build-lifecycle#task#4.

Cause 3 of 6 - qualityReport.disjointRuleSets is always empty. Fixture bedrock-automated-reasoning-import-build-assets-and-annotations, step task#7.
  AWS: Smithy AutomatedReasoningPolicyDefinitionQualityReport.disjointRuleSets is @required ("Groups of rules that operate on completely separate sets of variables"), each AutomatedReasoningPolicyDisjointRuleSet carrying @required `variables` and `rules`. The recording returns one disjoint set per group of rules sharing a variable set (the recorded policy yields one set naming its rule id and the two variables that rule uses).
  Emulator: serves the quality report with disjointRuleSets absent/empty for a policy whose rules do partition into a disjoint set.
  Why: the quality report exists to tell a policy author that their policy addresses unrelated concerns; an always-empty disjointRuleSets reports a clean policy regardless of its contents, so authors never see the finding.
  Fix: the QUALITY_REPORT branch - compute disjointRuleSets (and the other report members) from the policy definition's rules and variables rather than emitting a constant report.
  Traces: bedrock-automated-reasoning-import-build-assets-and-annotations#task#7.

Cause 4 of 6 - POLICY_SCENARIOS returns one echoed rule instead of the enumerated scenarios. Fixture bedrock-automated-reasoning-scenarios-and-test-results, step task#5.
  AWS: Smithy AutomatedReasoningPolicyScenario requires expression, alternateExpression, expectedResult (enum AutomatedReasoningCheckResult: VALID|INVALID|SATISFIABLE|IMPOSSIBLE|TRANSLATION_AMBIGUOUS|TOO_COMPLEX|NO_TRANSLATION) and ruleIds. Recorded behavior: the scenario generator enumerates one scenario per satisfying assignment of the rule's variables - each expression a conjunction of concrete variable assignments, each alternateExpression the natural-language form of that assignment, and each expectedResult SATISFIABLE (the recorded single-rule policy yields three such scenarios).
  Emulator: returns exactly one scenario whose expression and alternateExpression are both the rule's own implication expression copied verbatim, with expectedResult VALID.
  Why: scenarios are what a client replays to validate a policy. One echoed rule marked VALID is not a test suite: the assignments that would exercise the rule are never produced, and the enum value reported is the wrong member of AutomatedReasoningCheckResult.
  Fix: the POLICY_SCENARIOS branch - generate scenarios by enumerating variable assignments over the policy's rules, with SATISFIABLE results and the per-scenario natural-language rendering.
  Traces: bedrock-automated-reasoning-scenarios-and-test-results#task#5.

Cause 5 of 6 - annotations that ADD a rule and a variable are not reflected in the policy-definition asset. Fixture bedrock-reasoning-policy-refine-annotations, step task#5.
  AWS: recorded behavior - after a refine build workflow whose annotations add a rule and the variable it references, the POLICY_DEFINITION asset contains every rule and every variable the accumulated annotations define (the recorded run shows the pre-existing rule plus the added implication rule, and the added BOOL variable with its description).
  Emulator: serves only the rules and variables the policy had before the annotations were applied - the added rule and the added variable are absent from the asset (and the surviving rule shows the Cause 2 alternateExpression copy).
  Why: a client that applies annotations and then reads the build result sees its own edits silently dropped, so the policy it believes it built is not the policy the service reports.
  Fix: the POLICY_DEFINITION projection and the build-workflow state behind it - apply accumulated ADD annotations to the definition the asset is projected from.
  Traces: bedrock-reasoning-policy-refine-annotations#task#5.

Cause 6 of 6 - a variable-rename annotation is not applied to the policy-definition asset. Fixture reasoning-policy-rename-variable-name-length, step task#6.
  AWS: recorded behavior - an UPDATE/rename annotation changes AutomatedReasoningPolicyDefinitionVariable.name (@required, length 1-64, pattern ^\\p{L}[\\p{L}\\p{M}0-9_]*( [\\p{L}\\p{M}0-9_]+)*$); the asset read after the build reports the variable under its NEW name and every rule expression referencing it is rewritten to the new name.
  Emulator: reports the variable under its ORIGINAL name and leaves the rule expressions referencing the original name, so the rename is lost even though the mutation was accepted.
  Why: renaming a variable at the length boundary is exactly the case a client verifies by reading the asset back; the emulator confirms a rename it did not perform, so the client's model of the policy and the service's diverge permanently.
  Fix: the POLICY_DEFINITION projection and the build-workflow state - apply rename annotations to the variable and to every expression that references it.
  Traces: reasoning-policy-rename-variable-name-length#task#6.

Related but not covering these: open issue 20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md covers build-workflow validation/progression/ARN handling, 20261218T052550Z-bedrock-getautomatedreasoningpolicynextscenario-scenario-exhaustion-refusal-text-and-generated.md covers the NextScenario payload, and 20261217T172103Z-bedrock-getautomatedreasoningpolicytestresult-never-evaluates-the-test-case-every-finding.md covers test results. None of them carries the replay key for any of the six steps above (the replay reports them unowned), so they are filed here.

## Evidence
All six causes replay at HTTP 200 (expected 200, actual 200); only the body diverges. Replay detail, verbatim:

Cause 1 - bedrock-automated-reasoning-import-build-assets-and-annotations#task#5 (affected 2):
  $.buildWorkflowAssets.assetManifest.entries[0]: missing (expected {'assetId': None, 'assetName': 'mutation_log.json', 'assetType': 'BUILD_LOG'}, got {'assetType': 'QUALITY_REPORT'})
  $.buildWorkflowAssets.assetManifest.entries[1]: missing (expected {'assetId': None, 'assetName': 'policy.json', 'assetType': 'POLICY_DEFINITION'}, got {'assetType': 'POLICY_DEFINITION'})
  $.buildWorkflowAssets.assetManifest.entries[2]: missing (expected {'assetId': None, 'assetName': 'quality_report.json', 'assetType': 'QUALITY_REPORT'}, got None)
  divergence_key: service=bedrock|GetAutomatedReasoningPolicyBuildWorkflowResultAssets|status=200->200|keys=$.buildWorkflowAssets.assetManifest.entries[0..2]

Cause 2 - bedrock-automated-reasoning-import-build-assets-and-annotations#task#6 (affected 2):
  $.buildWorkflowAssets.policyDefinition.rules[0].alternateExpression: expected 'if attendeesOverFour is true, then bookedRoom is equal to LARGE', got '(=> attendeesOverFour (= bookedRoom LARGE))'
  $.buildWorkflowAssets.policyDefinition.rules[0].expression: expected '(=> attendeesOverFour\n    (= bookedRoom LARGE))', got '(=> attendeesOverFour (= bookedRoom LARGE))'

Cause 3 - bedrock-automated-reasoning-import-build-assets-and-annotations#task#7:
  $.buildWorkflowAssets.qualityReport.disjointRuleSets[0]: missing (expected {'rules': ['RULEROOMS001'], 'variables': ['bookedRoom', 'attendeesOverFour']}, got None)

Cause 4 - bedrock-automated-reasoning-scenarios-and-test-results#task#5:
  $.buildWorkflowAssets.policyScenarios.policyScenarios[0]: expected {'expression': '(and (= isOverdue false) (= lateFeeCharged true))', 'alternateExpression': 'isOverdue is false and lateFeeCharged is true', 'expectedResult': 'SATISFIABLE', 'ruleIds': ['RULEINVOICE1']}, got {'expression': '(=> isOverdue lateFeeCharged)', 'alternateExpression': '(=> isOverdue lateFeeCharged)', 'expectedResult': 'VALID', 'ruleIds': ['RULEINVOICE1']}
  $.buildWorkflowAssets.policyScenarios.policyScenarios[1]: missing (expected the '(and (= isOverdue true) (= lateFeeCharged true))' scenario, got None)
  $.buildWorkflowAssets.policyScenarios.policyScenarios[2]: missing (expected the '(and (= isOverdue false) (= lateFeeCharged false))' scenario, got None)

Cause 5 - bedrock-reasoning-policy-refine-annotations#task#5:
  $.buildWorkflowAssets.policyDefinition.rules[1]: missing (expected {'id': '<shaped-not-asserted>', 'expression': '(=> (>= nightsBooked 7)\n    breakfastIncluded)', 'alternateExpression': 'if nightsBooked is at least 7, then breakfastIncluded is true'}, got None)
  $.buildWorkflowAssets.policyDefinition.variables[name="breakfastIncluded"]: missing (expected {'name': 'breakfastIncluded', 'type': 'BOOL', 'description': 'Whether the booking includes breakfast.'}, got None)
  $.buildWorkflowAssets.policyDefinition.rules[0]: alternateExpression expected 'nightsBooked is at least 1', got '(>= nightsBooked 1)'

Cause 6 - reasoning-policy-rename-variable-name-length#task#6:
  $.buildWorkflowAssets.policyDefinition.variables[0]: expected {'name': 'grossWeightInWholeKilogramsAsDeclaredOnTheShippingManifestLabels', 'type': 'INT', 'description': 'Gross weight of the parcel in whole kilograms.'}, got {'name': 'parcelWeight', 'type': 'INT', 'description': 'Gross weight of the parcel in whole kilograms.'}
  $.buildWorkflowAssets.policyDefinition.rules[0].expression / .alternateExpression: still reference the pre-rename variable name

The diverging values are policy content and asset structure, not per-run values: no host, port, request id or clock reading is involved. Asset ids and rule ids are asserted only as shapes ('<shaped-not-asserted>' / None) where they are generated.

## Steps to Reproduce
1. Boot the emulator.
2. Cause 1: replay fixture bedrock-automated-reasoning-import-build-assets-and-annotations to step task#5 - create/import a policy, run a build workflow, then GET /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/result-assets?assetType=ASSET_MANIFEST. Observe entries carry assetType only, with no assetName/assetId and fewer entries than artifacts produced.
3. Cause 2: same fixture, step task#6 - request assetType=POLICY_DEFINITION. Observe alternateExpression is a verbatim copy of expression and expression is single-line.
4. Cause 3: same fixture, step task#7 - request assetType=QUALITY_REPORT. Observe disjointRuleSets is empty for a policy whose rules form one disjoint set.
5. Cause 4: replay bedrock-automated-reasoning-scenarios-and-test-results to step task#5 - request assetType=POLICY_SCENARIOS. Observe a single scenario echoing the rule expression with expectedResult VALID instead of the enumerated SATISFIABLE scenarios.
6. Cause 5: replay bedrock-reasoning-policy-refine-annotations to step task#5 - apply annotations that add a rule and a variable, run the refine build, then read POLICY_DEFINITION. Observe the added rule and variable are absent.
7. Cause 6: replay reasoning-policy-rename-variable-name-length to step task#6 - rename a variable to a 64-character name, run the build, then read POLICY_DEFINITION. Observe the variable still carries its old name and the rule expressions still reference it.
