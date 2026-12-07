Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchserverless-create-access-policy-idempotent-clienttoken
Issue-Shape-Id: com.amazonaws.opensearchserverless#OpenSearchServerless
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|$.accessPolicyDetail
Issue-Key: aoss|GetAccessPolicy|2xx->4xx|status
Issue-Key: aoss|DeleteAccessPolicy|2xx->4xx|status
Issue-Commit: f5d678b91573245741ed58b1b112e7ad46d558c0

# GetAccessPolicy and DeleteAccessPolicy answer 400 for a stored data access policy instead of serving it

> _Note: this issue was identified against the code base at commit `f5d678b91573245741ed58b1b112e7ad46d558c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPolicy

## Description
TWO net-new causes in the OpenSearch Serverless (aoss) control plane, both replayed from the same wire fixture, both sharing one fault: once a `data` access policy has been created (the fixture's CreateAccessPolicy steps, including the idempotent-clientToken replay, are all served correctly), the two operations that address that policy by its `(type, name)` pair refuse the call with HTTP 400 instead of serving it. The policy therefore cannot be read back and cannot be deleted.

=== Cause 1 of 2: GetAccessPolicy refuses a request AWS serves (fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step task#4) ===
AWS: GetAccessPolicy is a read of the stored policy named by its pair. Smithy: GetAccessPolicy.input `type` -> AccessPolicyType (required; enum values: `data`), `name` -> PolicyName (required, @length min 3 max 32, @pattern ^[a-z][a-z0-9-]+$); output GetAccessPolicyResponse.accessPolicyDetail -> AccessPolicyDetail {type, name, policyVersion (@length 20..36), description, policy (Document, "The JSON policy document without any whitespaces"), createdDate, lastModifiedDate}; errors InternalServerException (HTTP 500), ResourceNotFoundException (HTTP 404), ValidationException (HTTP 400, "Thrown when the HTTP request contains invalid input or is missing required input"). For a pair that IS stored, the answer is HTTP 200 carrying accessPolicyDetail for that policy — in the recording, the detail of the policy the fixture created (its `name`, `type: data`, its `description`, its parsed `policy` rules, a `policyVersion` and the two epoch-millisecond dates; the particular name/description/version/dates of the recording are request and server values, not part of the requirement). The ONLY not-found answer this operation has is ResourceNotFoundException at HTTP 404, whose message this service words `Policy with name <name> and type <type> is not found` — fixed text, with `<name>` and `<type>` taken from the request. There is no input in this request for which AWS answers 400 once the name satisfies the modeled @length/@pattern and the type is `data`.
Emulator: HTTP 400 with NO body at all for accessPolicyDetail — replay records `status: expected 200, got 400` and `$.accessPolicyDetail: missing`. Both of these operations model exactly one 400 error, ValidationException, so what is served is a validation/boundary refusal of a request whose `type` is `data` and whose `name` satisfies PolicyName. The same fixture's CreateAccessPolicy calls for that identical `(type, name)` pair are served 200, so the refusal is specific to this read path and not to the values in the request. Hypothesis: the refusal is raised before the stored record is consulted — either the handler's AccessPolicyType guard (it raises ValidationException "type must be one of [...]" when the deserialized `type` is not in the model's value list, which fires when the member does not reach the handler) or the per-operation boundary refusal seam these operations are served behind; a genuinely absent record could not produce this status, because an absent record is ResourceNotFoundException/404.
Why: a client that creates a data access policy cannot read it back. It is told its REQUEST is invalid (a 400 class an SDK does not retry and does not treat as "absent"), rather than being handed the policy or being told the policy is not there. Code that reads a policy back after creating it — to confirm the write, to diff rules before an update, or to decide between create and update — fails with a malformed-request error for a well-formed request, and cannot distinguish "my request is wrong" from "the resource is gone".
Fix: the GetAccessPolicy operation's request path for this service — its input handling/validation ahead of the state read (the AccessPolicyType guard and the boundary refusal wrapper the operation is served through), not the state itself, since the record the earlier create stored is what the recording's 200 reports.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#task#4. Components: services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/get_access_policy.rs (the AccessPolicyType validation guard at lines 161-180, ahead of the `access_policies` lookup at lines 182-197) and services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/service.rs (override_operation/override_refusal, lines 543-590, the seam that renders a boundary ValidationException).

=== Cause 2 of 2: DeleteAccessPolicy refuses a request AWS serves, leaking the policy (fixture opensearchserverless-create-access-policy-idempotent-clienttoken, step teardown#5) ===
AWS: DeleteAccessPolicy removes the policy named by its pair. Smithy: DeleteAccessPolicy is @idempotent; input `type` -> AccessPolicyType (required), `name` -> PolicyName (required, @length 3..32, @pattern ^[a-z][a-z0-9-]+$), `clientToken` -> ClientToken (@idempotencyToken, @length 1..512); output DeleteAccessPolicyResponse declares NO members, so a successful delete is HTTP 200 with an empty body; errors ConflictException (409), InternalServerException (500), ResourceNotFoundException (404), ValidationException (400). Deleting a policy that exists answers HTTP 200 and the policy is afterwards gone (a later GetAccessPolicy is refused ResourceNotFoundException `Policy with name <name> and type <type> is not found`, fixed text with the name and type from the request). A pair that is not stored is 404, never 400.
Emulator: HTTP 400 — replay records `status: expected 200, got 400`. As with Cause 1 the only modeled 400 here is ValidationException, so a well-formed delete of an existing policy is answered as an invalid request, and the policy is NOT removed.
Why: the resource is undeletable through its own API. A client's teardown (and any CloudFormation/Terraform-style delete that calls this operation) fails with a validation error it cannot act on; the account keeps accumulating `data` access policies, which also pushes the caller toward the access-policy quota, and because ValidationException is not a not-found class the caller cannot treat the delete as already-done either.
Fix: the DeleteAccessPolicy operation's request path for this service — the same input handling/validation ahead of the state write that Cause 1 names for the read; the removal itself (which drops the record and the idempotency tokens that named it) is never reached.
Traces: opensearchserverless-create-access-policy-idempotent-clienttoken#teardown#5. Components: services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/ops/delete_access_policy.rs (the AccessPolicyType validation guard at lines 165-184, ahead of `remove_access_policy` at lines 186-201) and services/service-com-amazonaws-opensearchserverless-opensearchserverless/src/service.rs (lines 543-590).

Related open issue, which does NOT cover either cause: `cloudformation__iam__opensearchserverless: an AWS::OpenSearchServerless::AccessPolicy in a CREATE_COMPLETE stack is never created in OpenSearch Serverless` (20261109T154357Z-cloudformation-iam-opensearchserverless-an-aws-opensearchserverless-accesspolicy-in.md) — that one is filed against the CloudFormation resource handler never calling CreateAccessPolicy at all; the causes here are aoss's own Get/Delete refusing a policy its own CreateAccessPolicy stored.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200; 164 steps, 158 passed, 2 mismatched). Both mismatches are service `aoss`, fixture `opensearchserverless-create-access-policy-idempotent-clienttoken`, and both follow CreateAccessPolicy steps that PASSED for the same (type='data', name) pair.

Cause 1 — GetAccessPolicy, step task#4 (divergence_key service=aoss|GetAccessPolicy|status=200->400|keys=$.accessPolicyDetail,status):
  Expected (AWS recording): HTTP 200 with
    $.accessPolicyDetail = {type: 'data', name: <the created policy name>, description: 'idempotent clientToken probe', policy: [{Rules: [{ResourceType: 'collection', Resource: ['collection/*'], Permission: ['aoss:DescribeCollectionItems']}], Principal: [<the caller's account root ARN>]}], policyVersion: <the version minted at create>, createdDate: <epoch millis>, lastModifiedDate: <epoch millis>}
    (name, description, version and the two dates are request/server values of that run; the requirement is the 200 and an accessPolicyDetail for the stored pair.)
  Actual (emulator): HTTP 400, `$.accessPolicyDetail: missing (expected {...}, got None)`. 400 is not an answer this operation's model allows for a valid (type='data', name matching ^[a-z][a-z0-9-]+$ at 3..32 chars); the modeled absence answer is ResourceNotFoundException at HTTP 404 with message `Policy with name <name> and type <type> is not found`.

Cause 2 — DeleteAccessPolicy, step teardown#5 (divergence_key service=aoss|DeleteAccessPolicy|status=200->400|keys=status):
  Expected (AWS recording): HTTP 200, empty body (DeleteAccessPolicyResponse declares no members), the policy removed.
  Actual (emulator): HTTP 400. The policy is not removed.

No stub_path and no owned_by on either cluster: neither is blocked by an unimplemented operation and no open issue carries their replay keys.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an aoss client at it.
2. opensearchserverless.create_access_policy(type='data', name=<3..32 chars matching ^[a-z][a-z0-9-]+$>, description='idempotent clientToken probe', policy=<JSON list of {Rules:[{ResourceType:'collection', Resource:['collection/*'], Permission:['aoss:DescribeCollectionItems']}], Principal:[<account root ARN>]}>, clientToken=<token T>) -> 200 with accessPolicyDetail (served correctly today).
3. Replay the idempotency probe: call create_access_policy again with the SAME clientToken T and the same (type, name) -> 200, the same detail (served correctly today).
4. opensearchserverless.get_access_policy(type='data', name=<the same name>)
   -> EXPECTED: HTTP 200 with accessPolicyDetail for that policy (type, name, policyVersion, description, the parsed policy document, createdDate, lastModifiedDate).
   -> ACTUAL: HTTP 400, no accessPolicyDetail. (If the policy were truly absent the required answer would be ResourceNotFoundException at HTTP 404, `Policy with name <name> and type data is not found`.)
5. opensearchserverless.delete_access_policy(type='data', name=<the same name>)
   -> EXPECTED: HTTP 200 with an empty body, after which get_access_policy for that pair raises ResourceNotFoundException (404).
   -> ACTUAL: HTTP 400; the policy is still stored.
6. Equivalently: replay fixture `opensearchserverless-create-access-policy-idempotent-clienttoken` and inspect steps task#4 and teardown#5.
