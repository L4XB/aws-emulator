Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent-runtime.retrieve-and-generate-starts-with-filter-on-s3-vectors-rejected
Issue-Shape-Id: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Key: bedrock-agent-runtime.retrieve-and-generate-starts-with-filter-on-s3-vectors-rejected|run#25|AssertionError|assert message.startswith(lead) and message.endswith(trail), (
Issue-Finder-Service: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Trace-Services: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Commit: 18a34f650edc7216f196c20136343ed4ecc0a154

# bedrock-agent-runtime RetrieveAndGenerate: the startsWith-on-S3-Vectors refusal message is emulator-authored instead of the relayed vector-store refusal

> _Note: this issue was identified against the code base at commit `18a34f650edc7216f196c20136343ed4ecc0a154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RetrieveAndGenerate

## Description
One net-new cause on bedrock-agent-runtime.

Cause 1 of 1: RetrieveAndGenerate refuses a `startsWith` metadata filter against a knowledge base stored in S3 Vectors with the right error class but the wrong message — the emulator writes its own sentence instead of relaying the vector store's refusal in AWS's wrapped form.

AWS: Smithy (services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/smithy-model/com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice.json): RetrieveAndGenerate POST /retrieveAndGenerate; the retrieval filter union `RetrievalFilter` has member `startsWith` (target FilterAttribute) whose own documentation states "This filter is currently only supported for Amazon OpenSearch Serverless vector stores."; the refusal is the modelled `ValidationException` (@error client, @httpError 400, single member `message`). The model does not state the message text, so for the text this is recorded behavior only: AWS answers HTTP 400 / code `ValidationException` with the inner vector-store refusal wrapped in the SDK's service-detail suffix:
  STARTS_WITH operation type is not supported for S3 Vectors (Service: BedrockAgentRuntime, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)
Fixed text of this class: `STARTS_WITH operation type is not supported for S3 Vectors (Service: BedrockAgentRuntime, Status Code: 400, Request ID: `, then `) (SDK Attempt Count: 1)`. The ONLY variable part is the request id — a UUID minted for that inner call, different on every run and therefore not itself a requirement; the literal uuid any single recording shows must not be copied. Note the operation is refused at the filter-operator level (the operator is named in upper-snake form, STARTS_WITH, as the vector store names it), and the refusal is a relayed inner-service error, which is why it carries the Service/Status Code/Request ID/SDK Attempt Count tail.

Emulator: answers HTTP 400 with code `ValidationException` (the class and status are correct) but with an emulator-authored sentence: 'The startsWith filter is only supported for Amazon OpenSearch Serverless vector stores. Update the filter then retry your request.' It is a paraphrase of the API doc sentence; it does not name the operator as STARTS_WITH, does not say "is not supported for S3 Vectors", and carries no relayed Service/Status Code/Request ID/SDK Attempt Count tail at all. The legal neighbour in the same check passes: an `equals` filter on the same metadata key is served and correctly grounds the answer in only the matching document, so only the refusal text diverges.

Why: the error message is the actionable half of the refusal. A client, snapshot test or support tool that matches AWS's sentence — or that parses the relayed request id out of the wrapped tail in order to correlate the failure with the inner vector-store call when opening a case — finds neither the sentence nor the request id. A caller that branches on the unsupported-operator name (STARTS_WITH) to rewrite the filter for an S3 Vectors store sees a message that never names it, so the automatic remediation path does not fire, and a human reading the emulator's text is told a rule about OpenSearch Serverless rather than being told which operator the addressed store rejected.

Fix: the RetrieveAndGenerate handler's retrieval-filter validation for S3_VECTORS-backed knowledge bases (the layer that decides a filter operator is unsupported by the configured vector store) and the error rendering it uses — it must produce the relayed refusal text with the operator named in the store's vocabulary and wrapped in the Service/Status Code/Request ID/SDK Attempt Count suffix, with a freshly minted UUID request id per call, rather than an emulator-written sentence. The same relay applies to the sibling Retrieve operation, which takes the same RetrievalFilter union, so the wording belongs in the shared filter-support check rather than in this one handler.

No open bedrock-agent-runtime issue covers this. 20261230T105038Z-bedrock-agent-runtime-3-causes-validationexception-responses-diverge.md also concerns ValidationException text on this service, but its three causes are an ARN executionIdentifier answered 404 on GetExecutionFlowSnapshot, an over-length flowAliasIdentifier constraint sentence, and the enum value-set ORDER in a rerankingModelType message — none is the store-unsupported-filter-operator relay. 20261129T065013Z-bedrock-agent-runtime-rerank-relevancescore-values-diverge-from.md is about Rerank scores.

Traces: bedrock-agent-runtime.retrieve-and-generate-starts-with-filter-on-s3-vectors-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 216/217 passed (99.5%), 1 mismatched, 0 errored, 0 skipped, bootstrap_signal=false. bedrock-agent-runtime 165/166 (99%), 1 failed. The single failure:

[mismatch] bedrock-agent-runtime.retrieve-and-generate-starts-with-filter-on-s3-vectors-rejected
  check_bedrock_agent_runtime_retrieve_and_generate_starts_with_filter_on_s3_vectors_rejected.py line 375:
  AssertionError: startsWith on an S3 Vectors knowledge base answered 'The startsWith filter is only supported for Amazon OpenSearch Serverless vector stores. Update the filter then retry your request.'

The check asserts, after a successful setup (S3 source bucket with two per-crew documents plus sidecar metadata, an S3 Vectors vector bucket and float32/cosine index at dimension 1024, a Bedrock service role, a VECTOR knowledge base with S3_VECTORS storage, and one ingestion job that COMPLETEs with numberOfNewDocumentsIndexed == 2):
  - error code == 'ValidationException'  -> PASSES (the emulator returns this code)
  - message.startswith('STARTS_WITH operation type is not supported for S3 Vectors (Service: BedrockAgentRuntime, Status Code: 400, Request ID: ')  -> FAILS
  - message.endswith(') (SDK Attempt Count: 1)')  -> FAILS
  - the text between lead and trail matches ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ (a per-call UUID, not a fixed value) -> not reached

Expected (AWS, per the recording the check encodes):
  HTTP 400, code ValidationException, message
  "STARTS_WITH operation type is not supported for S3 Vectors (Service: BedrockAgentRuntime, Status Code: 400, Request ID: <uuid>) (SDK Attempt Count: 1)"
Actual (emulator):
  HTTP 400, code ValidationException, message
  "The startsWith filter is only supported for Amazon OpenSearch Serverless vector stores. Update the filter then retry your request."

The immediately preceding assertion in the same check — that an `equals` filter on the same metadata key is answered and cites only the matching document's s3Location.uri, with only that crew's activation phrase in the generated text — passed, so retrieval, filtering and citation on the S3 Vectors store are correct; only the unsupported-operator refusal text diverges.

Model evidence (smithy_query, services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/smithy-model/com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice.json):
  RetrievalFilter: union, sensitive; member startsWith -> FilterAttribute, doc: "...This filter is currently only supported for Amazon OpenSearch Serverless vector stores."; the union is used by Retrieve.filter and RetrieveAndGenerate.filter.
  ValidationException: @error client, @httpError 400, member message -> NonBlankString (pattern ^[\s\S]*$).

## Steps to Reproduce
Prerequisite: boot the emulator built from this checkout and replay the behavioral check bedrock-agent-runtime.retrieve-and-generate-starts-with-filter-on-s3-vectors-rejected.

1. Create an S3 bucket holding two text documents, each with a `<key>.metadata.json` sidecar setting metadataAttributes.team (e.g. 'north-ridge' and 'south-ridge').
2. Create an S3 Vectors vector bucket and a float32 / cosine index of dimension 1024 with nonFilterableMetadataKeys=[AMAZON_BEDROCK_TEXT]; create an IAM role Bedrock can assume with read on the bucket, bedrock:InvokeModel on amazon.titan-embed-text-v2:0, and the s3vectors actions on the index.
3. bedrock-agent CreateKnowledgeBase with type VECTOR, the titan embedding model, and storageConfiguration type S3_VECTORS pointing at that vector bucket/index; wait for ACTIVE. Add an S3 data source over the bucket, StartIngestionJob and wait for COMPLETE (2 new documents indexed).
4. Call bedrock-agent-runtime RetrieveAndGenerate against that knowledge base with retrievalConfiguration.vectorSearchConfiguration.filter = {"equals": {"key": "team", "value": "north-ridge"}} — this is served correctly today (control leg).
5. Call the same RetrieveAndGenerate with filter = {"startsWith": {"key": "team", "value": "north"}}.
6. Observe HTTP 400 ValidationException with message 'The startsWith filter is only supported for Amazon OpenSearch Serverless vector stores. Update the filter then retry your request.'
7. AWS answers HTTP 400 ValidationException with 'STARTS_WITH operation type is not supported for S3 Vectors (Service: BedrockAgentRuntime, Status Code: 400, Request ID: <a UUID minted for that inner call>) (SDK Attempt Count: 1)' — everything outside the request id is fixed text for this error class.
