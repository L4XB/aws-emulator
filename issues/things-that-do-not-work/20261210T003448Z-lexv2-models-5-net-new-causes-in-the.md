Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set lexv2-models.update-test-set-rejects-name-another-test-set-holds
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks|_masked#6|AssertionError|assert value in message, f"the refusal message does not name the {name} the request sent"
Issue-Key: lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks|_masked#10|AssertionError|assert value in message, f"the refusal message does not name the {name} the request sent"
Issue-Key: lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target|_masked#8|AssertionError|assert value in message, f"the refusal message does not name the {name} the request sent"
Issue-Key: lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set|_masked#6|AssertionError|assert value in message, f"the refusal message does not name the {name} the request sent"
Issue-Key: lexv2-models.update-test-set-rejects-name-another-test-set-holds|_poll#24|AssertionError|raise AssertionError(f"{what} not seen in {budget:.0f}s; last read {value!r}")
Issue-Finder-Service: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Trace-Services: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Commit: 622fdbf603d5d707ab4ed9270017e4ed9d9c32cd

# lexv2-models: 5 net-new causes in the Test Workbench — StartTestExecution's four target/modality refusal classes never happen (501 scaffold), and a two-test-set import run never reaches a terminal import

> _Note: this issue was identified against the code base at commit `622fdbf603d5d707ab4ed9270017e4ed9d9c32cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTestExecution

## Description
Five net-new root causes in the lexv2-models Test Workbench surface. Causes 1-4 all concern StartTestExecution, whose handler (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_test_execution.rs) is still a scaffold returning HTTP 501 `NotImplemented` with the body message 'operation StartTestExecution is scaffolded but not implemented in this emulator'. The auto-filed scaffold-stub issue for StartTestExecution covers only the fact that the operation is unwritten and carries the replay key of one other check (start-test-execution-rejects-a-target-bot-that-does-not-exist); the four refusal CLASSES below are not carried by any open issue, and they are the contract the implementation has to satisfy, so they are recorded here with the exact status, error code and message AWS answers for each. Cause 5 is unrelated to StartTestExecution and concerns the test-set import path.

Cause 1 of 5 — a target naming a locale the bot does not have is refused, not 501.
AWS: Smithy: StartTestExecution input `target` (TestExecutionTarget) -> `botAliasTarget` (BotAliasTestExecutionTarget) with required `botId` (Id, len 10..10), `botAliasId` (BotAliasId, pattern ^(\bTSTALIASID\b|[0-9a-zA-Z]+)$) and `localeId`; modeled errors include ValidationException (httpError 400) and ResourceNotFoundException (404); success is HTTP 202. The recorded behavior for a bot/alias pair that exists but has no such locale is HTTP 400 `ValidationException` with the message 'Bot with botId=<botId>, botAliasId=<botAliasId>, and locale=<localeId> was not found'. Fixed text: 'Bot with botId=', ', botAliasId=', ', and locale=', ' was not found'. Variable parts: the three values copied verbatim from target.botAliasTarget in the request (in the recording a built bot's own id, TSTALIASID and en_GB — the ids are per-run values that fill the template, not part of it).
Emulator: HTTP 501, error code `NotImplemented`, message 'operation StartTestExecution is scaffolded but not implemented in this emulator'; the message names none of the request's identifiers, which is how the check detects it ('the refusal message does not name the botId the request sent').
Why: a client validating its test-run configuration cannot tell a bad target from an outage. 501/NotImplemented is not a modeled error for this operation, is not retried or mapped by any SDK's error handling, and never carries the botId/botAliasId/localeId the caller must correct.
Fix: the StartTestExecution handler and its target validation (start_test_execution.rs), resolving target.botAliasTarget against the bot, alias and locale records in src/state.rs.
Traces: lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks.

Cause 2 of 5 — a target naming an alias id the bot never issued is refused, not 501.
AWS: same modeled surface as cause 1. For an existing bot and a well-formed but unissued botAliasId the recorded refusal is HTTP 400 `ValidationException` 'Bot with botId=<botId>, botAliasId=<botAliasId>, and locale=<localeId> was not found' — the same template as cause 1, with botAliasId taken from the request (the recording's value is a per-run ten-character id) and localeId en_US. The bot's own TSTALIASID alias keeps resolving (DescribeBotAlias still reports botAliasId TSTALIASID on botVersion DRAFT), so the refusal is a lookup failure of the named alias only.
Emulator: HTTP 501 `NotImplemented`, message 'operation StartTestExecution is scaffolded but not implemented in this emulator'.
Why: same as cause 1 — the alias the caller must fix is never named, and the status/code are outside the operation's modeled error set.
Fix: the StartTestExecution handler's alias resolution (start_test_execution.rs) against the bot_aliases records in src/state.rs.
Traces: lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks.

Cause 3 of 5 — a `target` carrying no botAliasTarget member is refused with its own sentence, not 501.
AWS: Smithy: TestExecutionTarget's only member, `botAliasTarget`, is NOT required at the shape level, so the request passes modeled constraint validation and the operation itself refuses it. Recorded behavior: target={} on a Ready test set gives HTTP 400 `ValidationException` with the message 'BotAliasTarget was not provided in input for StartTestExecution' — entirely fixed text, with no part taken from the request or from state. The same check also shows the cause-1/2 template for a target that DOES carry the member but names a botId no bot exists under ('Bot with botId=<botId>, botAliasId=TSTALIASID, and locale=en_US was not found'), and the test set stays `Ready` after the refusal.
Emulator: HTTP 501 `NotImplemented`, message 'operation StartTestExecution is scaffolded but not implemented in this emulator', for both the missing-member request and the unknown-bot request.
Why: a client that omits the member gets no indication which member is missing, and cannot distinguish an input defect from an unimplemented endpoint.
Fix: the StartTestExecution handler's input validation (start_test_execution.rs), before any target resolution.
Traces: lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target.

Cause 4 of 5 — an Audio run of a Text test set is refused naming the test set, not 501.
AWS: Smithy: `testExecutionModality` (TestExecutionModality enum, Text | Audio) is optional on the request; the test set's own `modality` is Text for a set imported through testSetImportResourceSpecification with modality Text. Recorded behavior for testExecutionModality=Audio against a Text test set and an otherwise valid built target is HTTP 400 `ValidationException` with the message "Test-Set '<testSetName>' supports test execution only in text mode, but requested test-execution was for audio". Fixed text: "Test-Set '", "' supports test execution only in text mode, but requested test-execution was for audio"; the single variable part is the NAME of the test set the testSetId resolves to, read from state (the recording's name is a per-run value). The test set is unchanged afterwards (status Ready, modality Text).
Emulator: HTTP 501 `NotImplemented`, message 'operation StartTestExecution is scaffolded but not implemented in this emulator' — the message does not name the test set ('the refusal message does not name the testSetName the request sent').
Why: a client cannot learn that the modality mismatch, rather than the target or the service, rejected the run; the modality cross-check between request and stored test set is never performed.
Fix: the StartTestExecution handler's modality cross-check (start_test_execution.rs) against the stored test set (src/state/test_sets.rs holds `modality`).
Traces: lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set.

Cause 5 of 5 — a run that imports TWO test sets never observes the second import reach a terminal status, so UpdateTestSet's duplicate-name refusal is never reached.
AWS: Smithy: StartImport answers while the archive is imported and DescribeImport reports the job's `importStatus` (InProgress -> Completed | Failed); UpdateTestSet models PreconditionFailedException (httpError 412) and the recorded refusal for renaming a test set onto a name another test set holds is HTTP 412 `PreconditionFailedException` 'Test Set with name <testSetName> already exists. Use another name.' (fixed text 'Test Set with name ' and ' already exists. Use another name.', with the requested name copied from the request). On AWS both test-set imports of this run settle and the rename is then refused with that error while both names are kept.
Emulator: the first test-set import settles and its set becomes Ready, but the check never observes a terminal status for the SECOND import: the last DescribeImport read is HTTP 200 with importStatus 'InProgress' and lastUpdatedDateTime equal to creationDateTime, and the check had no wall-clock budget left to poll again (its remaining-time budget had already gone negative), so UpdateTestSet was never exercised. Hypothesis: the emulator's test-workbench setup path (CreateUploadUrl/StartImport/DescribeImport/DescribeTestSet plus the S3 and IAM calls each import needs) consumes so much of a check's wall clock that a run performing two imports cannot finish; the stored settle span itself is short (src/state/imports.rs IMPORT_SETTLES_AFTER = 3s, src/state/test_sets.rs TEST_SET_BECOMES_READY_AFTER = the same span), so the divergence is in how long the surrounding calls take, not in the scheduled transition. The single observed response (InProgress right after StartImport) is itself AWS-consistent.
Why: a client that imports more than one test set in a session cannot complete the Test Workbench flow at all — the duplicate-name guard on UpdateTestSet, and anything downstream of a second import, is unreachable.
Fix: the import/test-set settle path and the per-call latency of the test-workbench operations (src/state/imports.rs, src/state/test_sets.rs and the StartImport/DescribeImport/DescribeTestSet handlers); the UpdateTestSet duplicate-name refusal (412 PreconditionFailedException) must be reachable once two imports can both settle.
Traces: lexv2-models.update-test-set-rejects-name-another-test-set-holds.

Related open issues named for context, none of which carries the replay key of any check above: 20261209T132124Z-lexv2-models-7-net-new-causes-in-refusal.md and 20261209T204622Z-lexv2-models-refusal-paths-accept-calls-aws-refuses.md cover other refusal-fidelity defects of this service; the auto-filed StartTestExecution scaffold-stub issue covers standing the operation up.

## Evidence
Suite: simparity-behavioral-aws-v1, service heading '### lexv2-models'. All five checks are net-new (not marked ALREADY FILED and not OWNED by any open issue).

Cause 1 — lexv2-models.start-test-execution-rejects-a-locale-the-target-bot-lacks [mismatch]
  expected: ('ValidationException', 'Bot with botId={botId}, botAliasId=TSTALIASID, and locale=en_GB was not found') at HTTP 400
  actual:   HTTP 501 ('NotImplemented', 'operation StartTestExecution is scaffolded but not implemented in this emulator')
  harness: AssertionError: the refusal message does not name the botId the request sent

Cause 2 — lexv2-models.start-test-execution-rejects-an-alias-id-the-target-bot-lacks [mismatch]
  expected: ('ValidationException', 'Bot with botId={botId}, botAliasId={botAliasId}, and locale=en_US was not found') at HTTP 400
  actual:   HTTP 501 ('NotImplemented', 'operation StartTestExecution is scaffolded but not implemented in this emulator')
  harness: AssertionError: the refusal message does not name the botId the request sent

Cause 3 — lexv2-models.start-test-execution-rejects-a-target-without-a-bot-alias-target [mismatch]
  expected: with member present -> ('ValidationException', 'Bot with botId={botId}, botAliasId=TSTALIASID, and locale=en_US was not found'); with target={} -> ('ValidationException', 'BotAliasTarget was not provided in input for StartTestExecution'); test set stays Ready
  actual:   HTTP 501 ('NotImplemented', 'operation StartTestExecution is scaffolded but not implemented in this emulator')
  harness: AssertionError: the refusal message does not name the botId the request sent

Cause 4 — lexv2-models.start-test-execution-rejects-an-audio-run-of-a-text-test-set [mismatch]
  expected: ('ValidationException', "Test-Set '{testSetName}' supports test execution only in text mode, but requested test-execution was for audio") at HTTP 400; test set still (Ready, Text)
  actual:   HTTP 501 ('NotImplemented', 'operation StartTestExecution is scaffolded but not implemented in this emulator')
  harness: AssertionError: the refusal message does not name the testSetName the request sent

The 501 body text is quoted verbatim from the sibling check lexv2-models.start-test-execution-rejects-a-target-bot-that-does-not-exist, which the report marks ALREADY FILED and whose detail reads: AssertionError: an unknown test set with the same target gave ('NotImplemented', 'operation StartTestExecution is scaffolded but not implemented in this emulator'). The scaffold marker is in services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/start_test_execution.rs line 4 ('SCAFFOLDED, NOT IMPLEMENTED') with the 501 returned at line 184.

Cause 5 — lexv2-models.update-test-set-rejects-name-another-test-set-holds [mismatch]
  expected: both test-set imports settle (importStatus Completed, test set Ready), then UpdateTestSet(testSetId=<second set>, testSetName=<name held by the first>) -> HTTP 412 ('PreconditionFailedException', 'Test Set with name <held name> already exists. Use another name.'), both names kept, then a rename to a free name succeeds.
  actual:   the second import's last DescribeImport is HTTP 200 with importStatus 'InProgress', importedResourceId set, creationDateTime == lastUpdatedDateTime, and the check's remaining budget had gone negative, so no further poll was made and UpdateTestSet was never called.
  harness: AssertionError: a terminal import not seen in -1s; last read {... 'importStatus': 'InProgress', ...}

## Steps to Reproduce
Causes 1-4 (StartTestExecution), against the emulator's lexv2-models endpoint:
1. Import a Text test set: CreateUploadUrl, then StartImport with a testSetImportResourceSpecification (modality Text, a role ARN and an S3 CSV), poll DescribeImport to Completed and DescribeTestSet to Ready.
2. Create a bot, add an en_US draft locale with two intents and BuildBotLocale it to Built.
3. Cause 1: StartTestExecution(testSetId=<set>, apiMode=NonStreaming, testExecutionModality=Text, target={botAliasTarget:{botId:<bot>, botAliasId:'TSTALIASID', localeId:'en_GB'}}) — expect 400 ValidationException 'Bot with botId=<bot>, botAliasId=TSTALIASID, and locale=en_GB was not found'; observe 501 NotImplemented.
4. Cause 2: same call with botAliasId set to a ten-character alias id the bot never issued and localeId 'en_US' — expect the same template naming that alias id; observe 501.
5. Cause 3: StartTestExecution with target={} — expect 400 ValidationException 'BotAliasTarget was not provided in input for StartTestExecution'; and with target={botAliasTarget:{botId:<a bot id no bot exists under>, botAliasId:'TSTALIASID', localeId:'en_US'}} expect the 'Bot with botId=...' template; observe 501 for both.
6. Cause 4: StartTestExecution(testSetId=<Text set>, apiMode=NonStreaming, testExecutionModality='Audio', target={botAliasTarget:{botId:<bot>, botAliasId:'TSTALIASID', localeId:'en_US'}}) — expect 400 ValidationException "Test-Set '<test set name>' supports test execution only in text mode, but requested test-execution was for audio"; observe 501. After each refusal DescribeTestSet must still read (Ready, Text).

Cause 5 (test-set import / UpdateTestSet):
1. Create an S3 bucket with a test-set CSV and a Lex-trusted IAM role that can read and write it.
2. Import the CSV TWICE as two Text test sets under two different names (CreateUploadUrl + StartImport each time), polling DescribeImport to a terminal importStatus and DescribeTestSet to Ready after each.
3. Observe that the second import is still reported InProgress and that the flow does not reach step 4 inside a normal check budget.
4. UpdateTestSet(testSetId=<second set>, testSetName=<name of the first set>) — expect HTTP 412 PreconditionFailedException 'Test Set with name <first name> already exists. Use another name.', both names unchanged in DescribeTestSet and ListTestSets, and a subsequent rename to an unused name to succeed.
