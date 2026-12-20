Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-control-catalog-list-evaluators
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-control-catalog-list-evaluators
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|ListEvaluators|2xx->2xx|$.evaluators[*]
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: 69bf34eaf6d6dcf0feca6ba9ce3b181294131f36

# ListEvaluators built-in evaluator catalog diverges from AWS in order, ids and description text

> _Note: this issue was identified against the code base at commit `69bf34eaf6d6dcf0feca6ba9ce3b181294131f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEvaluators

## Description
Cause 1 of 1: ListEvaluators serves a built-in evaluator catalog that is not the catalog AWS serves — the rows from index 3 onward are in a different order, name different evaluators at the same positions, and carry re-worded descriptions.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json) models ListEvaluators as POST /evaluators, HTTP 200, output member `evaluators` (EvaluatorSummaryList) @required, paginated on nextToken/maxResults 1..100, documented as "Lists all available evaluators, including both builtin evaluators provided by the service and custom evaluators created by the user." EvaluatorSummary requires evaluatorArn (pattern allows the account-less built-in form ^arn:aws[a-zA-Z-]*:bedrock-agentcore:::evaluator/(Builtin|ThirdParty)\.[a-zA-Z0-9._-]+$), evaluatorId, evaluatorName, evaluatorType, status, createdAt, updatedAt, with optional description (EvaluatorDescription, @length 1..200), provider, level and lockedForModification. The CONTENT of the built-in catalog is not in the model, so for the catalog itself this is recorded behavior only: the recording returns a fixed, ordered catalog of built-in evaluators (indices 0..31 are asserted) whose members carry provider=AWS, status=ACTIVE, lockedForModification=true and a specific description sentence per evaluator — e.g. position 3 is Builtin.ResponseRelevance with description "Response Quality Metric. Evaluates whether the response appropriately addresses the user's query", and position 4 is Builtin.Conciseness with description "Response Quality Metric. Evaluates whether the response is appropriately brief without missing key information". The evaluator id/name and its description sentence are fixed text of the catalog, not per-run values.

Emulator: the catalog it serves agrees only on the first three rows. From index 3 on, 29 of the recorded rows (evaluators[3] through evaluators[31]) are not served as recorded: position 3 is Builtin.ResponseRelevance but with the emulator-authored description "Response Quality Metric. Evaluates whether the agent's response addresses the request it answers", and position 4 is Builtin.Relevance ("Response Quality Metric. Evaluates whether the agent's response stays on the subject of the conversation") where AWS has Builtin.Conciseness — i.e. both the ordering and the per-evaluator description text are the emulator's own.

Why: ListEvaluators is how a client discovers which built-in evaluators exist before it references one in an evaluation or online-evaluation configuration. A client that picks an evaluator by catalog position, or that shows the service's description text to a user, or that asserts a given Builtin.* id is offered, gets a different answer from the emulator than from AWS: evaluator ids AWS offers are absent, and the prose attached to the ones that are present is not the service's.

Fix: the built-in evaluator catalog seed — the constant list of built-in EvaluatorSummary rows in crate::state for this service — and the ordering of the page assembled by services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/list_evaluators.rs. The catalog must carry AWS's full set of Builtin.* evaluators, in AWS's order, each with AWS's description sentence.

Traces: bedrock-agentcore-control-catalog-list-evaluators#task#1 (ListEvaluators, 200/200, diverging keys $.evaluators[3] .. $.evaluators[31]).

## Evidence
Expected (AWS, recorded): 200 with evaluators[3] = {evaluatorId: "Builtin.ResponseRelevance", description: "Response Quality Metric. Evaluates whether the response appropriately addresses the user's query", evaluatorType: Builtin, provider: AWS, level: TRACE, status: ACTIVE, lockedForModification: true, evaluatorArn: arn:aws:bedrock-agentcore:::evaluator/Builtin.ResponseRelevance} and evaluators[4] = {evaluatorId: "Builtin.Conciseness", description: "Response Quality Metric. Evaluates whether the response is appropriately brief without missing key information", ...}; rows asserted through evaluators[31].

Actual (emulator): 200, but evaluators[3] carries the description "Response Quality Metric. Evaluates whether the agent's response addresses the request it answers" and evaluators[4] is Builtin.Relevance ("Response Quality Metric. Evaluates whether the agent's response stays on the subject of the conversation"). The replay reports 29 diverging rows: $.evaluators[3] .. $.evaluators[31] (divergence_key service=bedrock-agentcore-control|ListEvaluators|status=200->200).

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK client for bedrock-agentcore-control at it.
2. Call ListEvaluators (POST /evaluators) with no filters.
3. Compare the returned `evaluators` list with the recorded catalog, element by element.
   Expected: AWS's full built-in catalog (>= 32 rows) in AWS's order, each Builtin.* evaluator carrying AWS's description sentence.
   Actual: the rows from index 3 onward name different evaluators at those positions and carry emulator-authored description text, so 29 of the recorded rows are not served as recorded.
