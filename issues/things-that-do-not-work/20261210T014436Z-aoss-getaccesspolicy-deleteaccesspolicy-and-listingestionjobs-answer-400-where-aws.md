Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-create-access-policy-idempotent-clienttoken opensearchserverless-list-ingestion-jobs-input-validation
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|$.accessPolicyDetail
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|status
Issue-Key: aoss|DeleteAccessPolicy|2xx->4xx|status
Issue-Key: aoss|ListIngestionJobs|2xx->4xx|$.ingestionJobSummaries
Issue-Key: aoss|ListIngestionJobs|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Trace-Services: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Commit: b2f6d19b21fb210e582f413517a62298cdc09e2c

# GetAccessPolicy, DeleteAccessPolicy and ListIngestionJobs answer 400 where AWS answers 200

> _Note: this issue was identified against the code base at commit `b2f6d19b21fb210e582f413517a62298cdc09e2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
Three read/delete calls that AWS serves with a success are refused by the emulator with a client error. Because this emulator collapses EVERY modeled 4xx to HTTP 400 (src/scaffolded.rs:180-205, `CLIENT_ERROR_STATUS`/`client_error_status`), the 400 hides which refusal fired; the `__type` in the body names it. In each cause the recorded AWS response is a 2xx, so the emulator is refusing a request AWS accepts.

Cause 1 of 3: GetAccessPolicy cannot read back a data access policy that CreateAccessPolicy accepted in the same fixture.
AWS: Smithy: GetAccessPolicy(type: AccessPolicyType = "data" required, name: PolicyName required, @length 3..32, @pattern ^[a-z][a-z0-9-]+$) answers HTTP 200 with `accessPolicyDetail` {type, name, policyVersion, description, policy, createdDate, lastModifiedDate}; its only client errors are ResourceNotFoundException (404) "accessing or deleting a resource that does not exist" and ValidationException (400). The fixture creates a `data` policy (including a replayed `clientToken` on CreateAccessPolicy, which AWS answers with the policy the first call created) and then reads it: AWS answers 200 and the detail reports the created policy — the `description` as supplied, the `policy` document as stored, and the `policyVersion` the create minted (that version value is server-generated per run and is not itself a requirement).
Emulator: answers HTTP 400 with no `accessPolicyDetail` member in the body, so the policy the create reported as created is not readable.
Hypothesis: `src/ops/get_access_policy.rs` has exactly two non-200 exits for a well-formed request — the `type`-not-in-enum `ValidationException` (lines 163-180) and the `ResourceNotFoundException` for a missing `(type, name)` entry (lines 183-197) — and both render as 400 here, so either the create left nothing in `store.access_policies` under the pair this read addresses (the idempotent-replay path at `src/ops/create_access_policy.rs:243-322`) or the read refuses a valid `type: "data"` at its own guard. The replayed response body's `__type` distinguishes them.
Why: read-after-create is broken for data access policies — a client that creates a policy and then reads it to confirm the stored document, its version or its timestamps gets a hard 400, and any retry loop keyed on "create then get" never converges.
Fix: CreateAccessPolicy's state insertion / `clientToken` replay path, or GetAccessPolicy's input validation, in the aoss crate's `src/ops/` handlers — whichever the 400 body's `__type` names.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4.

Cause 2 of 3: DeleteAccessPolicy of that same policy is refused too.
AWS: Smithy: DeleteAccessPolicy(type required, name required, clientToken optional) answers HTTP 200 with an empty body (the model declares no output members) when the policy exists; ResourceNotFoundException (404) only when it does not.
Emulator: answers HTTP 400 for the policy the create in the same fixture accepted. Same two candidate exits as Cause 1, in `src/ops/delete_access_policy.rs:167-201` (the `type` guard's `ValidationException`, or `remove_access_policy` reporting nothing to remove), both collapsed to 400.
Why: the delete is the teardown of any create-use-delete sequence; a client cannot release the policy name, and a subsequent create of that name then conflicts forever.
Fix: as Cause 1 — the same stored-record/validation defect seen from the delete side; a fix must make both the read and the delete of a just-created policy succeed.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5.

Cause 3 of 3: ListIngestionJobs refuses a collectionId that names no collection instead of answering an empty page.
AWS: recorded behavior only — Smithy: ListIngestionJobs(collectionId required, @length 3..40, @pattern ^[a-z0-9]{3,40}$; nextToken; maxResults 1..100) is @readonly and @paginated over `ingestionJobSummaries`, and declares ResourceNotFoundException (404) and ValidationException (400). For a collectionId that satisfies the member's constraints the recorded response is HTTP 200 with `"ingestionJobSummaries": []` and no `nextToken`: the listing answers an empty page rather than making the collection's existence a precondition.
Emulator: answers HTTP 400 and the body carries no `ingestionJobSummaries` member. `src/ops/list_ingestion_jobs.rs:169-178` refuses any `collection_id` absent from `store.collections` with `ResourceNotFoundException`, which the 4xx collapse renders as 400 (the only other refusal on this path is the page-token `ValidationException` from `crate::state::page`).
Why: a client that polls a collection's ingestion jobs — or an SDK paginator, which treats a 400 as fatal and does not retry — gets a hard error where AWS returns an empty list, so "this collection has no jobs" is indistinguishable from "the request was bad".
Fix: the ListIngestionJobs handler (`src/ops/list_ingestion_jobs.rs`): drop the collection-existence refusal and answer an empty page for a constraint-satisfying collectionId.
Traces: opensearchserverless-list-ingestion-jobs-input-validation#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 (29 fixtures, 202 steps, 192 passed, 8 mismatched, 2 blocked).

Cause 1 — fixture opensearchserverless-create-access-policy-idempotent-clienttoken step task#4, operation GetAccessPolicy, status expected 200 / actual 400:
  $.accessPolicyDetail: missing — expected {'createdDate': '<shaped-not-asserted>', 'description': 'idempotent clientToken probe', 'lastModifiedDate': '<shaped-not-asserted>', 'name': 'sim2real-probe-idem-fcc8755bf4', 'policy': [{'Rules': [{'Resource': ['collection/*'], 'Permission': ['aoss:DescribeCollectionItems'], 'ResourceType': 'collection'}], 'Principal': ['arn:aws:iam::000000000000:root']}], 'policyVersion': '{{policy_version}}', 'type': 'data'}, got None. (The policy name and policyVersion are per-run values; the requirement is that the created policy is readable.)

Cause 2 — same fixture, step teardown#5, operation DeleteAccessPolicy, status expected 200 / actual 400 (no body members asserted: the model declares no output members).

Cause 3 — fixture opensearchserverless-list-ingestion-jobs-input-validation step task#5, operation ListIngestionJobs, status expected 200 / actual 400:
  $.ingestionJobSummaries: missing — expected [], got None.

Emulator source:
  src/scaffolded.rs:180-205 — `CLIENT_ERROR_STATUS: u16 = 400` and `client_error_status()`: every modeled 4xx (ConflictException 409, ResourceNotFoundException 404, ServiceQuotaExceededException 402) is answered as 400, so a 400 here can be a not-found.
  src/ops/get_access_policy.rs:163-197 — the only two non-200 exits: the `type` enum ValidationException and the `(type, name)` ResourceNotFoundException.
  src/ops/delete_access_policy.rs:167-201 — the same two exits around `remove_access_policy`.
  src/ops/list_ingestion_jobs.rs:169-178 — `if !store.collections.contains_key(&input.collection_id) { ResourceNotFoundException }`, before the page is built.

Model, via smithy_query(query="operation", operation="GetAccessPolicy,DeleteAccessPolicy,ListIngestionJobs"): GetAccessPolicy output {accessPolicyDetail}, errors 500/404/400; DeleteAccessPolicy output {}, errors 409/500/404/400; ListIngestionJobs output {ingestionJobSummaries, nextToken}, paginated, errors 500/404/400.

## Steps to Reproduce
1. Boot the emulator and address the aoss (OpenSearchServerless, awsJson1_0) endpoint.
2. CreateAccessPolicy(type="data", name="probe-idem-policy", description="idempotent clientToken probe", policy='[{"Rules":[{"ResourceType":"collection","Resource":["collection/*"],"Permission":["aoss:DescribeCollectionItems"]}],"Principal":["arn:aws:iam::000000000000:root"]}]', clientToken="tok-1") -> 200, and repeat the identical call with the same clientToken (the replay AWS answers with the first call's detail).
3. GetAccessPolicy(type="data", name="probe-idem-policy"): the emulator answers HTTP 400 with no accessPolicyDetail; AWS answers 200 with the created policy's detail — Cause 1. Record the `__type` in the 400 body: it names whether the refusal is ResourceNotFoundException or ValidationException.
4. DeleteAccessPolicy(type="data", name="probe-idem-policy"): the emulator answers HTTP 400; AWS answers 200 with an empty body — Cause 2.
5. ListIngestionJobs(collectionId="zq0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") — 40 characters, satisfying @length 3..40 and ^[a-z0-9]{3,40}$, naming no existing collection: the emulator answers HTTP 400; AWS answers 200 with "ingestionJobSummaries": [] — Cause 3.
6. Replay fixtures opensearchserverless-create-access-policy-idempotent-clienttoken (task#4, teardown#5) and opensearchserverless-list-ingestion-jobs-input-validation (task#5) to confirm.
