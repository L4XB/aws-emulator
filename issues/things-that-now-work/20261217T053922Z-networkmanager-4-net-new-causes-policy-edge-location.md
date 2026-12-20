Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkmanager.core-network-policy-duplicate-edge-location-rejected networkmanager.put-policy-after-deleting-latest-reuses-version-id networkmanager.second-core-network-in-global-network-rejected networkmanager.second-context-store-in-global-network-rejected
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager.core-network-policy-duplicate-edge-location-rejected|run#10|AssertionError|raise AssertionError(f"a policy naming the Region twice was accepted: {put!r}")
Issue-Key: networkmanager.put-policy-after-deleting-latest-reuses-version-id|run#26|AssertionError|assert successor == discarded, (
Issue-Key: networkmanager|CreateCoreNetwork|ServiceQuotaExceededException
Issue-Key: networkmanager.second-context-store-in-global-network-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: a694ed45f026036d1b25bd4edf77f40f39657592

# networkmanager: 4 net-new causes — policy edge-location duplication unvalidated, policy version ids never reused, and the two per-global-network singleton refusals are wrong

> _Note: this issue was identified against the code base at commit `a694ed45f026036d1b25bd4edf77f40f39657592`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutCoreNetworkPolicy

## Description
Four net-new root causes from the behavioral replay, all in the networkmanager crate. They are independent and ALL FOUR must be closed before this issue is submitted. No open networkmanager issue covers any of them: the open PutCoreNetworkPolicy issue (20261217T030949Z-networkmanager-putcorenetworkpolicy-accepts-invalid-policy-documents-and-mints.md) is scoped to the NON_UNIQUE_SEGMENT_DEFINITION document error and the version/alias/description bookkeeping that follows it — it names neither the edge-location rule of Cause 1 nor the delete-then-reuse allocation of Cause 2; the open context-store issues (…-networkmanager-purges-a-deleted-context-store-instead-of.md, …-networkmanager-context-store-association-and-context-change-refusals.md) are about retention of a DELETED store and about association/context-change refusals, not about how many stores one global network may hold.

Cause 1 of 4: PutCoreNetworkPolicy accepts a policy document that names the same edge location twice.
AWS: Smithy: PutCoreNetworkPolicy (POST /core-networks/{CoreNetworkId}/core-network-policy) models CoreNetworkPolicyException at HTTP 400, whose shape carries a required Message and a list of CoreNetworkPolicyError {ErrorCode, Message, Path}. A Cloud WAN core network has at most ONE edge per Region (AWS Cloud WAN quotas), so a document whose $.core-network-configuration.edge-locations lists the same `location` value twice is refused 400 CoreNetworkPolicyException with Message "Incorrect policy." and exactly one Errors entry: ErrorCode "LOCATION_ALREADY_USED", Message "<edges>[<i>].location: already used at <edges>[<j>].location" and Path "<edges>[<i>].location". Fixed text: "Incorrect policy.", the ErrorCode token "LOCATION_ALREADY_USED", and the ": already used at " joiner; the variable parts are the JSON paths — the index <i> of the repeated entry and the index <j> of the first entry that claimed that Region — taken from the submitted document (the recorded run's `$.core-network-configuration.edge-locations[1].location` / `[0].location` and its Region string are that run's values, not the requirement). The refused document must store NO policy version, so the next accepted document is PolicyVersionId 1.
Emulator: answers HTTP 200 and returns a CoreNetworkPolicy (Alias LATEST, ChangeSetState PENDING_GENERATION, PolicyErrors []) whose PolicyDocument still holds both identical edge-locations entries; no Message, no Errors, no x-amzn-errortype.
Why: an invalid Cloud WAN policy is reported valid, so CloudFormation/CDK/the console proceed to build and execute a change set from a document AWS would never have taken, and the caller never receives the per-path diagnostic that tells it which edge entry to remove.
Fix: the document validator reached from the PutCoreNetworkPolicy handler (crate::state::validate_policy_document, also used by CreateCoreNetwork) must detect a repeated edge-location `location` and raise the modeled CoreNetworkPolicyException with the LOCATION_ALREADY_USED error entry before any version is minted.
Traces: networkmanager.core-network-policy-duplicate-edge-location-rejected.

