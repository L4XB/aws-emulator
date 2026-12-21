Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: credentialbroker-control.pool-delete-refused-while-provider-exists credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider
Issue-Shape-Id: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Key: credentialbroker-control.pool-delete-refused-while-provider-exists|_message_reads#25|AssertionError|assert shaped and f"[{pool_id}]" in message, (
Issue-Key: credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider|run#44|AssertionError|assert (gone[0], _generic(gone[1], pool_id)) == (_GONE, "CredentialProviderPool [<pool>] not found"), (
Issue-Finder-Service: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Trace-Services: com.amazonaws.credentialbrokercontrol#AWSTesseraControlPlane
Issue-Commit: c38b9b09cc33b7a023ef3e51193ccf9c6b3fbae3

# credentialbroker-control: the pool ResourceNotFoundException message is emulator-authored, so delete-and-wait clients never see AWS's 'CredentialProviderPool [<id>] not found'

> _Note: this issue was identified against the code base at commit `c38b9b09cc33b7a023ef3e51193ccf9c6b3fbae3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialProviderPool

## Description
One net-new root cause in the CredentialBroker Control emulator (crate services/service-com-amazonaws-credentialbrokercontrol-awstesseracontrolplane), grounded in two failing behavioral checks that both now get PAST the pool-delete conflict guard and fail only on the wording of the 404 body.

=== Cause 1 of 1: the pool not-found refusal message does not use AWS's wording ===
AWS: Smithy (com-amazonaws-credentialbrokercontrol-awstesseracontrolplane.json): GetCredentialProviderPool is POST /GetCredentialProviderPool (success 200) and declares ResourceNotFoundException with errorKind client, httpError 404; its input member credentialProviderPoolIdentifier -> CredentialProviderPoolIdentifier is @required, @length 1..256 and accepts either a bare pool id ([a-z0-9]{1,64}) or the pool ARN. DeleteCredentialProviderPool (POST, success 202, status DELETING) is the asynchronous delete whose completion is observed by polling GetCredentialProviderPool until it answers that not-found error, so this message is on the hot path of every delete-and-wait client. Recorded behavior: HTTP 404, code ResourceNotFoundException, message 'CredentialProviderPool [<poolId>] not found'. Fixed text of that template: 'CredentialProviderPool [' ... '] not found'. The single variable part is the pool identifier, taken from the request exactly as the caller spelled it and wrapped in square brackets; nothing else (no account id, no region, no resource-type noun) belongs in it.
Emulator: the status (404) and the code (ResourceNotFoundException) are correct, but the message reads 'No credential provider pool with identifier <poolId> exists in account <account-id>.' — a completely different sentence: it drops the bracketed-identifier form, renames the resource to lower-case prose, and appends an account id AWS does not mention.
Why: a client that polls the read to observe an asynchronous pool delete, or that surfaces/greps/branches on the refusal text, sees a sentence AWS never emits; tooling that parses the bracketed resource identifier out of the message to report which pool is gone extracts nothing. Because this is the one refusal every delete-and-wait sequence ends on, it is the most frequently hit refusal in the service.
Fix: the shared refusal module of this crate — the pool-not-found refusal constructor it serves from state.rs, reached from the GetCredentialProviderPool handler (and from every other operation that resolves a pool identifier) — not the handler bodies. Its sibling provider-not-found refusal should be given the same treatment in the same change.
Traces: credentialbroker-control.pool-delete-refused-while-provider-exists (asserts the final read after the emptied pool's delete), credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider (asserts the same read at the end of the dependency sequence).

Related already-filed issues that do NOT cover these two checks: the open behavioral issue 20261217T110308Z-credentialbroker-control-8-net-new-causes-every-shared.md describes the same wording family as its cause 3, but it carries the replay key of credentialbroker-control.get-deleted-credential-provider-pool-rejected-not-found and of an EARLIER failure point of pool-delete-refused-while-provider-exists (the now-fixed delete-cascade assertion), so neither check replayed here is gated by it; the open wire issue 20261217T142433Z-credentialbroker-control-refusal-bodies-diverge-validation-messages-echo.md describes it as its cause 10 against the wire corpus only. Fixing the shared constructor closes all of them, but the two check ids below must be re-replayed here to confirm it.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1): credentialbroker-control 3/25 passed, 22 failed; 20 of those failures are already filed (unimplemented scaffold stubs ListCredentialProviderPools and TagResource, plus checks owned by open issues) and are not part of this issue. The 2 remaining failing checks are this one cause.

credentialbroker-control.pool-delete-refused-while-provider-exists — the check reaches its last step: DeleteCredentialProviderPool on a pool that still holds a provider is now correctly refused ConflictException / RESOURCE_STATE_CONFLICT with 'Cannot delete CredentialProviderPool [<poolId>]: child providers exist', both resources stay READY, the provider is deleted and the pool delete then answers 202/DELETING. The failure is on the final read:
  expected: ('ResourceNotFoundException', message starting 'CredentialProviderPool [', ending '] not found' and containing '[<poolId>]')
  actual:   ('ResourceNotFoundException', 'No credential provider pool with identifier cpp0000000000001 exists in account 000000000000.')
  AssertionError: refusal message 'No credential provider pool with identifier cpp0000000000001 exists in account 000000000000.' is not 'CredentialProviderPool ['...'] not found' naming the pool

credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider — same final read, after the dependency sequence (pool + provider ARNs, conflict refusal, provider delete, pool delete 202/DELETING all matched):
  expected: ('ResourceNotFoundException', 'CredentialProviderPool [<pool>] not found')
  actual:   ('ResourceNotFoundException', 'No credential provider pool with identifier cpp0000000000001 exists in account 000000000000.')
  AssertionError: reading the deleted pool answered 'ResourceNotFoundException' 'No credential provider pool with identifier cpp0000000000001 exists in account 000000000000.'

(The pool id and the account id above are this run's values filling the template's variable slot; the requirement is the template, not those values.)

## Steps to Reproduce
Replay these behavioral checks against the emulator (service credentialbroker-control):
1. credentialbroker-control.pool-delete-refused-while-provider-exists — CreateCredentialProviderPool, wait READY; CreateCredentialProvider (apiKeyConfiguration with an inline apiKey), wait READY; DeleteCredentialProviderPool (must be refused ConflictException/RESOURCE_STATE_CONFLICT, both still READY); DeleteCredentialProvider and wait until it is gone; DeleteCredentialProviderPool again (202, status DELETING); then poll GetCredentialProviderPool for the pool and read the 404 body's message — it must read exactly 'CredentialProviderPool [<the identifier sent in the request>] not found'.
2. credentialbroker-control.pool-delete-rejected-while-it-holds-a-provider — the same sequence with a Secrets-Manager-referenced API key; it ends on the identical GetCredentialProviderPool 404 read.
Directly: POST /GetCredentialProviderPool with credentialProviderPoolIdentifier set to any pool id that does not exist (or one just deleted) and compare $.message to AWS's template.
