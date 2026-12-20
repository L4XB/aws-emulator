Issue-Source: trace-sweep-divergence
Issue-Trace: lex-models-v2-bot-version-list-membership
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lex-models-v2-bot-version-list-membership lexv2-bot-alias-listing-and-removal lex-models-v2-intent-describe-and-list lex-models-v2-slot-and-slot-type-listing lex-models-v2-test-set-import-update-and-listing
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListBotVersions|2xx->2xx|$.botVersionSummaries[*].botVersion
Issue-Key: lexv2-models|ListBotVersions|2xx->2xx|$.botVersionSummaries[*].description
Issue-Key: lexv2-models|ListBotAliases|2xx->2xx|$.botAliasSummaries[*]
Issue-Key: lexv2-models|ListIntents|2xx->2xx|$.intentSummaries[*].description
Issue-Key: lexv2-models|ListIntents|2xx->2xx|$.intentSummaries[*].intentId
Issue-Key: lexv2-models|ListSlots|2xx->2xx|$.slotSummaries[*].lastUpdatedDateTime
Issue-Key: lexv2-models|ListTestSetRecords|2xx->2xx|$.testSetRecords[*]
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# lexv2-models list pages order items wrongly and fabricate or drop per-item fields

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBotVersions

## Description
Five divergence clusters, 5 causes, all in the paginated listing projections of the lexmodelsv2 control plane: every listing answered 200 with the right number of items, but the order of the items or their per-item members diverge.

Cause 1 of 5: ListBotVersions returns numbered versions before DRAFT.
AWS: Smithy ListBotVersions returns botVersionSummaries of BotVersionSummary{botName, botVersion (BotVersion, ^(DRAFT|[0-9]+)$), description, botStatus, creationDateTime}; sortBy is optional (BotVersionSortBy{attribute, order}, both required when present). With no sortBy the recorded page lists DRAFT first and the numbered versions after it (recorded behavior only — the model states no default order).
Emulator: with no sortBy the page is ordered numbered-version-first ("1", then "DRAFT"), so every summary's botVersion and description are paired against the wrong slot by any index-based reader.
Why: a client that reads botVersionSummaries[0] to find the editable draft (the usual way to locate DRAFT before writing intents or slots) gets a frozen numbered version instead and writes are refused, or it edits the wrong version's metadata.
Fix: the ListBotVersions page ordering in the lexmodelsv2 crate's listing code — place the draft version ahead of numbered versions when no sortBy is given.
Traces: lex-models-v2-bot-version-list-membership#task#12.

Cause 2 of 5: ListBotAliases returns the aliases in creation order rather than AWS's order.
AWS: ListBotAliases takes no sortBy. The recorded page for a bot holding the built-in TestBotAlias plus one later-created customer alias lists the customer alias first and TestBotAlias second — i.e. not creation order (recorded behavior only; Hypothesis: AWS orders the page by botAliasName, and the recorded customer name sorts before "TestBotAlias").
Emulator: the page is emitted in creation order, TestBotAlias (created with the bot) first, so both summaries land at the wrong index.
Why: clients that take botAliasSummaries[0] as "the alias for this bot" pick the built-in test alias instead of the deployment alias and route live traffic at DRAFT.
Fix: the ListBotAliases ordering in the lexmodelsv2 crate's listing code.
Traces: lexv2-bot-alias-listing-and-removal#task#8 (the same step also shows the missing BotAliasSummary.description filed as cause 4 of the companion issue "lexv2-models success responses omit modeled members and mis-derive bot, alias and locale identity fields").

Cause 3 of 5: the locale's built-in fallback intent is created with a generated id and no description.
AWS: creating a bot locale also creates the built-in fallback intent. In the recorded ListIntents page its IntentSummary carries the service-reserved intentId "FALLBCKINT" and the description "Default intent when no other intent matches" (recorded behavior only for the fixed id and sentence; Smithy models IntentSummary.intentId as Id (10 chars, ^[0-9a-zA-Z]+$) and IntentSummary.description).
Emulator: the fallback intent is given an ordinary random 10-character id and no description at all.
Why: "FALLBCKINT" is a well-known constant: clients and CloudFormation templates address the fallback intent by that literal id in DescribeIntent/UpdateIntent instead of searching the list, and every such call 404s here. The absent description also hides which intent is the fallback.
Fix: the locale-creation path in the lexmodelsv2 crate that seeds built-in intents — assign the reserved id and AWS's description.
Traces: lex-models-v2-intent-describe-and-list#task#9.

Cause 4 of 5: ListSlots reports lastUpdatedDateTime for a slot that was never updated.
AWS: Smithy SlotSummary.lastUpdatedDateTime is "the timestamp of the last date and time that the slot was updated" and is optional; for a slot that has only been created the recorded summary omits it.
Emulator: the summary carries a lastUpdatedDateTime equal to the creation instant.
Why: a client that uses the presence of lastUpdatedDateTime to detect modified slots (incremental sync, change auditing) treats every freshly created slot as modified.
Fix: the ListSlots summary projection in the lexmodelsv2 crate — emit lastUpdatedDateTime only once an update has been applied.
Traces: lex-models-v2-slot-and-slot-type-listing#task#13.