Cause 2 of 4: a policy version id freed by DeleteCoreNetworkPolicyVersion is never reused — the next put keeps counting up.
AWS: Smithy: CoreNetworkPolicy.PolicyVersionId is a service-assigned Integer; DeleteCoreNetworkPolicyVersion (DELETE /core-networks/{CoreNetworkId}/core-network-policy-versions/{PolicyVersionId}) removes a version. Recorded behavior: after version N is created and then deleted, the next PutCoreNetworkPolicy (naming the remaining version as LatestVersionId) is assigned version N again — the id is derived from the versions that still exist, not from a counter that only ever increases. The two versions then read as {N-1: READY_TO_EXECUTE, N: READY_TO_EXECUTE}, LATEST resolves to N, and GetCoreNetworkPolicy(PolicyVersionId=N) returns the newly submitted document.
Emulator: the put after the delete is assigned version N+1 (recorded run: created version 3 where 2 was expected after version 2 was deleted), so the freed id is permanently skipped.
Why: callers address policy versions by id (GetCoreNetworkPolicy, RestoreCoreNetworkPolicyVersion, ExecuteCoreNetworkChangeSet, and CloudFormation's Cloud WAN resources all take a PolicyVersionId). A client that re-puts after discarding a staged version reads a different id than AWS would hand it, and any id recorded from AWS addresses a version this emulator does not have.
Fix: the policy-version allocator in the service state (the `policy_version_counter` on CoreNetworkRecord, written by PutCoreNetworkPolicy and read after DeleteCoreNetworkPolicyVersion) must allocate from the highest id still STORED rather than from a monotonic counter.
Traces: networkmanager.put-policy-after-deleting-latest-reuses-version-id.

Cause 3 of 4: the second CreateCoreNetwork in one global network is refused with the wrong error class and an emulator-authored message.
AWS: Smithy: CreateCoreNetwork models both ValidationException (HTTP 400) and ServiceQuotaExceededException (HTTP 402). Recorded behavior: a global network already holding a core network refuses a second CreateCoreNetwork with ValidationException and the fixed message "Global Network ID is already associated with another core network." — the whole message is fixed text, with no value interpolated from the request or the store.
Emulator: refuses with ServiceQuotaExceededException and the message "global network <global-network-id> already holds the maximum of <N> core network(s)" — a different error class, a different HTTP status class (402 vs 400), and prose that is not AWS's, interpolating the global network id and the emulator's own cap constant.
Why: this is not an adjustable quota but a fixed one-core-network-per-global-network rule; a client branching on the error code retries or files a quota increase instead of reporting the association conflict, and any message-matching assertion fails.
Fix: the CreateCoreNetwork handler's second-core-network branch (services/service-com-amazonaws-networkmanager-networkmanager/src/ops/create_core_network.rs — the MAX_CORE_NETWORKS_PER_GLOBAL_NETWORK check that constructs ServiceQuotaExceededException) must raise ValidationException with AWS's fixed sentence instead.
Traces: networkmanager.second-core-network-in-global-network-rejected.

Cause 4 of 4: a second CreateContextStore in one global network is accepted with 200 instead of being refused.
AWS: Smithy: CreateContextStore (POST /global-networks/{GlobalNetworkId}/context-stores) models ServiceQuotaExceededException (HTTP 402). Recorded behavior: a global network holds exactly ONE context store; while that store exists, a second CreateContextStore is refused with ServiceQuotaExceededException and the fixed message "Maximum allowed resources exceeded." (whole message fixed text, nothing interpolated), and the global network continues to list only the first store. Only after the first store is deleted does the same request succeed, minting a NEW store id.
Emulator: answers HTTP 200 and mints a second context store alongside the first (recorded run returned a second ContextStore in State PENDING in the same global network), so the global network ends up holding two live stores.
Why: a client that relies on the one-store-per-global-network invariant — or that treats the refusal as "a store already exists here" — silently creates a duplicate store, and every subsequent read of "the" context store of that global network is ambiguous.
Fix: the per-global-network context-store cap used by the CreateContextStore handler (services/service-com-amazonaws-networkmanager-networkmanager/src/ops/create_context_store.rs, the MAX_CONTEXT_STORES_PER_GLOBAL_NETWORK check and that constant in src/state.rs) must admit only one live store and refuse the next with ServiceQuotaExceededException carrying AWS's fixed message.
Traces: networkmanager.second-context-store-in-global-network-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator (networkmanager 46/57 passed):

Cause 1 — [mismatch] networkmanager.core-network-policy-duplicate-edge-location-rejected: "a policy naming the Region twice was accepted" — PutCoreNetworkPolicy answered HTTP 200 with CoreNetworkPolicy {PolicyVersionId: 1, Alias: 'LATEST', ChangeSetState: 'PENDING_GENERATION', PolicyErrors: []} and a PolicyDocument whose edge-locations is [{"location": <region>}, {"location": <region>}]. Expected 400 CoreNetworkPolicyException, Message "Incorrect policy.", Errors == [{ErrorCode: "LOCATION_ALREADY_USED", Message: "$.core-network-configuration.edge-locations[1].location: already used at $.core-network-configuration.edge-locations[0].location", Path: "$.core-network-configuration.edge-locations[1].location"}], and no stored policy version.

Cause 2 — [mismatch] networkmanager.put-policy-after-deleting-latest-reuses-version-id: "the put after deleting version 2 created version 3, expected 2 again". The earlier steps of the same check passed (the stale-LatestVersionId refusal and the surviving version list), so the divergence is isolated to the id the allocator hands out after a delete.

Cause 3 — [mismatch] networkmanager.second-core-network-in-global-network-rejected: "second core network refused with ('ServiceQuotaExceededException', 'global network <global-network-id> already holds the maximum of 1 core network(s)')". Expected ('ValidationException', 'Global Network ID is already associated with another core network.').

Cause 4 — [mismatch] networkmanager.second-context-store-in-global-network-rejected: "the call was expected to be refused but returned" HTTP 200 with a second ContextStore (State 'PENDING') in the same global network. Expected ('ServiceQuotaExceededException', 'Maximum allowed resources exceeded.') and the global network still listing only the first store, AVAILABLE.

(Core-network, global-network and context-store ids, the Region string, timestamps and request ids in the above are that run's values and are not part of any requirement.)

## Steps to Reproduce
1. Replay the simparity-behavioral-aws-v1 checks listed in trace_ids against the emulator; all four diverge as quoted.
2. Cause 1: CreateGlobalNetwork, CreateCoreNetwork, wait AVAILABLE, then PutCoreNetworkPolicy with a document whose $.core-network-configuration.edge-locations lists the same `location` twice — expect 400 CoreNetworkPolicyException / "Incorrect policy." with one LOCATION_ALREADY_USED error entry, then ListCoreNetworkPolicyVersions and expect an empty list.
3. Cause 2: PutCoreNetworkPolicy a valid document (version 1), PutCoreNetworkPolicy again with LatestVersionId=1 (version 2), DeleteCoreNetworkPolicyVersion(PolicyVersionId=2), then PutCoreNetworkPolicy with LatestVersionId=1 — expect PolicyVersionId 2 again, LATEST resolving to 2, and the versions reading {1: READY_TO_EXECUTE, 2: READY_TO_EXECUTE}.
4. Cause 3: CreateCoreNetwork twice in one global network — expect the second refused 400 ValidationException "Global Network ID is already associated with another core network."
5. Cause 4: CreateContextStore in a global network, wait AVAILABLE, then CreateContextStore again in the same global network — expect ServiceQuotaExceededException "Maximum allowed resources exceeded." and only the first store listed; delete the first store, retry the same request and expect it to succeed with a new store id.
