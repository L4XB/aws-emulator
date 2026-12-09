Issue-Source: trace-sweep-divergence
Issue-Trace: lexv2-bot-alias-listing-and-removal
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lexv2-bot-alias-listing-and-removal lex-models-v2-test-set-import-update-and-listing lexv2-built-in-intent-as-parent-intent lexv2-built-in-slot-type-as-slot-type lex-models-v2-bot-locale-update-then-delete lex-models-v2-import-spec-sibling-refusals
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|DeleteBotAlias|4xx->2xx|$.message
Issue-Key: lexv2-models|DeleteBotAlias|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|DeleteBotAlias|4xx->2xx|status
Issue-Key: lexv2-models|CreateBotAlias|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|CreateBotAlias|4xx->4xx|status
Issue-Key: lexv2-models|UpdateTestSet|4xx->4xx|$.message
Issue-Key: lexv2-models|UpdateTestSet|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|UpdateTestSet|4xx->4xx|status
Issue-Key: lexv2-models|CreateIntent|4xx->2xx|$.message
Issue-Key: lexv2-models|CreateIntent|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|CreateIntent|4xx->2xx|status
Issue-Key: lexv2-models|CreateSlot|4xx->2xx|$.message
Issue-Key: lexv2-models|CreateSlot|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: lexv2-models|CreateSlot|4xx->2xx|status
Issue-Key: lexv2-models|UpdateBotLocale|4xx->4xx|$.message
Issue-Key: lexv2-models|DescribeImport|4xx->4xx|$.message
Issue-Related: 20261209T204622Z-lexv2-models-list-pages-order-items-wrongly-and.md
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# lexv2-models refusal paths accept calls AWS refuses and answer the wrong error class and message

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBotAlias

## Description
Eight divergence clusters, 7 causes, all on the lexmodelsv2 refusal path: three calls AWS refuses are accepted and mutate state, two refusals carry the wrong error class and status, and two carry emulator-authored message text.

Cause 1 of 7: DeleteBotAlias destroys the built-in test alias TSTALIASID instead of refusing it, and ListBotAliases then omits TestBotAlias.
AWS: every bot owns a built-in TestBotAlias (botAliasId TSTALIASID serving DRAFT) that cannot be deleted. Smithy DeleteBotAlias models ValidationException (400) and its botAliasId pattern ^(\bTSTALIASID\b|[0-9a-zA-Z]+)$ singles that id out; AWS answers 400 with the fixed message "Cannot delete TestBotAlias" (no variable part), the alias stays Available on DRAFT, and it keeps appearing in ListBotAliases with description "test bot alias".
Emulator: the call is accepted with 202 and the alias is removed, after which the ListBotAliases page for that bot contains no TestBotAlias summary at all.
Why: TSTALIASID is the only way to converse with a DRAFT bot and is service-assigned, so nothing can recreate it: one over-broad cleanup loop permanently breaks every lexv2-runtime call against the bot's draft.
Fix: reject the reserved alias id in the DeleteBotAlias handler of the lexmodelsv2 crate before touching state.
Traces: lexv2-bot-alias-listing-and-removal#task#9 (the accepted delete) and #task#12 (the listing that consequently lost TestBotAlias).

Cause 2 of 7: CreateBotAlias with a name the bot already uses is refused as ConflictException/409 instead of PreconditionFailedException/412.
AWS: Smithy CreateBotAlias models both ConflictException (409) and PreconditionFailedException (412). A duplicate alias name is refused with PreconditionFailedException (412) and the message "Bot Alias with name <botAliasName> already exists. Use another name." — fixed text with the requested botAliasName interpolated.
Emulator: status 409 with x-amzn-errortype ConflictException (the message text already matches).
Why: SDK callers branch on the modeled error shape, and a ConflictException is normally treated as a transient resource-state conflict worth retrying, so a client loops on a permanent naming failure instead of renaming.
Fix: the duplicate-name branch of the CreateBotAlias handler in the lexmodelsv2 crate — return the PreconditionFailedException variant.
Traces: lexv2-bot-alias-listing-and-removal#task#7.

Cause 3 of 7: UpdateTestSet on a test set that no longer exists is answered as a name conflict.
AWS: Smithy UpdateTestSet models ConflictException (409), PreconditionFailedException (412) and ValidationException (400). For a testSetId that does not exist, AWS refuses with PreconditionFailedException (412) and the service's fixed not-found sentence "Failed to retrieve resource since it does not exist" (no variable part) — the update's testSetName is irrelevant to that decision.
Emulator: 412 is never reached; the call is refused 409 ConflictException "Test Set with name <testSetName> already exists. Use another name." — the emulator checks the new name against existing test sets before resolving the target test set, so a missing target is reported as a naming collision.
Why: the client is told to rename when the resource is actually gone; retry-with-a-new-name loops forever and a deletion that already happened is masked as a conflict.
Fix: the UpdateTestSet handler in the lexmodelsv2 crate — resolve testSetId (and refuse 412 with the not-found sentence) before the name-uniqueness check, and exclude the target itself from that check.
Traces: lex-models-v2-test-set-import-update-and-listing#task#14.

