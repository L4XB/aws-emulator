Issue-Source: trace-sweep-divergence
Issue-Trace: wisdom-assistant-association-error-paths
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wisdom-assistant-association-error-paths
Issue-Shape-Id: com.amazonaws.wisdom#WisdomService
Issue-Key: wisdom|CreateAssistant|2xx->2xx|$.assistant.integrationConfiguration.topicIntegrationArn
Issue-Commit: 8b73e1265e2e26ae26d321c82f9379a04e3b9c71

# wisdom CreateAssistant reports a self-named streaming topic ARN that is not the assistant's recorded topicIntegrationArn

> _Note: this issue was identified against the code base at commit `8b73e1265e2e26ae26d321c82f9379a04e3b9c71`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAssistant

## Description
Cause 1 of 1: CreateAssistant answers 200 but the assistant it reports carries the wrong chat-streaming topic ARN in $.assistant.integrationConfiguration.topicIntegrationArn.

AWS: Smithy (services/service-com-amazonaws-wisdom-wisdomservice/smithy-model) models AssistantData.integrationConfiguration as AssistantIntegrationConfiguration, whose single member topicIntegrationArn (target GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$) is documented as "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages." CreateAssistant's input (clientToken, name (required), type (required), description, tags, serverSideEncryptionConfiguration) models NO member for it, so the service provisions the stream topic together with the assistant and must report the ONE topic that assistant is actually bound to — the same ARN every later read of the assistant and every later step of a workflow keyed on it resolves. HTTP 200 on success (http {POST /assistants, code 200}); no error applies here. For the concrete ARN the assistant must report, recorded behavior only: the fixture binds the assistant's streaming-topic ARN to its topic_arn variable at this step and the step's assertion compares the reported member against that binding.

Emulator: the reported member does not match that binding. The replay records, for CreateAssistant at 200 vs an expected 200, `$.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-a053c384-bf58-bd57-eea9-9c66e2541ae2')`. The expected side is still the UNRESOLVED placeholder `{{topic_arn}}`, i.e. the replay could bind no topic_arn for this assistant from the emulator's run at all, while the emulator answered an ARN of its own composition. Everything else about the response matched: the status, and every other member of AssistantData. The per-run parts of the observed value (the region label, the all-zero account id, and the uuid segment, which is this run's generated assistantId) are NOT the requirement; the requirement is that the member report the assistant's actual integrated topic, consistently with the binding the rest of the fixture resolves against.

Hypothesis: the emulator composes the topic NAME itself as "{service_name}-assistant-{assistant_id}" (services/common/src/assistant_streaming_topic.rs, topic_name) using this service's ARN namespace, provisions it over the in-process Amazon SNS callback and writes back whatever ARN that hop answered (services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs, the provision call and the second critical section). Either that name/ARN is not the topic identity the recorded assistant exposes, or the provisioned topic is not discoverable as the assistant's topic by the subsequent steps, which is why the fixture's topic_arn never binds.

Why: a client that reads topicIntegrationArn in order to subscribe to the assistant's chat-message stream, or that correlates an assistant with the SNS topic it already holds for it, gets an ARN that does not identify that assistant's stream. Any later call keyed on the value (subscribe, publish, tag, or a second read expected to agree with the create) is made against the wrong topic, so the chat-streaming integration cannot be exercised end to end even though the create looks successful.

Fix: the CreateAssistant handler's state/provisioning path for this member — the shared streaming-topic provisioning in services/common/src/assistant_streaming_topic.rs and the ARN written onto the assistant record in services/service-com-amazonaws-wisdom-wisdomservice/src/ops/create_assistant.rs — so the topic the assistant reports is the topic it is actually integrated with and is the same ARN every later read and dependent step resolves. No open issue covers this: the only wisdom issue on file (20261109T223435Z-cloudformation-wisdom-...) is about CloudFormation not registering AWS::Wisdom::* resource types.

Traces: wisdom-assistant-association-error-paths#setup#1 (CreateAssistant, verdict mismatch, 200 vs 200, cluster size 1).

## Evidence
Fixture wisdom-assistant-association-error-paths, step setup#1, operation CreateAssistant, verdict mismatch.
Expected status 200; actual status 200.
Divergence detail (verbatim from replay): $.assistant.integrationConfiguration.topicIntegrationArn: value_mismatch (expected '{{topic_arn}}', got 'arn:aws:sns:us-west-2:000000000000:wisdom-assistant-a053c384-bf58-bd57-eea9-9c66e2541ae2')
Divergence key: service=wisdom|CreateAssistant|status=200->200|keys=$.assistant.integrationConfiguration.topicIntegrationArn
Expected: topicIntegrationArn equal to the assistant's recorded streaming-topic ARN, which the fixture binds as topic_arn and reuses in its later steps.
Actual: an ARN the emulator composed for a topic it named itself, arn:aws:sns:<region>:<account>:wisdom-assistant-<assistantId>; the fixture's topic_arn binding was never satisfied (the expectation remained the unresolved placeholder).
Model citation: Smithy AssistantIntegrationConfiguration.topicIntegrationArn — GenericArn, @length 1..2048, @pattern ^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$, doc "The Amazon Resource Name (ARN) of the integrated Amazon SNS topic used for streaming chat messages."; CreateAssistant input models no member for it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture wisdom-assistant-association-error-paths and stop at step setup#1 (POST /assistants, CreateAssistant, with the fixture's name/type).
3. Read $.assistant.integrationConfiguration.topicIntegrationArn in the 200 response.
4. Compare it with the assistant streaming-topic ARN the fixture binds as topic_arn (and which its following assistant-association steps resolve against): the emulator answers an ARN for a topic it named itself (<service>-assistant-<assistantId>) instead, so the comparison fails while the status matches.