Cause 5 of 5: ListTestSetRecords fabricates conversationId and turnNumber for single-turn text records.
AWS: Smithy TestSetTurnRecord requires recordNumber (long, 1..200000) and turnSpecification, and models conversationId (TestSetConversationId, length 1-50, pattern ^([0-9a-zA-Z][_-]?)+$) and turnNumber (integer, 0..30) as OPTIONAL. For a test set imported from a flat text test set, the recorded records carry recordNumber only, with conversationId and turnNumber absent; the userTurn's expected intent also carries an empty slots map.
Emulator: every record is emitted with conversationId "N/A" and a 0-based turnNumber (0, 1, 2, ...), and the expected intent has no slots member. "N/A" also violates the modelled pattern ^([0-9a-zA-Z][_-]?)+$, so the value cannot come from AWS.
Why: records of an unconversational test set are presented as one conversation whose turns are numbered, so a client grouping records by conversationId collapses independent utterances into a single dialogue, and the pattern-violating "N/A" fails strict client-side validation.
Fix: the ListTestSetRecords record projection in the lexmodelsv2 crate — leave conversationId/turnNumber unset for non-conversational records.
Traces: lex-models-v2-test-set-import-update-and-listing#task#9.

No open issue carries these causes; the open lexv2-models issues cover refusal wording, scaffold stubs/authorization and the two request-refusal causes in 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md.

## Evidence
Replay of simparity-wire-aws-v1; every step below answered the expected HTTP status, so only the body diverges. Ids, names and timestamps are one run's variable parts.

Cause 1 — lex-models-v2-bot-version-list-membership task#12 ListBotVersions 200 -> 200:
  "$.botVersionSummaries[0].botVersion: value_mismatch (expected 'DRAFT', got '1')"
  "$.botVersionSummaries[0].description: value_mismatch (expected 'Bot that answers order questions', got 'first numbered version')"
  "$.botVersionSummaries[1].botVersion: value_mismatch (expected '1', got 'DRAFT')"
  "$.botVersionSummaries[1].description: value_mismatch (expected 'first numbered version', got 'Bot that answers order questions')"
  — the two summaries are exactly transposed; the descriptions are the request's own values.

Cause 2 — lexv2-bot-alias-listing-and-removal task#8 ListBotAliases 200 -> 200: expected [0] = the customer alias (botAliasName sim2real-live-..., description 'alias with no version', no botVersion), [1] = {botAliasId TSTALIASID, botAliasName TestBotAlias, botVersion DRAFT, description 'test bot alias'}; actual [0] = TSTALIASID/TestBotAlias, [1] = the customer alias. Reported as both "missing" and "extra" at indexes 0 and 1.

Cause 3 — lex-models-v2-intent-describe-and-list task#9 ListIntents 200 -> 200:
  "$.intentSummaries[1].intentId: value_mismatch (expected 'FALLBCKINT', got 'S68BJL7EMM')"
  "$.intentSummaries[1].description: missing (expected 'Default intent when no other intent matches', got None)"
  ('S68BJL7EMM' is this run's generated id.)

Cause 4 — lex-models-v2-slot-and-slot-type-listing task#13 ListSlots 200 -> 200: "$.slotSummaries[0].lastUpdatedDateTime: type_mismatch (expected None, got 1796848525.073)".

Cause 5 — lex-models-v2-test-set-import-update-and-listing task#9 ListTestSetRecords 200 -> 200, records 1..3 each differ the same way; e.g. record 1 expected {'recordNumber': 1, 'conversationId': None, 'turnNumber': None, 'turnSpecification': {'agentTurn': None, 'userTurn': {'input': {'utteranceInput': {'textInput': 'reserve a court for saturday morning'}, ...}, 'expected': {'intent': {'name': 'ReserveCourt', 'slots': {}}, ...}}}} but got {'recordNumber': 1, 'conversationId': 'N/A', 'turnNumber': 0, 'turnSpecification': {'userTurn': {'input': {'utteranceInput': {'textInput': 'reserve a court for saturday morning'}}, 'expected': {'intent': {'name': 'ReserveCourt'}}}}}; records 2 and 3 get turnNumber 1 and 2.

Smithy: BotVersionSummary{botName,botVersion,description,botStatus,creationDateTime}; ListBotVersions.sortBy optional BotVersionSortBy; ListBotAliases input has only botId/maxResults/nextToken (no sort control); IntentSummary{intentId:Id(10,^[0-9a-zA-Z]+$),intentName,description,...}; SlotSummary.lastUpdatedDateTime optional; TestSetTurnRecord requires recordNumber+turnSpecification, conversationId -> TestSetConversationId pattern ^([0-9a-zA-Z][_-]?)+$ and turnNumber -> 0..30 both optional.

## Steps to Reproduce
Cause 1: CreateBot + locale + BuildBotLocale, CreateBotVersion(description="first numbered version"), then ListBotVersions(botId) with no sortBy -> expect botVersionSummaries[0].botVersion == "DRAFT".
Cause 2: on a bot whose built-in TestBotAlias exists, CreateBotAlias(botAliasName="sim2real-live-...", description="alias with no version"), wait Available, ListBotAliases(botId) -> expect the customer alias at index 0 and TSTALIASID at index 1.
Cause 3: CreateBotLocale(botId, DRAFT, localeId) then ListIntents(botId, "DRAFT", localeId) -> expect the FallbackIntent summary with intentId "FALLBCKINT" and description "Default intent when no other intent matches".
Cause 4: CreateSlot in an intent, then ListSlots(botId, DRAFT, localeId, intentId) without ever calling UpdateSlot -> expect no lastUpdatedDateTime in the summary.
Cause 5: CreateUploadUrl + StartImport of a flat text test set with 3 single-turn records, wait Completed, ListTestSetRecords(testSetId) -> expect each record to carry recordNumber only, with no conversationId and no turnNumber, and expected.intent.slots == {}.
