Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: networkmanager.second-context-store-in-global-network-rejected
Issue-Shape-Id: com.amazonaws.networkmanager#NetworkManager
Issue-Key: networkmanager.second-context-store-in-global-network-rejected|run#25|AssertionError|assert listed == {first: "DELETED", second: "AVAILABLE"}, (
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.networkmanager#NetworkManager
Issue-Commit: 3184def26fa4874da4b056c63bd5d32b752a7c85

# networkmanager: ListContextStores omits a context store deleted and replaced in the same global network (DELETED record purged)

> _Note: this issue was identified against the code base at commit `3184def26fa4874da4b056c63bd5d32b752a7c85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListContextStores

## Description
One net-new root cause from the behavioral replay, grounded in the failing check networkmanager.second-context-store-in-global-network-rejected. The open issue 20261217T030949Z-networkmanager-purges-a-deleted-context-store-instead-of.md describes the same underlying purge-on-delete behavior from the WIRE corpus, but it does not carry this behavioral check's replay key, so this check is not covered by it; a fixer closing that issue should re-replay this check too.

Cause 1 of 1: after a context store is deleted and a second one is created in the same global network, ListContextStores returns ONLY the live store — the deleted store's record has been removed rather than retained in State DELETED.
AWS: Smithy: ListContextStores (GET /context-stores, input GlobalNetworkId as httpQuery, output ContextStores: ContextStoreList, paginated on NextToken) returns ContextStore records whose State member targets ContextStoreState, documented as PENDING | AVAILABLE | UPDATING | DELETING | DELETED, where "DELETED: The context store is deleted" — DELETED is a readable terminal state of an existing record, not an absence. DeleteContextStore itself returns the ContextStore, confirming the record survives the delete. Recorded behavior: after DeleteContextStore the store remains in the listing with State "DELETED", and a later CreateContextStore in the same global network adds a second record, so the listing holds the deleted store (State DELETED) alongside the new one (State AVAILABLE).
Emulator: once the first store is deleted the listing for that global network contains only the newly created store; the replay reports the network listing {'<new-context-store-id>': 'AVAILABLE'} where both the deleted store (DELETED) and the new store (AVAILABLE) were expected. GetContextStore on the deleted id likewise answers 404 ResourceNotFoundException "Resource not found." (the check maps that 404 to the pseudo-state "DELETED"), i.e. the record is gone from state entirely, not retained in a terminal state.
Why: a client reconciling its context-store inventory per global network cannot distinguish a completed delete from a store it never created, loses the deleted store's id/description/tag history, and any logic that polls ListContextStores for a store to reach State DELETED never converges. It also hides the one-store-per-global-network rule's history: the quota refusal (402 ServiceQuotaExceededException "Maximum allowed resources exceeded.") correctly fires while the first store lives, but after the replacement there is no record of why the slot freed up.
Fix: the context-store state and the ListContextStores projection in the networkmanager service — DeleteContextStore must transition the record (DELETING then DELETED) and leave it in state, and ListContextStores must include records in State DELETED for the requested GlobalNetworkId (the per-global-network uniqueness check must then count only non-DELETED records, which the emulator already effectively does since the replacement create succeeds).
Traces: networkmanager.second-context-store-in-global-network-rejected (final listing assertion; the ids in the replay output are that run's values — the requirement is that a DELETED record stays listed with State DELETED).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check networkmanager.second-context-store-in-global-network-rejected [mismatch]:

  AssertionError: the network lists {'context-store-00000000000000003': 'AVAILABLE'}, expected the first store DELETED and the second AVAILABLE

The check creates a global network, creates a context store (first), verifies a second CreateContextStore in the same global network is refused ServiceQuotaExceededException "Maximum allowed resources exceeded." (this passed), verifies the listing holds only the first store AVAILABLE (passed), then deletes the first store and re-issues the same create. After the replacement store reaches AVAILABLE, ListContextStores(GlobalNetworkId=...) is expected to return two records — {first: 'DELETED', second: 'AVAILABLE'} — and the emulator returns only the new one.

Supporting: the check derives a store's state via GetContextStore and treats 404 ResourceNotFoundException as "DELETED"; the deleted id answers that 404, showing the record was removed from state rather than kept in State DELETED.

Smithy (com.amazonaws.networkmanager#NetworkManager): ContextStore.State -> ContextStoreState enum values [PENDING, AVAILABLE, UPDATING, DELETING, DELETED], "DELETED: The context store is deleted"; ListContextStores GET /context-stores -> ContextStores: ContextStoreList; DeleteContextStore DELETE /context-stores/{ContextStoreId} -> ContextStore.

## Steps to Reproduce
1. CreateGlobalNetwork and wait until DescribeGlobalNetworks reports State AVAILABLE.
2. CreateContextStore(GlobalNetworkId=<gn>) and wait until GetContextStore reports State AVAILABLE.
3. CreateContextStore again in the same global network — expect 402 ServiceQuotaExceededException "Maximum allowed resources exceeded." (emulator matches).
4. DeleteContextStore(ContextStoreId=<first>); poll until it is terminal.
5. CreateContextStore(GlobalNetworkId=<gn>) again — it succeeds and returns a new store id.
6. ListContextStores(GlobalNetworkId=<gn>) — expect TWO entries: the first store with State "DELETED" and the new store with State "AVAILABLE". The emulator returns only the new store.
7. GetContextStore(ContextStoreId=<first>) — expect 200 with State "DELETED"; the emulator answers 404 ResourceNotFoundException "Resource not found.".
