Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent-runtime.retrieve-unissued-next-token-answers-as-the-tokenless-query
Issue-Key: bedrock-agent-runtime.retrieve-unissued-next-token-answers-as-the-tokenless-query|run#29|AssertionError|assert texts == sorted(_PASSAGES.values()), (
Issue-Finder-Service: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService
Issue-Trace-Services: com.amazonaws.bedrockagentruntime#AmazonBedrockAgentRunTimeService com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 99ae542a622648b7c6d2bc5a2cb5f3b28114be3a

# bedrock-agent-runtime Retrieve answers an empty 200 for an S3_VECTORS knowledge base whose bound index holds caller-written vectors (AMAZON_BEDROCK_TEXT only)

> _Note: this issue was identified against the code base at commit `99ae542a622648b7c6d2bc5a2cb5f3b28114be3a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Retrieve

## Description
Cause 1 of 1: Retrieve silently drops every vector of the knowledge base's bound S3 Vectors index that was written through the s3vectors data plane rather than by an emulated Bedrock ingestion, and reports the result as an empty success. Failing check: bedrock-agent-runtime.retrieve-unissued-next-token-answers-as-the-tokenless-query.

AWS: Retrieve (POST /knowledgebases/{knowledgeBaseId}/retrieve, 200) is modelled with a required output member `retrievalResults` (Smithy: Retrieve input knowledgeBaseId/retrievalQuery required, nextToken @length 1..2048 @pattern ^\S*$; output retrievalResults required, nextToken optional; errors AccessDeniedException 403, DependencyFailedException 424, ResourceNotFoundException 404, ValidationException 400). For a VECTOR knowledge base whose storageConfiguration.type is S3_VECTORS and whose s3VectorsConfiguration names an existing index, AWS supports an index the customer populated themselves: the documented requirement on such an index is only that AMAZON_BEDROCK_TEXT and AMAZON_BEDROCK_METADATA are declared non-filterable metadata keys, AMAZON_BEDROCK_TEXT carrying the chunk text. A Retrieve against such a knowledge base embeds the query with the knowledge base's own embeddingModelArn, performs the nearest-neighbour query against that index, and returns one KnowledgeBaseRetrievalResult per matching vector with content.type TEXT and content.text taken from that vector's AMAZON_BEDROCK_TEXT metadata, ranked most-relevant-first (the passage about the subject of the question first), with no nextToken when the whole answer fits one page. The model says nothing further about which vectors of a bound index are eligible; recorded behavior: all three stored passages come back.

Emulator: the same call returns HTTP 200 with `retrievalResults: []`. The knowledge base is created and reaches ACTIVE, the index exists and holds three vectors written with s3vectors PutVectors (each carrying metadata AMAZON_BEDROCK_TEXT = the passage), and the query is the token-less positive control — yet nothing is reported. The emulator's own state module states the rule it enforces: `knowledge_base_retrieval` documents that "A vector a caller wrote into a bound index themselves carries none of those fields: it is not a chunk of this knowledge base, so no retrieval reports it", and `chunk_of` requires BOTH the chunk-text key and a resolvable location (AMAZON_BEDROCK_SOURCE_URI, or the document-id key for a custom data source) before a candidate becomes a result; a vector carrying only AMAZON_BEDROCK_TEXT yields None and is skipped by `page_of_chunks`. The result is an empty success for a non-empty index, which the handler's own doc comment says must never happen ("and never an empty success").

Why: this is the documented bring-your-own-S3-Vectors-index path. A client that populates an index, binds a knowledge base to it and queries it gets an empty answer indistinguishable from "nothing has been ingested" — no error, no nextToken, nothing to retry — so RAG application code built against the emulator silently retrieves no context and generates answers from nothing, and the divergence only surfaces against real AWS. It also hides the rest of this operation's contract from any such knowledge base: pagination behavior (a nextToken the service never issued must be answered exactly as the token-less query, every result and no nextToken of its own) and the relevance ordering can never be observed.

Fix: the retrieval state the Retrieve handler reads — the eligibility rule in the bound-index read, which must accept a vector of the bound index that carries the chunk-text metadata key alone: the text is the content, the location/documentId members are reported only when the vector carries the provenance keys rather than being a precondition for reporting the chunk at all. The ranking for such an index must also be the nearest-neighbour order of the vectors actually stored in it, computed against a query vector built the way those vectors were built (the knowledge base's embeddingModelArn via bedrock-runtime InvokeModel), not a term-frequency vector, so the passage matching the question ranks first; and the answer must carry no nextToken when it fits one page.

Traces: failing check bedrock-agent-runtime.retrieve-unissued-next-token-answers-as-the-tokenless-query, asserting at its positive control (check line 142-144: "Retrieve should return the three stored passages; got []"), then at line 148 that the lighthouse passage ranks first, at line 153 that a forged nextToken answer carries no nextToken and at line 155 that it equals the token-less answer. Emulator code: services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/src/state/knowledge_base_retrieval.rs lines 43-44 (the stated rule), 691-717 (`chunk_of`), 728-747 (`location_of`), 608-637 (`page_of_chunks`); services/service-com-amazonaws-bedrockagentruntime-amazonbedrockagentruntimeservice/src/ops/retrieve.rs lines 289-327.

## Evidence
Expected (AWS): Retrieve(knowledgeBaseId=<kb>, retrievalQuery={'text': 'which colour is the harbour lighthouse'}) -> 200 with three retrievalResults, content.type 'TEXT' and content.text equal to the three passages stored in the bound S3 Vectors index under the AMAZON_BEDROCK_TEXT metadata key, ordered most-relevant-first (the lighthouse passage first), score in [0,1], and NO nextToken in the response. The same request carrying a nextToken the service never issued is answered identically (same results, no nextToken), not refused.

Actual (emulator): 200 with retrievalResults == [] — AssertionError: "Retrieve should return the three stored passages; got []". The knowledge base was created with storageConfiguration {type: S3_VECTORS, s3VectorsConfiguration: {indexArn: <index>}} and polled to status ACTIVE; the index was created with metadataConfiguration.nonFilterableMetadataKeys = [AMAZON_BEDROCK_TEXT, AMAZON_BEDROCK_METADATA] and populated with three 1024-dim vectors via s3vectors PutVectors, each with metadata {AMAZON_BEDROCK_TEXT: <passage>}. No error, no nextToken, empty list.

Root cause in the checkout: knowledge_base_retrieval.rs::chunk_of returns None unless the vector carries a location key (AMAZON_BEDROCK_SOURCE_URI or the ingestion document-id key) in addition to the chunk-text key, so caller-written vectors are skipped by page_of_chunks and the page comes back empty.

## Steps to Reproduce
1. s3vectors: CreateVectorBucket, then CreateIndex(dataType=float32, dimension=1024, distanceMetric=cosine, metadataConfiguration.nonFilterableMetadataKeys=[AMAZON_BEDROCK_TEXT, AMAZON_BEDROCK_METADATA]); GetIndex for its indexArn.
2. bedrock-runtime: InvokeModel on amazon.titan-embed-text-v2:0 for three short passages; s3vectors PutVectors writing the three vectors into the index, each with metadata {"AMAZON_BEDROCK_TEXT": <that passage>} and no other metadata key.
3. iam: create a role trusted by bedrock.amazonaws.com with bedrock:InvokeModel on the embedding model and s3vectors Put/Get/Query/DeleteVectors + GetIndex on the index.
4. bedrock-agent: CreateKnowledgeBase(knowledgeBaseConfiguration={type: VECTOR, vectorKnowledgeBaseConfiguration:{embeddingModelArn: <titan embed v2>}}, storageConfiguration={type: S3_VECTORS, s3VectorsConfiguration:{indexArn: <index>}}, roleArn=<role>); poll GetKnowledgeBase until status ACTIVE.
5. bedrock-agent-runtime: Retrieve(knowledgeBaseId=<kb>, retrievalQuery={"text": "which colour is the harbour lighthouse"}).
   -> AWS: 200 with the three passages, the lighthouse one first, no nextToken.
   -> Emulator: 200 with retrievalResults == [].
6. Repeat step 5 with nextToken set to a well-formed token the service never issued (e.g. 'cGFnZS10d28' + 'x'*28): AWS answers exactly as step 5 with no nextToken of its own; this leg is unreachable while step 5 is empty.