Cause 4 of 7: CreateIntent accepts an unknown built-in parent intent signature.
AWS: Smithy CreateIntent models parentIntentSignature (IntentSignature) and ValidationException (400). A signature that is not a published built-in intent is refused 400 with the message "The <parentIntentSignature> in parent intent signature is invalid. Unknown parent intent signature." — fixed text wrapped around the signature taken from the request, and no intent is created.
Emulator: the request is accepted with 200 and an intent derived from a non-existent built-in intent is stored.
Why: a typo in a built-in signature (e.g. a name that is not in ListBuiltInIntents) silently produces an intent with no parent behaviour; the locale then builds and behaves differently from AWS, where the bot could never have been authored.
Fix: validate parentIntentSignature against the built-in intent catalogue in the CreateIntent handler of the lexmodelsv2 crate.
Traces: lexv2-built-in-intent-as-parent-intent#task#10.

Cause 5 of 7: CreateSlot accepts a slot whose parent intent does not exist.
AWS: CreateSlot's intentId is a required httpLabel and the operation models PreconditionFailedException (412). When the addressed intent does not exist in that bot/version/locale, AWS refuses 412 with the fixed message "Failed to retrieve parent resource since it does not exist" (no variable part) and creates nothing.
Emulator: the call answers 200 and creates the slot, orphaned under an intent id that was never created.
Why: a client that mis-sequences its writes (or references a deleted intent) is told the slot exists; the slot is unreachable at runtime and never surfaces in ListSlots for any real intent, so the error only appears much later as a build or dialog failure.
Fix: resolve the parent intent before writing in the CreateSlot handler of the lexmodelsv2 crate.
Traces: lexv2-built-in-slot-type-as-slot-type#task#11.

Cause 6 of 7: UpdateBotLocale on a missing locale says "parent resource" where AWS says "resource".
AWS: Smithy UpdateBotLocale models PreconditionFailedException (412). When the addressed locale itself does not exist (its bot does), AWS refuses 412 with the fixed sentence "Failed to retrieve resource since it does not exist" — no variable part, and no mention of a parent.
Emulator: the status and class are right but the message reads "Failed to retrieve parent resource since it does not exist", which misreports which resource is missing (the bot is fine; the locale is gone).
Why: recovery logic reading the sentence recreates the wrong resource (the bot) and text-matching clients fail to recognise the refusal; the emulator also emits two different sentences for the same state across sibling operations.
Fix: the missing-locale branch of the UpdateBotLocale handler in the lexmodelsv2 crate — use the service's own not-found sentence. The same "parent resource" wording on UpdateBotAlias/UpdateIntent is already filed behaviourally as cause 5 of 20261209T132124Z-lexv2-models-7-net-new-causes-in-refusal.md; that issue does not name UpdateBotLocale and does not carry this fixture step.
Traces: lex-models-v2-bot-locale-update-then-delete#task#8.

