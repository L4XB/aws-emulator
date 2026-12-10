Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-get-ingestion-job-input-validation
Issue-Step: task#3
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-get-ingestion-job-input-validation opensearchserverless-list-ingestion-jobs-input-validation
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetIngestionJob|4xx->4xx|$.message
Issue-Key: aoss|ListIngestionJobs|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: b2f6d19b21fb210e582f413517a62298cdc09e2c

# aoss validation message lists length before pattern for one member

> _Note: this issue was identified against the code base at commit `b2f6d19b21fb210e582f413517a62298cdc09e2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngestionJob

## Description
This emulator composes the aggregated `ValidationException` message for a member that violates SEVERAL constraints in the wrong order: it emits the @length clause before the @pattern clause, where AWS emits the @pattern clause first. The status (400), the error code (`ValidationException`), the leading count and every individual clause's text already match; only the order of the clauses inside the message differs, and it diverges the same way on both operations below, so it is one defect in the shared boundary validator rather than two handler bugs.

Cause 1 of 2: GetIngestionJob, collectionId too short.
AWS: Smithy: GetIngestionJob.collectionId targets CollectionId, @required, @length min 3 max 40, @pattern ^[a-z0-9]{3,40}$; error ValidationException (httpError 400). A value that breaks BOTH constraints is refused with the standard aggregated message: the fixed text "<N> validation errors detected: " followed by one clause per violated constraint joined with "; ", each clause being the fixed text "Value '<value>' at '<memberName>' failed to satisfy constraint: " plus the per-constraint fixed text ("Member must satisfy regular expression pattern: <pattern>" / "Member must have length greater than or equal to <min>"). Variable parts are <N>, <value> and <memberName> (from the request) and <pattern>/<min>/<max> (from the model). The recorded response orders the clauses for one member PATTERN first, then LENGTH.
Emulator: same 400 and same `ValidationException` code, but the clauses are ordered LENGTH first, then PATTERN — recorded expectation "2 validation errors detected: Value 'zq' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value 'zq' at 'collectionId' failed to satisfy constraint: Member must have length greater than or equal to 3" vs actual "2 validation errors detected: Value 'zq' at 'collectionId' failed to satisfy constraint: Member must have length greater than or equal to 3; Value 'zq' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}".
Why: the message is the only machine-readable description of WHICH constraints failed on this error class, and callers (and golden-output tests, and SDK log scrapers) compare it as a whole string. A client that diffs the refusal text against AWS sees every multi-constraint refusal of this service as different.
Fix: the request-boundary validator that aggregates constraint violations into the `ValidationException` message — it must order a member's clauses pattern-before-length. Not in the aoss handlers: both operations are refused before `handle` runs.
Traces: opensearchserverless-get-ingestion-job-input-validation#task#3.

Cause 2 of 2: ListIngestionJobs, collectionId too long.
AWS: Smithy: ListIngestionJobs.collectionId targets CollectionId, @required, @length min 3 max 40, @pattern ^[a-z0-9]{3,40}$; error ValidationException (httpError 400). Same aggregated template as Cause 1, with the length clause's fixed text "Member must have length less than or equal to <max>"; the recorded response again orders PATTERN before LENGTH.
Emulator: same 400/`ValidationException`, clauses ordered LENGTH before PATTERN.
Why: as Cause 1 — the refusal text for an over-long collection id does not match what an AWS client records.
Fix: same single ordering rule in the boundary validator's message aggregation; fixing it must close both causes.
Traces: opensearchserverless-list-ingestion-jobs-input-validation#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 (29 fixtures, 202 steps, 8 mismatched).

Cause 1 — fixture opensearchserverless-get-ingestion-job-input-validation step task#3, operation GetIngestionJob, status expected 400 / actual 400, body key $.message value_mismatch:
  expected: "2 validation errors detected: Value 'zq' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value 'zq' at 'collectionId' failed to satisfy constraint: Member must have length greater than or equal to 3"
  actual:   "2 validation errors detected: Value 'zq' at 'collectionId' failed to satisfy constraint: Member must have length greater than or equal to 3; Value 'zq' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}"

Cause 2 — fixture opensearchserverless-list-ingestion-jobs-input-validation step task#4, operation ListIngestionJobs, status expected 400 / actual 400, body key $.message value_mismatch:
  expected: "2 validation errors detected: Value 'zq0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}; Value 'zq0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' at 'collectionId' failed to satisfy constraint: Member must have length less than or equal to 40"
  actual:   "2 validation errors detected: Value 'zq0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' at 'collectionId' failed to satisfy constraint: Member must have length less than or equal to 40; Value 'zq0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa' at 'collectionId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{3,40}"

Model, via smithy_query(query="operation", operation="GetIngestionJob,ListIngestionJobs"): collectionId -> CollectionId, required, length {min:3,max:40}, pattern ^[a-z0-9]{3,40}$; ValidationException errorKind client, httpError 400.

## Steps to Reproduce
1. Boot the emulator and address the aoss (OpenSearchServerless, awsJson1_0) endpoint.
2. Call GetIngestionJob with collectionId="zq" and any ingestionJobId satisfying its constraints (length 20..64, ^[a-z0-9]+$) — the request violates both the @length min and the @pattern of CollectionId.
3. Observe HTTP 400 with __type ...#ValidationException and a message whose two clauses are ordered length-then-pattern; AWS orders them pattern-then-length.
4. Call ListIngestionJobs with collectionId="zq0" + 38 'a' characters (41 chars) — violates @length max and @pattern.
5. Observe the same inverted clause order in the aggregated message.
6. Replay fixtures opensearchserverless-get-ingestion-job-input-validation (task#3) and opensearchserverless-list-ingestion-jobs-input-validation (task#4) to confirm.
