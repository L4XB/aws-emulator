Issue-Source: trace-sweep-divergence
Issue-Trace: qconnect-ai-agent-guardrail-identifier-grammar
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: qconnect-ai-agent-guardrail-identifier-grammar qconnect-ai-agent-lifecycle
Issue-Shape-Id: com.amazonaws.qconnect#WisdomService
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].aiAgentArn
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].aiAgentId
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[*].configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="ANSWER_RECOMMENDATION"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="CASE_SUMMARIZATION"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="EMAIL_GENERATIVE_ANSWER"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="EMAIL_OVERVIEW"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="EMAIL_RESPONSE"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="MANUAL_SEARCH"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="NOTE_TAKING"]
Issue-Key: wisdom|ListAIAgents|2xx->2xx|$.aiAgentSummaries[name="SELF_SERVICE"]
Issue-Finder-Service: com.amazonaws.qconnect#WisdomService
Issue-Trace-Services: com.amazonaws.qconnect#WisdomService
Issue-Commit: c481986595ca7c4e049964f1080f15287a077437

# wisdom: ListAIAgents returns built-in SYSTEM-origin AI agents that the recorded listing does not contain

> _Note: this issue was identified against the code base at commit `c481986595ca7c4e049964f1080f15287a077437`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAIAgents

## Description
Three causes, all on ListAIAgents (GET /assistants/{assistantId}/aiagents), in which the emulator's aiAgentSummaries list carries the nine built-in SYSTEM-origin AI agents (ANSWER_RECOMMENDATION, EMAIL_GENERATIVE_ANSWER, SELF_SERVICE, MANUAL_SEARCH, NOTE_TAKING, CASE_SUMMARIZATION, EMAIL_OVERVIEW, EMAIL_RESPONSE, ...) that the recorded response for the same request does not contain at all. The surplus entries are not merely extra data: aiAgentSummaries is an ordered list, so the customer-origin agent that should be element [0] is pushed down the list and every positional read of the projection resolves to a SYSTEM agent instead. Cause 2 shows the second-order effect on the customer agent's own configuration projection.

