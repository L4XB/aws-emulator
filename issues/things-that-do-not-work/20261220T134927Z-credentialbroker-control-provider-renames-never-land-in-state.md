Issue-Source: trace-sweep-divergence
Issue-Trace: credentialbroker-control-provider-names-type-and-pool-updates
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: credentialbroker-control-provider-names-type-and-pool-updates
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control|GetCredentialProvider|2xx->2xx|$.name
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.createdAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderArn
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderId
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.credentialProviderPoolId
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.name
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.providerConfiguration
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.providerType
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.status
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|$.updatedAt
Issue-Key: credentialbroker-control|CreateCredentialProvider|2xx->4xx|status
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->2xx|$.items[*].credentialProviderArn
Issue-Key: credentialbroker-control|ListCredentialProviders|2xx->2xx|$.items[*].credentialProviderId
Issue-Related: 20261217T142433Z-credentialbroker-control-pool-and-provider-projections-omit-encryptionconfiguration.md
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: e5c685ab603c485d5fb0f3c816f47ed2d6a6fac6

# credentialbroker-control: provider renames never land in state, so reads serve the old name and the renamed-away name stays taken

> _Note: this issue was identified against the code base at commit `e5c685ab603c485d5fb0f3c816f47ed2d6a6fac6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialProvider, CreateCredentialProvider, ListCredentialProviders

## Description
THREE net-new root causes in the CredentialBroker Control emulator (sdkId 'CredentialBroker Control', com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane, restJson1), found replaying wire trace set simparity-wire-aws-v1. All three are the state-visible consequences of a provider rename that the emulator never applies: the stored provider keeps its original name, every read projects that stale name, and the name the rename should have freed stays reserved so it cannot be re-created. ALL THREE causes must be closed before this issue is submitted.

Relation to open issues: 20261217T142433Z-credentialbroker-control-updatecredentialproviderpool-and-updatecredentialprovider-are-unroutable-and.md owns the UpdateCredentialProvider/UpdateCredentialProviderPool call itself answering 500 AmbiguousService, and owns the POOL-side stale-name read. It carries NO replay key for any of the three PROVIDER-side clusters below, so they are net-new. Making the update routable is necessary but NOT sufficient: the handler must also mutate stored state and release the previous name, which is what these three causes verify. Note also that the same clusters carry createdAt/updatedAt precision diffs already owned by 20261217T105943Z-credentialbroker-control-pool-creates-omit-the-default-encryption.md — the timestamps are not part of this issue.

=== Cause 1 of 3: GetCredentialProvider projects the pre-rename name ===
AWS: Smithy: UpdateCredentialProvider is documented "Updates a CredentialProvider asynchronously. Supply only the fields to change; omitted fields are left unchanged (partial update) ... It returns the provider with a transitional status; poll GetCredentialProvider to observe the transition." GetCredentialProvider (POST /GetCredentialProvider, @readonly, 200) returns name (ProviderName, @required, @length 1..128, @pattern ^[a-zA-Z0-9_.-]{1,128}$). Recorded behavior: after a rename of the provider's name member, the very next GetCredentialProvider returns $.name equal to the NEW name supplied to UpdateCredentialProvider.
Emulator: returns 200 with $.name still set to the name the provider was created with — the rename is not reflected in the read model at all.
Why: the documented way to observe an asynchronous update completing is to poll GetCredentialProvider. A client that polls for the new name polls forever, and any client keying a provider by name reads a value that contradicts the update it just issued.
Fix: the UpdateCredentialProvider handler's state mutation (the provider record's name field in the service's state store), and the projection GetCredentialProvider reads from — not the serializer.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#12.

=== Cause 2 of 3: the renamed-away name is still reserved, so re-creating it answers 409 instead of 202 ===
AWS: Smithy: CreateCredentialProvider (POST /CreateCredentialProvider, http code 202); its name member is documented "Must be unique among the providers that CURRENTLY EXIST in the same pool. You can change it later with UpdateCredentialProvider." ConflictException (httpError 409, reason @required -> ConflictExceptionReason RESOURCE_ALREADY_EXISTS) therefore applies only while a provider currently holding that name exists. Recorded behavior: once the existing provider has been renamed away from a name, a CreateCredentialProvider using that name SUCCEEDS with HTTP 202 and a freshly allocated credentialProviderId/credentialProviderArn (arn form arn:aws:credentialbroker:<region>:<account>:credentialproviderpool/<poolId>/credentialprovider/<newProviderId>), providerType API_KEY and a transitional status.
Emulator: answers HTTP 409 ConflictException because its uniqueness index still holds the pre-rename name, so a name no provider currently holds is treated as taken.
Why: rename-then-reuse is the normal way to recycle a provider name. A client gets a hard conflict for a name that is free, and no retry ever clears it, so the workflow is unrecoverable rather than merely delayed.
Fix: the name-uniqueness index in the provider state store — an update must release the old key and claim the new one; CreateCredentialProvider's conflict check must consult the current names only.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#13.

=== Cause 3 of 3: ListCredentialProviders lists the stale provider instead of the one the create should have added ===
AWS: Smithy: ListCredentialProviders (POST /ListCredentialProviders, @readonly, 200, paginated items/nextToken) returns items (@required) of provider summaries carrying credentialProviderId (@pattern ^[a-z0-9]{1,64}$) and credentialProviderArn. Recorded behavior: after the rename and the successful re-create, the listing's first item is the NEWLY created provider — its credentialProviderId and credentialProviderArn are the ones the preceding CreateCredentialProvider returned.
Emulator: the listing's first item is still the originally created provider (the id allocated before the rename), because cause 2 prevented the new provider from being created at all.
Why: a client that creates a provider and then lists to confirm sees its create missing and an unrelated provider in its place, so reconciliation loops delete or re-create the wrong resource.
Fix: follows from cause 2 (the create must succeed and be inserted into the pool's provider collection); verify the listing projection orders and reports the current set after a rename.
Traces: credentialbroker-control-provider-names-type-and-pool-updates#task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 9 fixtures replayed, 131 steps, 43 passed, score 32.8%). Fixture credentialbroker-control-provider-names-type-and-pool-updates creates an API_KEY provider (setup#3), renames it with UpdateCredentialProvider (task#11), then reads, re-creates the freed name and lists.

Cause 1 — credentialbroker-control-provider-names-type-and-pool-updates#task#12, GetCredentialProvider, expected 200 / actual 200:
  $.name: value_mismatch (expected the renamed-to name, got the create-time name)
  (the cluster also reports $.createdAt/$.updatedAt precision diffs, owned elsewhere)

Cause 2 — credentialbroker-control-provider-names-type-and-pool-updates#task#13, CreateCredentialProvider, expected 202 / actual 409:
  status: expected 202, got 409 (ConflictException)
  $.credentialProviderArn, $.credentialProviderId, $.credentialProviderPoolId, $.name, $.providerConfiguration, $.providerType, $.status, $.createdAt, $.updatedAt: all missing, because an error body was returned instead of the create response

Cause 3 — credentialbroker-control-provider-names-type-and-pool-updates#task#15, ListCredentialProviders, expected 200 / actual 200:
  $.items[0].credentialProviderId: value_mismatch (expected the id of the provider created at task#13, got the pre-rename provider's id)
  $.items[0].credentialProviderArn: value_mismatch (expected the arn of that new provider, got the pre-rename provider's arn)

The concrete ids, arns and timestamps in these diffs are per-run values of the emulator's allocator and are not the requirement; the requirements are the stale-vs-renamed name, the 202-vs-409 status on a freed name, and the listing reflecting the current provider set.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator, fixture credentialbroker-control-provider-names-type-and-pool-updates:
1. setup#3: POST /CreateCredentialProvider in the pool with name A (API_KEY configuration).
2. task#11: POST /UpdateCredentialProvider renaming that provider to name B (this call itself 500s today; that routing defect is owned by the open UpdateCredentialProviderPool/UpdateCredentialProvider issue — fix routing first, then observe the state).
3. Cause 1 — task#12: POST /GetCredentialProvider for that provider and read $.name; it must be B, the emulator returns A.
4. Cause 2 — task#13: POST /CreateCredentialProvider with name A; it must succeed with HTTP 202 and a new credentialProviderId/Arn, the emulator returns 409 ConflictException.
5. Cause 3 — task#15: POST /ListCredentialProviders for the pool; $.items[0].credentialProviderId/credentialProviderArn must be the provider created in step 4, the emulator still reports the pre-rename provider.
