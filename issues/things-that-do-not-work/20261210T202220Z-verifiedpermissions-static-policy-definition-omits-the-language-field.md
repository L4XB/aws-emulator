Issue-Source: trace-sweep-divergence
Issue-Trace: verifiedpermissions-static-policy-utc-iso8601-timestamps
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: verifiedpermissions-static-policy-utc-iso8601-timestamps
Issue-Shape-Id: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Key: verifiedpermissions|GetPolicy|2xx->2xx|$.definition.static.language
Issue-Key: verifiedpermissions|ListPolicies|2xx->2xx|$.policies[*]
Issue-Finder-Service: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Trace-Services: com.amazonaws.verifiedpermissions#VerifiedPermissions
Issue-Commit: c2719bc91effaf059f868d4f569751a93f8b97f2

# verifiedpermissions: static policy definition omits the language field in policy-read responses

> _Note: this issue was identified against the code base at commit `c2719bc91effaf059f868d4f569751a93f8b97f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPolicy

## Description
Every Verified Permissions operation that serializes a STATIC policy definition back to the client drops the definition's policy-language discriminator. The emulator emits `definition.static` carrying only `description`, where the real service also reports the language the statement is written in. The two causes below are the two read paths that serialize a static definition; they are the same defect in two serializers (the detail shape and the list-item shape), so both must be closed.

Cause 1 of 2: GetPolicy (fixture verifiedpermissions-static-policy-utc-iso8601-timestamps, step task#4).
  AWS: recorded behavior only. The on-disk Smithy model's `StaticPolicyDefinitionDetail` (reached from `GetPolicyOutput.definition`, a `PolicyDefinitionDetail` union) declares only `description` and `statement`, so the model says nothing about a language member; the recording is the authority here. For a static policy, the recorded 200 response body contains `definition.static.language` with the value `CEDAR` — the fixed enumerated token naming the policy language of the static statement, not a per-run value. The status (200) and the rest of the body match.
  Emulator: answers 200 with `definition.static` = `{"description": ...}` only; `$.definition.static.language` is absent (replay detail: "$.definition.static.language: missing (expected 'CEDAR', got None)").
  Why: a client that reads the policy language off a fetched policy — to decide how to parse, re-render or re-submit the Cedar statement, or to branch on language before validating — gets a null/absent field and either skips the policy or fails deserialization into a non-optional field. The policy looks languageless, which no real policy is.
  Fix: the GetPolicy response serializer / the static-definition detail projection, where `PolicyDefinitionDetail::static` is built from stored policy state. The field must be populated for every static policy, from the stored definition rather than hardcoded at one call site, so the list path gets it too.

Cause 2 of 2: ListPolicies (fixture verifiedpermissions-static-policy-utc-iso8601-timestamps, step task#5).
  AWS: recorded behavior only, same field on the list-item shape. `ListPoliciesOutput.policies` is a list of `PolicyItem` whose required `definition` is a `PolicyDefinitionItem` union; the model's `StaticPolicyDefinitionItem` declares only `description`. The recorded 200 response carries, for each static policy element, `definition.static.language` = `CEDAR` alongside `description`. The recorded element's `createdDate`/`lastUpdatedDate` are shape-asserted only (timestamps are per-run values and are not part of this requirement); the only diverging key is `language`.
  Emulator: answers 200 with the element otherwise correct — policyStoreId, policyId, policyType STATIC, principal, resource, actions, effect and the timestamps all match — but `definition.static` = `{"description": ...}` with `language` absent, so the whole `$.policies[0]` element diverges.
  Why: listing is how clients enumerate a store's policies; every static element in every page reports no language, so the gap is systematic rather than one policy's. Code that filters or groups a listing by policy language sees an empty discriminator for all of them.
  Fix: the ListPolicies response serializer / the static-definition list-item projection (the `PolicyDefinitionItem::static` branch), fed from the same stored definition field as Cause 1.

No existing open verifiedpermissions issue covers this; the open ones concern UpdatePolicy scope validation, CreatePolicyStore clientToken replay, and apigateway-authorizer integrations.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, 108 steps, 106 passed, 2 mismatched):

Cause 1 — GetPolicy, verdict mismatch, expected status 200, actual status 200, divergence key `service=verifiedpermissions|GetPolicy|status=200->200|keys=$.definition.static.language`:
  Expected: $.definition.static.language = 'CEDAR'
  Actual:   $.definition.static.language = missing (None)

Cause 2 — ListPolicies, verdict mismatch, expected status 200, actual status 200, divergence key `service=verifiedpermissions|ListPolicies|status=200->200|keys=$.policies[0]`:
  Expected $.policies[0].definition = {"static": {"description": "reader may read the report", "language": "CEDAR"}}
  Actual   $.policies[0].definition = {"static": {"description": "reader may read the report"}}
  (all other members of the element — policyStoreId, policyId, policyType STATIC, principal, resource, actions, effect, createdDate, lastUpdatedDate — matched.)

Fixed vs variable parts of the requirement: the member name `language` and its value token `CEDAR` are fixed for a static Cedar policy; the sibling `description`, the ids and the timestamps in the recorded bodies are request/state values and are not requirements.

Model consulted: Smithy GetPolicy -> GetPolicyOutput.definition : PolicyDefinitionDetail (union static|templateLinked) -> StaticPolicyDefinitionDetail {description, statement}; ListPolicies -> ListPoliciesOutput.policies : PolicyList of PolicyItem -> definition : PolicyDefinitionItem -> StaticPolicyDefinitionItem {description}. Neither declares `language`, hence "recorded behavior only".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `verifiedpermissions-static-policy-utc-iso8601-timestamps`.
2. The fixture creates a policy store and a STATIC policy (permit a Reader principal to read a Report resource) in the earlier steps, which pass.
3. Step task#4 calls GetPolicy with that policyStoreId/policyId. Inspect the 200 body: `definition.static` has no `language` member, where the recording has `language: "CEDAR"`.
4. Step task#5 calls ListPolicies for the same policy store. Inspect `policies[0].definition.static` in the 200 body: again no `language` member.
5. Both steps report verdict `mismatch` with matching status 200 and a body-key divergence.