Cause 1 of 3: ListAIAgents lists the SYSTEM built-ins on an assistant that has no customer agent (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#6).
  AWS: Smithy model (services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json) ListAIAgents -> GET /assistants/{assistantId}/aiagents, output aiAgentSummaries @required AIAgentSummaryList, plus the httpQuery member `origin` targeting the enum Origin [SYSTEM, CUSTOMER]; AIAgentSummary.origin is documented as 'SYSTEM for a default AI Agent created by Q in Connect or CUSTOMER for an AI Agent created by calling AI Agent creation APIs'. The model does not state which origins a given listing request returns, so this is recorded behavior only: for this step AWS answers HTTP 200 with aiAgentSummaries containing NO element whatsoever - no SYSTEM-origin default agent appears in the projection for this request.
  Emulator: HTTP 200, but aiAgentSummaries[0..8] are present - nine SYSTEM-origin default agents (origin 'SYSTEM', visibilityStatus 'PUBLISHED', status 'ACTIVE', one per AIAgentType, each with an empty per-type configuration object), all reported as `extra (expected None, ...)`.
  Why: a client that enumerates its AI agents to decide what exists - to render a picker, to assert a clean assistant before provisioning, or to iterate and delete - sees nine agents AWS does not report for the same call. Count-based and index-based logic is wrong on the first call, and a cleanup loop walks resources that do not exist at AWS.
  Fix: the ListAIAgents handler's projection/filtering step - the listing must return the same origin set AWS returns for the request (honour the `origin` httpQuery member rather than unconditionally emitting the seeded SYSTEM defaults); it belongs with whatever seeds the default agents into assistant state.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#6.

Cause 2 of 3: the same surplus shifts the customer agent out of position, and its answerGenerationAIGuardrailId is absent from the projection (fixture qconnect-ai-agent-guardrail-identifier-grammar, step task#8).
  AWS: recorded behavior - HTTP 200 whose aiAgentSummaries holds exactly one element, the CUSTOMER-origin MANUAL_SEARCH agent, with origin 'CUSTOMER', visibilityStatus 'SAVED', status 'ACTIVE', tags {}, aiAgentArn 'arn:aws:wisdom:<region>:<account>:ai-agent/<assistantId>/<aiAgentId>' and configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId equal to the qualified guardrail id the create call supplied (Smithy: ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier, pattern '^[a-f0-9]{8}-...(:[A-Z0-9_$]+){0,1}$', i.e. the ':<QUALIFIER>' suffix is carried through verbatim). The recorded element's modifiedTime is shaped-but-not-asserted, so its format is not at issue here.
  Emulator: HTTP 200 with the SYSTEM built-ins occupying the head of the list, so element [0] is the ANSWER_RECOMMENDATION default: aiAgentId and aiAgentArn mismatch, name/type/origin/visibilityStatus are the default agent's, and configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId reads None where the recording has the qualified guardrail id. Hypothesis: the guardrail-id difference is a consequence of the positional shift (the element compared is a SYSTEM agent that has answerRecommendationAIAgentConfiguration instead), so after the listing is filtered the fixer must re-replay this step and confirm the CUSTOMER agent's manualSearchAIAgentConfiguration round-trips the qualified guardrail id rather than dropping the qualifier or the member.
  Why: a client resolving 'my agent' from the listing reads a SYSTEM default's id and ARN, then issues subsequent calls against the wrong resource; one reading the configuration to verify its guardrail binding sees no guardrail at all.
  Fix: the ListAIAgents handler's projection/filtering step as in Cause 1, then the CreateAIAgent/ListAIAgents configuration projection for the MANUAL_SEARCH guardrail member.
  Traces: qconnect-ai-agent-guardrail-identifier-grammar#task#8.

Cause 3 of 3: the same surplus appears on the AI-agent lifecycle flow (fixture qconnect-ai-agent-lifecycle, step task#3).
  AWS: recorded behavior - HTTP 200 whose aiAgentSummaries contains no SYSTEM-origin default agent; every one of the eight defaults the emulator emits is reported `extra (expected None, ...)`, matched by name (ANSWER_RECOMMENDATION, CASE_SUMMARIZATION, EMAIL_GENERATIVE_ANSWER, EMAIL_OVERVIEW, EMAIL_RESPONSE, MANUAL_SEARCH, NOTE_TAKING, SELF_SERVICE).
  Emulator: HTTP 200 with those eight SYSTEM-origin summaries present (origin 'SYSTEM', visibilityStatus 'PUBLISHED', status 'ACTIVE', empty per-type configuration).
  Why: the divergence is not specific to one fixture's assistant - any lifecycle flow that creates, lists and then deletes agents is off by the whole default set on every list call, so create/list/delete assertions never line up.
  Fix: same component as Cause 1 - the ListAIAgents handler's origin projection/filtering over assistant state.
  Traces: qconnect-ai-agent-lifecycle#task#3.

No open issue covers these. The open wisdom issues concern message-template checksums/channel/attributeTypes, ListMessageTemplates channel and timestamp format, CreateMessageTemplateVersion's 409, UpdateContent's revisionId refusal, and the six wrong-status-class refusals (20261229T145751Z-wisdom-six-requests-are-graded-against-the-wrong.md, which owns CreateAIAgent step task#5 of the same fixture) - none of them touch the ListAIAgents projection.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator_up true; /__admin/health 200, data listener accepting). 302 steps, 255 passed, 41 mismatched; three mismatch clusters with no owning issue, all service 'wisdom', all operation ListAIAgents, all expected_status 200 / actual_status 200:

Cause 1 - qconnect-ai-agent-guardrail-identifier-grammar#task#6:
  $.aiAgentSummaries[0]: extra (expected None, got {'name': 'ANSWER_RECOMMENDATION', ..., 'origin': 'SYSTEM', 'visibilityStatus': 'PUBLISHED', 'status': 'ACTIVE', 'configuration': {'answerRecommendationAIAgentConfiguration': {}}})
  $.aiAgentSummaries[1]: extra (expected None, got {'name': 'EMAIL_GENERATIVE_ANSWER', ... 'origin': 'SYSTEM' ...})
  $.aiAgentSummaries[2]: extra (expected None, got {'name': 'SELF_SERVICE', ... 'origin': 'SYSTEM' ...})
  ... divergence_key lists $.aiAgentSummaries[0] through [8] - nine surplus elements.
  (the assistant ids, agent ids, ARNs and epoch modifiedTime values in the payload are this run's values; the requirement is that no SYSTEM-origin element is present.)

Cause 2 - qconnect-ai-agent-guardrail-identifier-grammar#task#8:
  $.aiAgentSummaries[0].aiAgentId: value_mismatch (expected the created CUSTOMER agent's id, got the ANSWER_RECOMMENDATION default's id)
  $.aiAgentSummaries[0].aiAgentArn: value_mismatch (expected 'arn:aws:wisdom:<region>:<account>:ai-agent/<assistantId>/<created agent id>', got the default agent's ARN)
  $.aiAgentSummaries[0].configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId: value_mismatch (expected the qualified guardrail id '<uuid>:1', got None)
  $.aiAgentSummaries[0]: extra - expected element {'name': 'sim2real-probe-qconnect-agent-<suffix>', 'type': 'MANUAL_SEARCH', 'origin': 'CUSTOMER', 'visibilityStatus': 'SAVED', 'status': 'ACTIVE', 'tags': {}, 'configuration': {'manualSearchAIAgentConfiguration': {'answerGenerationAIGuardrailId': '<uuid>:1'}}, 'modifiedTime': '<shaped-not-asserted>'}; got the ANSWER_RECOMMENDATION default
  $.aiAgentSummaries[1] .. [7]: extra (the remaining SYSTEM defaults)

Cause 3 - qconnect-ai-agent-lifecycle#task#3:
  $.aiAgentSummaries[name="ANSWER_RECOMMENDATION"]: extra (expected None, got the SYSTEM default)
  $.aiAgentSummaries[name="EMAIL_GENERATIVE_ANSWER"]: extra (expected None, ...)
  $.aiAgentSummaries[name="SELF_SERVICE"]: extra (expected None, ...)
  divergence_key additionally lists name="CASE_SUMMARIZATION", "EMAIL_OVERVIEW", "EMAIL_RESPONSE", "MANUAL_SEARCH", "NOTE_TAKING" - eight surplus elements.

Model evidence (smithy_query on services/service-com-amazonaws-qconnect-wisdomservice/smithy-model/com-amazonaws-qconnect-wisdomservice.json): ListAIAgents GET /assistants/{assistantId}/aiagents, output.aiAgentSummaries @required AIAgentSummaryList, paginated on nextToken/maxResults, input member `origin` bound as httpQuery 'origin' targeting Origin [SYSTEM, CUSTOMER]; AIAgentSummary.origin documented SYSTEM = Q in Connect default agent, CUSTOMER = created via the AI Agent creation APIs; ManualSearchAIAgentConfiguration.answerGenerationAIGuardrailId targets UuidWithQualifier.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus() against the built emulator.
2. Cause 1: fixture qconnect-ai-agent-guardrail-identifier-grammar step task#6 - GET /assistants/{assistantId}/aiagents as the fixture issues it; the emulator returns nine SYSTEM-origin summaries where the recording returns none.
3. Cause 2: same fixture, step task#8 - repeat the listing after a CUSTOMER MANUAL_SEARCH agent exists; compare aiAgentSummaries[0] (the emulator yields the ANSWER_RECOMMENDATION default instead of the created agent) and check that configuration.manualSearchAIAgentConfiguration.answerGenerationAIGuardrailId carries the qualified guardrail id.
4. Cause 3: fixture qconnect-ai-agent-lifecycle step task#3 - list the assistant's agents during the create/list/delete flow; the emulator returns the eight SYSTEM defaults the recording does not list.
5. For each, diff the emulator's aiAgentSummaries against the recorded list element by element, ignoring per-run ids, ARNs and timestamps.
