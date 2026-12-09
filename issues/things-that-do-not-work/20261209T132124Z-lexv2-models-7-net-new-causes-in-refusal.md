Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.delete-bot-version-rejected-while-an-alias-points-to-it lexv2-models.delete-bot-version-rejected-while-an-alias-uses-it cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected lexv2-models.delete-bot-alias-drops-it-from-reads-and-frees-its-name lexv2-models.delete-bot-alias-rejects-the-built-in-test-alias lexv2-models.deleted-bot-describe-and-update-rejected lexv2-models.deleted-bot-alias-is-not-found-and-leaves-the-alias-list lexv2-models.deleted-intent-describe-and-update-rejected lexv2-models.start-import-rejects-test-set-name-already-taken lexv2-models.test-set-overwrite-import-rejects-tags-and-replaces-records
Issue-Key: lexv2-models.delete-bot-version-rejected-while-an-alias-points-to-it|run#21|AssertionError|assert (code, message) == (
Issue-Key: lexv2-models.delete-bot-version-rejected-while-an-alias-uses-it|run#10|AssertionError|assert got == ("ConflictException",
Issue-Key: cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected|run#30|AssertionError|assert refused == in_use, (
Issue-Key: lexv2-models.delete-bot-alias-drops-it-from-reads-and-frees-its-name|run#17|AssertionError|assert (code, message) == (
Issue-Key: lexv2-models.delete-bot-alias-rejects-the-built-in-test-alias|_rejection#20|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {out!r}")
Issue-Key: lexv2-models.deleted-bot-describe-and-update-rejected|run#32|AssertionError|assert updated == ("PreconditionFailedException", "Failed to retrieve resource since it does not exist"), (
Issue-Key: lexv2-models.deleted-bot-alias-is-not-found-and-leaves-the-alias-list|run#27|AssertionError|assert refused == ("PreconditionFailedException", _NO_SUCH), (
Issue-Key: lexv2-models.deleted-intent-describe-and-update-rejected|run#28|AssertionError|assert updated == ("PreconditionFailedException",
Issue-Key: lexv2-models.start-import-rejects-test-set-name-already-taken|_refusal#28|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded with {answer!r}")
Issue-Key: lexv2-models.test-set-overwrite-import-rejects-tags-and-replaces-records|_refused#33|AssertionError|raise AssertionError(f"the call was expected to be refused but answered {answer!r}")
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# lexv2-models: 7 net-new causes in refusal fidelity — DeleteBotVersion/UpdateBot/UpdateIntent/UpdateBotAlias refusal messages are emulator-authored, CreateBotAlias duplicate-name uses the wrong error code, DeleteBotAlias deletes TSTALIASID, and StartImport skips two test-set validations

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteBotVersion

## Description
Seven independent root causes on the lexmodelsv2 control plane, all on the refusal path: the emulator either refuses with its own wording/code where AWS has fixed wording and a different modeled error, or accepts a call AWS refuses outright. Every one was reached from a healthy bot/alias/import, so the operations work — only their refusals diverge.

