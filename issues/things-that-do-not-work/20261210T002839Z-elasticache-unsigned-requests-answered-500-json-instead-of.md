Issue-Source: trace-sweep-divergence
Issue-Trace: create-serverless-cache-unsigned-request-refused
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-serverless-cache-unsigned-request-refused modify-serverless-cache-unsigned-request-refused
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|CreateServerlessCache|4xx->5xx|$.ErrorResponse
Issue-Key: elasticache|CreateServerlessCache|4xx->5xx|$headers.content-type
Issue-Key: elasticache|CreateServerlessCache|4xx->5xx|status
Issue-Key: elasticache|ModifyServerlessCache|4xx->5xx|$.ErrorResponse
Issue-Key: elasticache|ModifyServerlessCache|4xx->5xx|$headers.content-type
Issue-Key: elasticache|ModifyServerlessCache|4xx->5xx|status
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# ElastiCache unsigned requests answered 500 JSON instead of 403 MissingAuthenticationToken XML

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServerlessCache

## Description
Two net-new wire causes with one shared fault: an ElastiCache request that carries no SigV4 Authorization header is not refused as an authentication fault. Instead of the service's 403 `MissingAuthenticationToken` XML error, the emulator answers HTTP 500 with Content-Type application/x-amz-json-1.1 and no XML ErrorResponse at all — i.e. the unsigned request falls through to a server-side failure, and the response is serialized in the wrong protocol. Both causes must be closed before this issue is submitted.

Cause 1 of 2: CreateServerlessCache with no Authorization header.
AWS: Smithy: the ElastiCache service (com.amazonaws.elasticache#AmazonElastiCacheV9, apiVersion 2015-02-02) uses protocol `awsQuery` with authSchemes [sigv4] (sigv4Name elasticache) and xmlNamespace http://elasticache.amazonaws.com/doc/2015-02-02/; CreateServerlessCache has no @optionalAuth override, so auth is required. The service-level missing-credentials refusal is not a per-operation modeled error — recorded behavior: an unsigned POST is refused with HTTP 403, Content-Type text/xml, and an XML body whose ErrorResponse carries Error/Type = 'Sender', Error/Code = 'MissingAuthenticationToken' and Error/Message = 'Request is missing Authentication Token' (all three are fixed text), plus a RequestId element (a per-run value, not a requirement). The request is never dispatched to the operation.
Emulator: HTTP 500 with Content-Type application/x-amz-json-1.1 and no ErrorResponse element; the recorded XML ErrorResponse is entirely absent from the actual body.
Why: a 500 is a retryable server fault to every AWS SDK, so an unauthenticated client retries (with backoff, then gives up) instead of being told immediately that its credentials are missing; a client parsing an awsQuery service's error body also cannot read a JSON 1.1 payload, so it surfaces a protocol/parse failure rather than MissingAuthenticationToken. Any test or tool that asserts an unsigned call is rejected with 403 sees a server error instead.
Fix: the request authentication gate in front of the elasticache awsQuery dispatcher — a request with no Authorization header must short-circuit to the 403 MissingAuthenticationToken XML error (text/xml, ErrorResponse/Error with Type Sender) before any handler runs, and the service's error serializer must emit XML, not application/x-amz-json-1.1, for this refusal.
Traces: create-serverless-cache-unsigned-request-refused#task#1.

Cause 2 of 2: ModifyServerlessCache with no Authorization header — the same fault on a second operation, confirming it is the shared auth/serialization path rather than one handler.
AWS: Smithy: ModifyServerlessCache, same service, same awsQuery protocol and sigv4 requirement, no @optionalAuth. Recorded behavior: HTTP 403, Content-Type text/xml, ErrorResponse/Error with Type 'Sender', Code 'MissingAuthenticationToken', Message 'Request is missing Authentication Token'.
Emulator: HTTP 500, Content-Type application/x-amz-json-1.1, no ErrorResponse.
Why: as Cause 1.
Fix: same component as Cause 1 — the shared auth gate / error serializer, verified on ModifyServerlessCache too.
Traces: modify-serverless-cache-unsigned-request-refused#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the booted emulator, service elasticache:

Cause 1 — create-serverless-cache-unsigned-request-refused#task#1: status expected 403, got 500; $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'MissingAuthenticationToken', 'Message': 'Request is missing Authentication Token'}, 'RequestId': '<per-run id>'}, got None; $headers.content-type expected 'text/xml', got 'application/x-amz-json-1.1'. (The recorded RequestId is a per-run value and is not part of the requirement; the status, the content type and the Error Type/Code/Message are.)

Cause 2 — modify-serverless-cache-unsigned-request-refused#task#1: status expected 403, got 500; $.ErrorResponse missing — expected {'Error': {'Type': 'Sender', 'Code': 'MissingAuthenticationToken', 'Message': 'Request is missing Authentication Token'}, 'RequestId': '<per-run id>'}, got None; $headers.content-type expected 'text/xml', got 'application/x-amz-json-1.1'.

## Steps to Reproduce
Boot the emulator from this checkout and replay the elasticache wire fixtures (replay_wire_corpus, trace set simparity-wire-aws-v1).

Cause 1: POST to the elasticache data endpoint with body Action=CreateServerlessCache&Version=2015-02-02&ServerlessCacheName=<any>&Engine=valkey and NO Authorization header. Expect HTTP 403, Content-Type text/xml, and an ErrorResponse whose Error has Type=Sender, Code=MissingAuthenticationToken, Message='Request is missing Authentication Token'. The emulator answers HTTP 500 with application/x-amz-json-1.1. Replay create-serverless-cache-unsigned-request-refused#task#1.

Cause 2: the same unsigned POST with Action=ModifyServerlessCache&Version=2015-02-02&ServerlessCacheName=<any>. Same expectation. Replay modify-serverless-cache-unsigned-request-refused#task#1.
