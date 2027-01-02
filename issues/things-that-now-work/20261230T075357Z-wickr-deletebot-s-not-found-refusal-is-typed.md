Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wickr.delete-bot-non-numeric-bot-id-rejected
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr.delete-bot-non-numeric-bot-id-rejected|run#26|AssertionError|assert again == ("404", 404, "Bot not found"), (
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: f4d93d538a5cbeefa7ab4072998cb0a893b017aa

# wickr DeleteBot's not-found refusal is typed ResourceNotFoundError where AWS serves it untyped (error code 404), diverging from GetBot's own refusal of the same bot

> _Note: this issue was identified against the code base at commit `f4d93d538a5cbeefa7ab4072998cb0a893b017aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBot

## Description
REOPENS 20261229T150541Z-wickr-refusals-take-the-wrong-class-status-and.md: its fix left the call refused. That issue's Cause 1 required DeleteBot to stop refusing an unresolvable botId at the model's constraint boundary and to answer the bot's own not-found class instead. The status (404) and the sentence ('Bot not found') now land, and the behavioral check gets that far — but the refusal is still served in the wrong wire CLASS, so the call is still refused with an error code no AWS client sees for this surface. One cause.

Cause 1 of 1: DeleteBot's not-found refusal carries an error-shape discriminator, so a client reads the error code as `ResourceNotFoundError` where AWS's wickr admin API serves this refusal untyped and the code resolves to the bare status `404` (failing check: wickr.delete-bot-non-numeric-bot-id-rejected).

AWS: Smithy binds DeleteBot$botId as an @httpLabel BotId (@length 1..10, @pattern ^[0-9]+$) on DELETE /networks/{networkId}/bots/{botId}, and the operation models ResourceNotFoundError @httpError(404) for a resource that "doesn't exist or has been deleted". Recorded behavior: a DeleteBot naming a botId this network holds no bot for — including a bot this very caller just deleted — is refused with HTTP 404 and the message `Bot not found`, and the response names NO error shape: there is no x-amzn-errortype discriminator beside the status, so an SDK falls back to the status itself and reports the error code as `404`. The sentence is wholly fixed text: it names neither the submitted botId nor the networkId. This is the SAME refusal, in the same class and the same words, that GetBot states for the same bot — the check asserts both as the triple ('404', 404, 'Bot not found') and the GetBot half of that assertion already passes against this emulator, so the two operations' refusals of one resource disagree only here.

Emulator: GetBot's 404 is finished through crate::service::finished_bot_read -> untyped_refusal::untyped (service.rs), which strips the error-shape discriminator at untyped_bot_refusal::GONE_BOT_STATUS; DeleteBot is fronted only by resolved_id_label::ResolvedIdLabel with response_envelope::enveloped and no untyped finishing step, so the modeled ResourceNotFoundError raised by delete_bot.rs's gone(BOT_GONE_MESSAGE) is serialized through the framework's typed JSON error channel with its shape name on the wire. Observed: DeleteBot on the just-deleted botId answered error code 'ResourceNotFoundError' with HTTP 404 and message 'Bot not found', where ('404', 404, 'Bot not found') is required.

Why: a client branching on the error code takes the wrong branch. Idempotent teardown and delete-if-exists loops written against AWS swallow the code `404` for this API and re-raise anything else, so against the emulator they re-raise a delete that AWS reports as already-done and abort the cleanup; conversely a client that caught `ResourceNotFoundError` here would not catch the real service's refusal. Error-code equality between GetBot's and DeleteBot's refusal of one bot is also part of the contract — a caller that resolves a bot's existence by either call must be able to compare the two codes.

Fix: the wire class of DeleteBot's not-found refusal, in the service's answer-finishing seam — services/service-com-amazonaws-wickr-wickradminapi/src/service.rs must front DeleteBot with the same untyped finishing step GetBot uses (finished_answer::FinishedOperation over untyped_refusal::untyped at the bot refusal's status) rather than plain response_envelope::enveloped, so the 404 this handler raises leaves with the status and the sentence alone. The status, the message and the handler's resolution of the id stay as they are; only the discriminator must go. Note that service.rs's own doc comment already states the rule — "not the refusal a bot read states for a bot it cannot report" — but applies it to GetBot only, while the recorded wire shows it covering this API's bot refusal wherever it is stated.

Traces: wickr.delete-bot-non-numeric-bot-id-rejected (the check's earlier assertions — BadRequestError/400 'Invalid botId' for a lettered botId, the bot surviving the refused delete, the digit-id delete answering 'success', and GetBot afterwards answering ('404', 404, 'Bot not found') — all pass; it fails only on the second DeleteBot).

## Evidence
From this suite's replay of this checkout (wickr 9/17 passed, 8 failed; the other 7 failures are marked OWNED by 20261229T135829Z-wickr-network-settings-and-security-group-projections-diverge.md and are not part of this issue).

wickr.delete-bot-non-numeric-bot-id-rejected, check line 119:
  Expected: DeleteBot(networkId, botId) for a botId whose bot was already deleted -> (error code '404', HTTP 404, message 'Bot not found').
  Actual:   AssertionError: DeleteBot on the deleted id answered ('ResourceNotFoundError', 404, 'Bot not found'), expected ('404', 404, 'Bot not found').
  The status and the message are right; only the error code diverges. 'Bot not found' is fixed text in both; the networkId and botId shown in any one run are that run's values and are not part of the response.

The immediately preceding assertion in the same check (line 271) requires the identical triple from GetBot on the same deleted botId and PASSES, which isolates the divergence to DeleteBot's serialization rather than to the store or to the sentence.

Source of the asymmetry:
  services/service-com-amazonaws-wickr-wickradminapi/src/service.rs lines 203-210: finished_bot_read() = response_envelope::enveloped(untyped_refusal::untyped(resp, untyped_bot_refusal::GONE_BOT_STATUS)) — used for get_bot (lines 242-247).
  services/service-com-amazonaws-wickr-wickradminapi/src/service.rs lines 254-259: delete_bot = resolved_id_label::ResolvedIdLabel::new(ResponseEnvelopeOperation::new(), BOT_ID_LABEL, crate::state::BOT_GONE_MESSAGE, response_envelope::enveloped) — no untyped step, so the typed error channel answers.
  services/service-com-amazonaws-wickr-wickradminapi/src/ops/delete_bot.rs lines 187-189 and 211-216: the handler returns gone(crate::state::BOT_GONE_MESSAGE) = ResourceNotFoundError { message: 'Bot not found' }.
  Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json): DeleteBot and GetBot declare the identical error set including ResourceNotFoundError @httpError(404); ResourceNotFoundError carries a single `message` member.

## Steps to Reproduce
Against the emulator's Wickr Admin API endpoint in us-east-1 (the only Region this API is served from):
 1. CreateNetwork(networkName=<1-20 chars>, accessLevel='STANDARD') -> networkId (8 digits).
 2. ListSecurityGroups(networkId) -> the default security group's id.
 3. CreateBot(networkId, username=<policy-compliant handle>, displayName=<any>, groupId=<default group id>, challenge=<policy-compliant password>) -> botId (digits).
 4. DeleteBot(networkId, botId) -> 200 with message 'success'.
 5. GetBot(networkId, botId) -> refused; the SDK reports error code '404', HTTP 404, message 'Bot not found'. (Correct today.)
 6. DeleteBot(networkId, botId) again -> emulator refuses with error code 'ResourceNotFoundError', HTTP 404, message 'Bot not found'. AWS refuses with error code '404' (no x-amzn-errortype on the response), HTTP 404, message 'Bot not found'.
 Inspect the raw response of step 6 versus step 5: step 5 carries no error-shape discriminator header, step 6 carries x-amzn-errortype: ResourceNotFoundError.
 The same divergence appears for any botId that names no bot of the network (never created, or belonging to another network), not only one just deleted.