Cause 7 of 7: DescribeImport's not-found body carries the emulator's generic sentence for this request.
AWS: Smithy DescribeImport models ResourceNotFoundException (404). For the recorded request (a well-formed importId that names no import of the caller's) AWS answered 404 with "Failed to retrieve resource since it does not exist".
Emulator: 404 with "Unable to describe the specified Resource because it couldn't be found" — a single hard-coded sentence used for every DescribeImport miss regardless of which lookup failed.
Why: clients and operators that key on the service's not-found sentence to distinguish "the import never existed" from other 404 causes cannot; the emulator's one-size sentence collapses the two cases AWS words differently.
Fix: the DescribeImport not-found branch in the lexmodelsv2 crate — select the sentence AWS uses for this lookup instead of a single constant.
Traces: lex-models-v2-import-spec-sibling-refusals#task#4.

Relation to open issues: 20261209T132124Z-lexv2-models-7-net-new-causes-in-refusal.md covers the TSTALIASID delete and the CreateBotAlias duplicate-name class as BEHAVIORAL checks and carries no wire fixture step for them, so causes 1 and 2 above are filed here with their replay keys; causes 3-7 appear in no open issue. 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md owns the ListTestExecutions-sortBy and DeleteCustomVocabulary clusters, which are excluded from this bundle.

## Evidence
Replay of simparity-wire-aws-v1. Ids, names and name suffixes below are one run's variable parts filling the message templates.

Cause 1 — lexv2-bot-alias-listing-and-removal task#9 DeleteBotAlias: expected 400 with "$.message" == "Cannot delete TestBotAlias" and an x-amzn-errortype header; actual 202 with no message and no errortype header ("status: expected 400, got 202"). The follow-on step task#12 ListBotAliases 200 -> 200 then reports "$.botAliasSummaries[0]: missing (expected {'botAliasId': 'TSTALIASID', 'botAliasName': 'TestBotAlias', 'botAliasStatus': 'Available', 'botVersion': 'DRAFT', 'description': 'test bot alias', ...}, got None)".

Cause 2 — lexv2-bot-alias-listing-and-removal task#7 CreateBotAlias: "status: expected 412, got 409" and "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')"; the message body already matched.

Cause 3 — lex-models-v2-test-set-import-update-and-listing task#14 UpdateTestSet: "status: expected 412, got 409"; "$.message: value_mismatch (expected 'Failed to retrieve resource since it does not exist', got 'Test Set with name sim2real-probe-lexv2-ts-renamed-e6082713 already exists. Use another name.')"; "$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ConflictException')". The name in the actual message is the request's own testSetName.

Cause 4 — lexv2-built-in-intent-as-parent-intent task#10 CreateIntent: expected 400 with "$.message" == "The AMAZON.HelperIntent in parent intent signature is invalid. Unknown parent intent signature."; actual 200 with no message and no errortype header. "AMAZON.HelperIntent" is the request's parentIntentSignature (the fixed text is "The " + signature + " in parent intent signature is invalid. Unknown parent intent signature.").

Cause 5 — lexv2-built-in-slot-type-as-slot-type task#11 CreateSlot: expected 412 with "$.message" == "Failed to retrieve parent resource since it does not exist"; actual 200, no message, no errortype header.

Cause 6 — lex-models-v2-bot-locale-update-then-delete task#8 UpdateBotLocale 412 -> 412: "$.message: value_mismatch (expected 'Failed to retrieve resource since it does not exist', got 'Failed to retrieve parent resource since it does not exist')".

Cause 7 — lex-models-v2-import-spec-sibling-refusals task#4 DescribeImport 404 -> 404: "$.message: value_mismatch (expected 'Failed to retrieve resource since it does not exist', got \"Unable to describe the specified Resource because it couldn't be found\")".

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): DeleteBotAlias errors ValidationException(400)/ConflictException(409)/PreconditionFailedException(412), botAliasId pattern ^(\bTSTALIASID\b|[0-9a-zA-Z]+)$, success code 202; CreateBotAlias errors ConflictException(409)+PreconditionFailedException(412); UpdateTestSet errors ConflictException(409)/PreconditionFailedException(412)/ValidationException(400); CreateIntent parentIntentSignature->IntentSignature, errors ValidationException(400)/PreconditionFailedException(412); CreateSlot intentId required httpLabel, errors PreconditionFailedException(412)/ValidationException(400); UpdateBotLocale errors PreconditionFailedException(412); DescribeImport errors ResourceNotFoundException(404).

## Steps to Reproduce
Cause 1: on any bot, DeleteBotAlias(botId, botAliasId="TSTALIASID") -> expect 400 ValidationException "Cannot delete TestBotAlias"; then ListBotAliases(botId) -> expect the TestBotAlias summary still present and Available on DRAFT.
Cause 2: CreateBotAlias(botId, botAliasName=A); wait Available; CreateBotAlias(botId, botAliasName=A) again -> expect 412 PreconditionFailedException "Bot Alias with name A already exists. Use another name."
Cause 3: import/create a test set, UpdateTestSet to rename it, DeleteTestSet it, then UpdateTestSet(testSetId=<deleted id>, testSetName=<the renamed name>) -> expect 412 PreconditionFailedException "Failed to retrieve resource since it does not exist".
Cause 4: CreateIntent(botId, "DRAFT", localeId, intentName=N, parentIntentSignature="AMAZON.HelperIntent") -> expect 400 ValidationException "The AMAZON.HelperIntent in parent intent signature is invalid. Unknown parent intent signature." and no intent created.
Cause 5: CreateSlot(botId, "DRAFT", localeId, intentId=<an id no intent in that locale holds>, slotName, valueElicitationSetting) -> expect 412 PreconditionFailedException "Failed to retrieve parent resource since it does not exist".
Cause 6: create a bot locale, DeleteBotLocale, wait until DescribeBotLocale no longer finds it, then UpdateBotLocale on that locale -> expect 412 with "Failed to retrieve resource since it does not exist" (no "parent").
Cause 7: DescribeImport(importId=<well-formed 10-char id that names no import>) -> expect 404 "Failed to retrieve resource since it does not exist".