Cause 1 of 7: DeleteBotVersion refuses an aliased version with an emulator-authored ConflictException message.
Failing checks: lexv2-models.delete-bot-version-rejected-while-an-alias-points-to-it, lexv2-models.delete-bot-version-rejected-while-an-alias-uses-it, cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected (that third check is listed under the `### cloudformation__lexv2-models` heading but fails on this lexmodelsv2 handler).
AWS: Smithy lexmodelsv2 DeleteBotVersion models ConflictException (HTTP 409) and skipResourceInUseCheck (httpQuery, default false). With skipResourceInUseCheck absent/false and an alias serving the version, AWS answers 409 ConflictException with the message "Resource in use: Bot version <botVersion> is being used by existing bot alias" — fixed text "Resource in use: Bot version " + the botVersion from the request + " is being used by existing bot alias"; no bot id and no alias id appear in it.
Emulator: the code is right (ConflictException) but the message is rewritten as "Version <botVersion> of bot <botId> is in use by bot alias(es) <botAliasId>; delete them first or set skipResourceInUseCheck" — it adds the bot id, the list of alias ids and remediation prose AWS does not emit.
Why: clients and test suites that match on the refusal text (and AWS's own documented phrasing) misclassify the refusal; the message also leaks alias ids AWS keeps out of this error.
Fix: the DeleteBotVersion handler's in-use refusal in the lexmodelsv2 crate's ops module — emit AWS's fixed sentence with only the requested version interpolated.
Traces: the three checks above.

Cause 2 of 7: CreateBotAlias with a name the bot already uses is refused with ConflictException instead of PreconditionFailedException.
Failing check: lexv2-models.delete-bot-alias-drops-it-from-reads-and-frees-its-name.
AWS: Smithy lexmodelsv2 CreateBotAlias models both ConflictException (409) and PreconditionFailedException (412). A duplicate alias name is refused with PreconditionFailedException and message "Bot Alias with name <botAliasName> already exists. Use another name." — fixed text with the botAliasName from the request interpolated.
Emulator: the message text matches, but the error code (and therefore the HTTP status) is ConflictException/409 instead of PreconditionFailedException/412.
Why: SDK callers branch on the modeled error shape, not the sentence; code that retries or renames on PreconditionFailedException never sees it, and a ConflictException is normally treated as a transient resource-state conflict worth retrying, so clients loop on a permanent naming failure.
Fix: the CreateBotAlias handler's duplicate-name branch in the lexmodelsv2 ops module — return the PreconditionFailedException variant.
Traces: that check, at the duplicate-create step after the alias reaches Available.

Cause 3 of 7: DeleteBotAlias deletes the built-in test alias TSTALIASID instead of refusing it.
Failing check: lexv2-models.delete-bot-alias-rejects-the-built-in-test-alias.
AWS: every bot has a built-in TestBotAlias (alias id TSTALIASID, serving DRAFT) that cannot be deleted; DeleteBotAlias(botAliasId=TSTALIASID) is refused with ValidationException (HTTP 400, modeled on this operation) and the fixed message "Cannot delete TestBotAlias" — no variable part. The alias stays Available, named TestBotAlias on version DRAFT, and keeps appearing in ListBotAliases.
Emulator: the call succeeds with HTTP 202 and body {"botAliasId": "TSTALIASID", "botId": "<botId>", "botAliasStatus": "Deleting"}, so the built-in test alias is destroyed.
Why: the test alias is the only way to converse with a DRAFT bot; a client (or an over-broad cleanup loop) can delete it, after which every lexv2-runtime call against TSTALIASID fails and nothing can recreate it, because TSTALIASID is service-assigned.
Fix: the DeleteBotAlias handler in the lexmodelsv2 ops module — reject the reserved alias id before touching state.
Traces: that check, which first deletes a customer-created alias successfully (so the happy path is intact) and then issues the same call for TSTALIASID.

Cause 4 of 7: UpdateBot on a deleted bot carries an emulator-authored message.
Failing check: lexv2-models.deleted-bot-describe-and-update-rejected.
AWS: once DeleteBot settles, UpdateBot is refused with PreconditionFailedException (412, modeled) and the service's fixed not-found sentence "Failed to retrieve resource since it does not exist" — fixed text with NO variable part (DescribeBot of the same bot answers ResourceNotFoundException with that identical sentence, which the emulator already gets right).
Emulator: the code is right (PreconditionFailedException) but the message is "Bot <botId> does not exist; check the botId and try again" — invented prose that interpolates the request's bot id.
Why: a client that distinguishes "gone" from other precondition failures by the service's documented sentence cannot; the message also differs between DescribeBot and UpdateBot for the same state, which AWS does not do.
Fix: the UpdateBot handler's missing-bot branch in the lexmodelsv2 ops module — use the service-wide not-found sentence.
Traces: that check, after the deleted bot stops being described.

Cause 5 of 7: UpdateBotAlias and UpdateIntent on a deleted resource say "parent resource" where AWS says "resource".
Failing checks: lexv2-models.deleted-bot-alias-is-not-found-and-leaves-the-alias-list, lexv2-models.deleted-intent-describe-and-update-rejected.
AWS: an update of a deleted child resource is refused with PreconditionFailedException (412, modeled on both operations) and the same fixed sentence "Failed to retrieve resource since it does not exist" (no variable part), while the corresponding Describe answers ResourceNotFoundException with that sentence.
Emulator: the code is right but the message reads "Failed to retrieve parent resource since it does not exist" for both UpdateBotAlias(botAliasId=<deleted alias>) and UpdateIntent(intentId=<deleted intent>) — the word "parent" is not in AWS's text, and it misreports which resource is missing (the alias/intent itself is gone; its bot and locale still exist).
Why: the message tells a client the wrong thing — that the bot or locale disappeared — so recovery logic recreates the wrong resource, and text-matching clients fail to recognise the refusal.
Fix: the UpdateBotAlias and UpdateIntent handlers' missing-resource branches in the lexmodelsv2 ops module (they share the not-found message helper) — the "parent resource" wording belongs to no AWS message on these operations.
Traces: the two checks above, each after its resource's delete settles and the matching Describe already answers correctly.

Cause 6 of 7: StartImport accepts a test-set import whose name an existing test set already holds.
Failing check: lexv2-models.start-import-rejects-test-set-name-already-taken.
AWS: Smithy lexmodelsv2 StartImport models ConflictException (409). With mergeStrategy FailOnConflict and a testSetImportResourceSpecification.testSetName an existing test set holds, AWS refuses with ConflictException and the message "Could not perform Import operation, since the Test Set (id: <testSetId>) with the same name <testSetName> already exists" — fixed text with the colliding test set's id (from state) and the requested testSetName interpolated. No import is recorded: DescribeImport of that importId then answers ResourceNotFoundException "Unable to describe the specified Resource because it couldn't be found", ListImports does not list it, and only one test set holds the name.
Emulator: the second StartImport is accepted with HTTP 202 and importStatus "InProgress", so a duplicate-named test set is created and the refused import is recorded.
Why: test-set names stop being unique, so later ListTestSets/StartTestExecution lookups by name are ambiguous, and a client that relies on FailOnConflict to detect a collision silently overwrites or duplicates data.
Fix: the StartImport handler's testSetImportResourceSpecification validation in the lexmodelsv2 ops module — check the name against existing test sets before accepting the job.
Traces: that check; its first import completes normally, so the import pipeline itself works.

Cause 7 of 7: StartImport accepts an Overwrite test-set import that carries testSetTags.
Failing check: lexv2-models.test-set-overwrite-import-rejects-tags-and-replaces-records.
AWS: tags may only be set when an import creates a test set. With mergeStrategy Overwrite and testSetImportResourceSpecification.testSetTags present, StartImport is refused with ValidationException (HTTP 400, modeled) and the fixed message "Tags are not supported when overwriting test set. Remove the tags and try your request again." — no variable part. The existing test set's records and numTurns are untouched, and the same import without testSetTags then replaces the records while the original tags stay on the test set.
Emulator: the tagged Overwrite import is accepted with HTTP 202 / importStatus "InProgress", so the records are replaced by a request AWS never runs.
Why: a client that accidentally re-sends its creation payload (tags included) on an Overwrite silently loses the test set's records instead of getting a 400 telling it to drop the tags.
Fix: the StartImport handler's validation of TestSetImportResourceSpecification against mergeStrategy in the lexmodelsv2 ops module.
Traces: that check, at the second (Overwrite, tagged) StartImport.

## Evidence
Suite simparity-behavioral-aws-v1, service heading `### lexv2-models` (33/75 passed). Values below that are ids, names or suffixes come from one run and are the template's variable parts, not requirements.

Cause 1 — expected (code, message) == ("ConflictException", "Resource in use: Bot version 1 is being used by existing bot alias"); actual ("ConflictException", "Version 1 of bot IV0AYTRP35 is in use by bot alias(es) V23LTPCW5M; delete them first or set skipResourceInUseCheck").
  - lexv2-models.delete-bot-version-rejected-while-an-alias-points-to-it [mismatch]: "AssertionError: deleting a version an alias points to gave 'ConflictException': 'Version 1 of bot IV0AYTRP35 is in use by bot alias(es) V23LTPCW5M; ...'"
  - lexv2-models.delete-bot-version-rejected-while-an-alias-uses-it [mismatch]: same tuple.
  - cloudformation__lexv2-models.deploy-cfn-lex-bot-alias-keeps-its-version-from-a-direct-delete-rejected [mismatch]: "AssertionError: deleting the aliased version answered ('ConflictException', 'Version 1 of bot IV0AYTRP35 is in use by bot alias(es) V23LTPCW5M; delete them first or set skipResourceInUseCheck')" where the check's expectation is the tuple ("ConflictException", "Resource in use: Bot version 1 is being used by existing bot alias").

Cause 2 — expected ("PreconditionFailedException", "Bot Alias with name staging already exists. Use another name."); actual ("ConflictException", "Bot Alias with name staging already exists. Use another name."). "staging" is the botAliasName the request sent. Check: lexv2-models.delete-bot-alias-drops-it-from-reads-and-frees-its-name [mismatch].

Cause 3 — expected a refusal ("ValidationException", "Cannot delete TestBotAlias"); actual HTTP 202 and body {'botAliasId': 'TSTALIASID', 'botId': 'IV0AYTRP35', 'botAliasStatus': 'Deleting'}. Check: lexv2-models.delete-bot-alias-rejects-the-built-in-test-alias [mismatch].

Cause 4 — expected ("PreconditionFailedException", "Failed to retrieve resource since it does not exist"); actual ("PreconditionFailedException", "Bot IV0AYTRP35 does not exist; check the botId and try again"). DescribeBot of the same deleted bot already returns the correct ResourceNotFoundException sentence in the same check. Check: lexv2-models.deleted-bot-describe-and-update-rejected [mismatch].

Cause 5 — expected ("PreconditionFailedException", "Failed to retrieve resource since it does not exist"); actual ("PreconditionFailedException", "Failed to retrieve parent resource since it does not exist") for both:
  - lexv2-models.deleted-bot-alias-is-not-found-and-leaves-the-alias-list [mismatch] on UpdateBotAlias(botId=<existing bot>, botAliasId=<deleted alias>, botAliasName="DoomedAlias").
  - lexv2-models.deleted-intent-describe-and-update-rejected [mismatch] on UpdateIntent(intentId=<deleted intent>, botId=<existing bot>, botVersion="DRAFT", localeId=<existing locale>).

Cause 6 — expected ("ConflictException", "Could not perform Import operation, since the Test Set (id: <testSetId>) with the same name <testSetName> already exists"); actual HTTP 202 with {'importId': 'EFXPDD5YP9', 'mergeStrategy': 'FailOnConflict', 'importStatus': 'InProgress', 'resourceSpecification': {'testSetImportResourceSpecification': {'testSetName': 'sim2real-behav-lexdup-a-ce7694647502', ...}}} — the name already held by the first import's test set. Check: lexv2-models.start-import-rejects-test-set-name-already-taken [mismatch].

Cause 7 — expected ("ValidationException", "Tags are not supported when overwriting test set. Remove the tags and try your request again."); actual HTTP 202 with {'importId': 'EFXPDD5YP9', 'mergeStrategy': 'Overwrite', 'importStatus': 'InProgress', 'resourceSpecification': {'testSetImportResourceSpecification': {..., 'testSetTags': {'sim2real': 'test-set-overwrite-import-rejects-tags-and-replaces-records'}}}}. Check: lexv2-models.test-set-overwrite-import-rejects-tags-and-replaces-records [mismatch].

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): DeleteBotVersion errors ConflictException(409)/PreconditionFailedException(412)/ValidationException(400), input skipResourceInUseCheck httpQuery default false; CreateBotAlias errors ConflictException(409) and PreconditionFailedException(412); DeleteBotAlias errors ValidationException(400), botAliasId pattern ^(\bTSTALIASID\b|[0-9a-zA-Z]+)$; UpdateBot/UpdateBotAlias/UpdateIntent error PreconditionFailedException(412); StartImport errors ConflictException(409), ValidationException(400), ResourceNotFoundException(404).

