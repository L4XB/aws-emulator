Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 99ae542a622648b7c6d2bc5a2cb5f3b28114be3a

# bedrock-agent-runtime: Retrieve against an ACTIVE S3-Vectors-backed knowledge base returns an empty retrievalResults list instead of the indexed chunks

> _Note: this issue was identified against the code base at commit `99ae542a622648b7c6d2bc5a2cb5f3b28114be3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Retrieve

## Description
Cause 1 of 1: Retrieve answers HTTP 200 with retrievalResults == [] for a knowledge base whose backing S3 Vectors index demonstrably holds the vectors, so the knowledge base never retrieves anything.

AWS: Smithy — Retrieve (POST /knowledgebases/{knowledgeBaseId}/retrieve) returns RetrieveResponse whose retrievalResults member is REQUIRED (target KnowledgeBaseRetrievalResults, a list), with nextToken optional and @paginated {inputToken: nextToken, outputToken: nextToken, items: retrievalResults}. Beyond the shape it is recorded behavior only: against a VECTOR knowledge base of type S3_VECTORS whose index was populated with chunks carrying AMAZON_BEDROCK_TEXT metadata, Retrieve with a retrievalQuery embeds the query with the knowledge base's own embeddingModelArn, searches the index and returns one entry per matching chunk, each with content.text equal to the stored AMAZON_BEDROCK_TEXT, ordered best-match first, and no nextToken when the whole match set fits one page. In the recording the three stored passages all come back and the passage semantically nearest the query ranks first.

Emulator: GetKnowledgeBase reports the knowledge base ACTIVE and the S3 Vectors index holds the three vectors the check put there (PutVectors/GetIndex succeeded, and the same embedding model served the InvokeModel calls that produced them), yet Retrieve returns retrievalResults == [] — an empty list, not a refusal. Because the positive control is empty, the check's later assertions (a forged nextToken answered exactly like the tokenless query, and the tokenless answer unchanged afterwards) are never reached, so the whole nextToken behaviour of Retrieve is unverified too.

Why: a client that builds a RAG flow on a knowledge base gets no context back at all — every augmented prompt is answered from an empty retrieval set, with a 200 and no error to signal anything went wrong, so the failure is silent. Any pagination logic the client wraps around nextToken is likewise never exercised.

Fix: the Retrieve handler in bedrock-agent-runtime and the path that joins a knowledge base to its storageConfiguration — it must embed retrievalQuery with the knowledge base's configured embeddingModelArn, query the configured S3 Vectors index, and project each hit's AMAZON_BEDROCK_TEXT metadata into content.text (score-ordered), rather than returning an empty list; the same handler must then answer a nextToken it never issued as the tokenless query, per the recording.

Traces: retrieve-unissued-next-token-answers-as-the-tokenless-query.

## Evidence
Expected: Retrieve returns the chunks stored in the knowledge base's index — in the recording, the three indexed passages, with the passage matching the query ranked first and no nextToken in the response.
Actual: AssertionError: Retrieve should return the three stored passages; got [] — raised at `assert texts == sorted(_PASSAGES.values())` on the positive control call `rt.retrieve(knowledgeBaseId=kb_id, retrievalQuery={"text": "which colour is the harbour lighthouse"})`.
The call returned HTTP 200 (no ClientError was raised), with retrievalResults an empty list. Preconditions all held in the emulator: create_vector_bucket/create_index/put_vectors succeeded, get_index returned the indexArn, create_knowledge_base succeeded and get_knowledge_base reported status ACTIVE, and the three chunk vectors were produced by invoke_model on amazon.titan-embed-text-v2:0 (dimension 1024, cosine).

## Steps to Reproduce
1. s3vectors: create_vector_bucket, then create_index(dataType=float32, dimension=1024, distanceMetric=cosine, nonFilterableMetadataKeys=[AMAZON_BEDROCK_TEXT, AMAZON_BEDROCK_METADATA]); read indexArn from get_index.
2. bedrock-runtime: invoke_model on amazon.titan-embed-text-v2:0 with {"inputText": <passage>, "dimensions": 1024, "normalize": true} for three distinct passages; s3vectors put_vectors with each vector and metadata {"AMAZON_BEDROCK_TEXT": <passage>}.
3. iam: create a role trusted by bedrock.amazonaws.com allowing bedrock:InvokeModel on the embedding model and the s3vectors actions on the index ARN.
4. bedrock-agent: create_knowledge_base(type=VECTOR, vectorKnowledgeBaseConfiguration.embeddingModelArn=<embedder>, storageConfiguration={type: S3_VECTORS, s3VectorsConfiguration.indexArn=<indexArn>}); poll get_knowledge_base until status == ACTIVE.
5. bedrock-agent-runtime: retrieve(knowledgeBaseId=<id>, retrievalQuery={"text": "which colour is the harbour lighthouse"}).
Expected: retrievalResults holds one entry per stored passage, content.text equal to the stored AMAZON_BEDROCK_TEXT, the semantically nearest passage first, and no nextToken. Observed: retrievalResults == [].
6. Then retrieve(...) again with nextToken set to a token the service never issued: it must answer exactly as step 5 did, with no nextToken in the response.