No open issue carries these causes: the open lexv2-models item 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md covers ListTestExecutions sortBy and DeleteCustomVocabulary only.

## Steps to Reproduce
Cause 1: CreateBot + locale + BuildBotLocale, CreateBotVersion, CreateBotAlias on that version, then DeleteBotVersion(botId, botVersion) with no skipResourceInUseCheck -> expect 409 ConflictException "Resource in use: Bot version <v> is being used by existing bot alias".
Cause 2: CreateBotAlias(botId, botAliasName="staging"); wait for Available; CreateBotAlias again with the same botAliasName -> expect 412 PreconditionFailedException "Bot Alias with name staging already exists. Use another name."
Cause 3: on any bot, DeleteBotAlias(botId, botAliasId="TSTALIASID") -> expect 400 ValidationException "Cannot delete TestBotAlias", and DescribeBotAlias(TSTALIASID) still Available on DRAFT.
Cause 4: CreateBot, DeleteBot(skipResourceInUseCheck=true), poll until DescribeBot answers ResourceNotFoundException, then UpdateBot with the deleted botId -> expect 412 PreconditionFailedException "Failed to retrieve resource since it does not exist".
Cause 5: delete a bot alias (and separately an intent), wait until the Describe answers ResourceNotFoundException, then UpdateBotAlias / UpdateIntent on the deleted id -> expect 412 with the same sentence, without the word "parent".
Cause 6: CreateUploadUrl, StartImport(mergeStrategy="FailOnConflict", testSetImportResourceSpecification{testSetName=N,...}) and wait for Completed; CreateUploadUrl again and StartImport the same testSetName -> expect 409 ConflictException naming the existing test set id and N, no import recorded (DescribeImport -> 404 "Unable to describe the specified Resource because it couldn't be found").
Cause 7: import a text test set with testSetTags; then StartImport(mergeStrategy="Overwrite") for the same testSetName WITH testSetTags -> expect 400 ValidationException "Tags are not supported when overwriting test set. Remove the tags and try your request again." and unchanged records/numTurns.
