Issue-Source: trace-sweep-divergence
Issue-Trace: bot-tag-set-listing
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bot-tag-set-listing lex-models-v2-bot-alias-update-settings lex-models-v2-bot-list-name-filter lex-models-v2-bot-locale-update-then-delete lex-models-v2-bot-policy-statement-removal-by-revision lex-models-v2-bot-resource-policy-replacement lex-models-v2-bot-resource-policy-statement-removal lex-models-v2-bot-tag-edits-and-test-alias-tags lex-models-v2-bot-version-list-membership lex-models-v2-intent-describe-and-list lex-models-v2-session-analytics-data-of-a-new-bot lex-models-v2-session-metrics-of-a-new-bot lex-models-v2-slot-and-slot-type-listing lexv2-bot-alias-listing-and-removal lexv2-bot-policy-statement-removal lexv2-bot-tag-merge-and-removal lexv2-built-in-intent-as-parent-intent lexv2-built-in-slot-type-as-slot-type lexv2-models-bot-tag-merge-and-key-removal lex-models-v2-bot-tag-set-edits-and-default-alias
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|CreateBot|2xx->2xx|$.botType
Issue-Key: lexv2-models|DescribeBot|2xx->2xx|$.botType
Issue-Key: lexv2-models|ListBots|2xx->2xx|$.botSummaries[*].botType
Issue-Key: lexv2-models|DescribeBotVersion|2xx->2xx|$.botType
Issue-Key: lexv2-models|CreateBotAlias|2xx->2xx|$.botVersion
Issue-Key: lexv2-models|DescribeBotAlias|2xx->2xx|$.botAliasHistoryEvents
Issue-Key: lexv2-models|DescribeBotAlias|2xx->2xx|$.botVersion
Issue-Key: lexv2-models|UpdateBotAlias|2xx->2xx|$.botVersion
Issue-Key: lexv2-models|ListBotAliases|2xx->2xx|$.botAliasSummaries[*].description
Issue-Key: lexv2-models|CreateBotLocale|2xx->2xx|$.localeName
Issue-Key: lexv2-models|DescribeBotLocale|2xx->2xx|$.localeName
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# lexv2-models success responses omit modeled members and mis-derive bot, alias and locale identity fields

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBot

## Description
Five independent root causes in the lexmodelsv2 success-response serializers for bots, bot aliases and bot locales. Every step reached a healthy resource and answered the right HTTP status, so the operations work: only the body diverges. 10 divergence clusters, 5 causes.

Cause 1 of 5: botType is omitted from every bot read and write response.
AWS: Smithy lexmodelsv2 models botType (target BotType, enum values [Bot, BotNetwork]) as an optional input of CreateBot and as an output member of CreateBotResponse, DescribeBotResponse and DescribeBotVersionResponse, and as a member of BotSummary (returned by ListBots). When a CreateBot request omits botType, AWS records the ordinary bot type and echoes botType = "Bot" in the create response and in every later read of that bot, that bot's versions and its ListBots summary (recorded behavior for the default value; the enum membership is from the model).
Emulator: botType is absent from the CreateBot body, from DescribeBot, from DescribeBotVersion and from each BotSummary in ListBots.
Why: a client that branches on botType to tell an ordinary bot from a BotNetwork (bot networks reject locale/intent writes and take botMembers) sees no type at all, so typed SDK fields deserialize to null and such a branch takes the wrong arm or raises on the missing enum.
Fix: store the effective bot type at CreateBot and emit botType in the bot serializer shared by CreateBot, DescribeBot, DescribeBotVersion and the ListBots summary projection, in the lexmodelsv2 crate.
Traces: bot-tag-set-listing#task#2 (CreateBot), bot-tag-set-listing#task#3 (DescribeBot), lex-models-v2-bot-list-name-filter#task#4 (ListBots), lex-models-v2-bot-version-list-membership#task#11 (DescribeBotVersion).

Cause 2 of 5: an alias created with no bot version reports botVersion "DRAFT".
AWS: Smithy CreateBotAliasRequest/CreateBotAliasResponse and UpdateBotAlias botVersion target NumericalBotVersion, length 1-5, pattern ^[0-9]+$ — "DRAFT" is not a legal value of that shape at all; DescribeBotAliasResponse and BotAliasSummary use BotVersion, pattern ^(DRAFT|[0-9]+)$. When the create/update request carries no botVersion, AWS leaves the member absent from the response and from later reads: the alias points at no version until one is assigned.
Emulator: CreateBotAlias, UpdateBotAlias and DescribeBotAlias all report botVersion "DRAFT" for an alias whose request omitted botVersion — a value the create/update output shape cannot hold.
Why: the response claims the alias serves the draft bot. A client that reads botVersion to decide whether an alias is ready to route traffic (or that re-submits the described alias back through UpdateBotAlias) now sends "DRAFT" into a member constrained to ^[0-9]+$, which AWS refuses with ValidationException.
Fix: the bot-alias state and serializer in the lexmodelsv2 crate — keep the alias's version unset when the request omits it instead of substituting the draft version.
Traces: lex-models-v2-bot-alias-update-settings#task#4 (CreateBotAlias), lex-models-v2-bot-alias-update-settings#task#6 (UpdateBotAlias), lex-models-v2-bot-alias-update-settings#task#5 (DescribeBotAlias).

Cause 3 of 5: DescribeBotAlias fabricates a botAliasHistoryEvents entry for an alias that never pointed at a version.
AWS: Smithy DescribeBotAliasResponse.botAliasHistoryEvents is a list of BotAliasHistoryEvent {botVersion, startDate, endDate}, documented as "a record of an event that affects a bot alias, for example when the version of a bot that the alias points to changes". For an alias created without a botVersion no such event has happened, and the recorded response omits the member entirely.
Emulator: the member is present with one synthesized event naming botVersion "DRAFT" and a startDate.
Why: the alias looks like it has routing history it does not have; a client that reads the newest history event to learn which version is live is told "DRAFT".
Fix: the DescribeBotAlias serializer in the lexmodelsv2 crate — emit history events only for recorded version assignments.
Traces: lex-models-v2-bot-alias-update-settings#task#5.

Cause 4 of 5: ListBotAliases summaries drop the alias description.
AWS: Smithy BotAliasSummary carries description (target Description, length 0-2000, "the description of the bot alias"), and AWS returns it for every alias that has one — including the built-in TestBotAlias, whose description is "test bot alias".
Emulator: each BotAliasSummary is emitted without description, although DescribeBotAlias for the same alias returns it.
Why: a console or client that lists aliases to show their purpose renders blank descriptions, and a list-then-update round trip silently clears the description.
Fix: the ListBotAliases summary projection in the lexmodelsv2 crate — include description from stored alias state.
Traces: lex-models-v2-bot-tag-edits-and-test-alias-tags#task#9.

Cause 5 of 5: the locale display name for en_GB is "English (UK)" instead of "English (GB)".
AWS: Smithy CreateBotLocaleResponse.localeName and DescribeBotLocale/UpdateBotLocale localeName target LocaleName (plain string; the model constrains nothing), so this is recorded behavior only: for localeId "en_GB" the recorded responses carry localeName "English (GB)".
Emulator: the same requests answer localeName "English (UK)" — an emulator-authored display name for that locale id.
Why: localeName is the human-readable label clients display and some match on to map a locale id; the wrong label misidentifies the locale in UIs and breaks any exact-match lookup table keyed on AWS's name.
Fix: the locale-id to locale-name table used by the CreateBotLocale/DescribeBotLocale/UpdateBotLocale serializers in the lexmodelsv2 crate.
Traces: lex-models-v2-intent-describe-and-list#task#4 (CreateBotLocale), lex-models-v2-intent-describe-and-list#task#5 (DescribeBotLocale).

No open issue carries these causes. The open lexv2-models items 20261209T132124Z-lexv2-models-7-net-new-causes-in-refusal.md and 20261209T132124Z-lexv2-models-5-net-new-causes-listtagsforresource-and.md cover refusal wording, stubs and authorization, and 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md covers ListTestExecutions sortBy and DeleteCustomVocabulary only; none touches these success-body members.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up, score 63.6%). Ids, names, suffixes and timestamps below are one run's variable parts, not requirements.

Cause 1 — all four steps answered the correct status with the member simply absent:
  - bot-tag-set-listing task#2 CreateBot 202 -> 202: "$.botType: missing (expected 'Bot', got None)" (cluster of 19 steps, incl. lex-models-v2-bot-alias-update-settings#setup#2, lexv2-built-in-intent-as-parent-intent#setup#2).
  - bot-tag-set-listing task#3 DescribeBot 200 -> 200: same detail (cluster of 9).
  - lex-models-v2-bot-list-name-filter task#4 ListBots 200 -> 200: "$.botSummaries[0].botType: missing (expected 'Bot', got None)".
  - lex-models-v2-bot-version-list-membership task#11 DescribeBotVersion 200 -> 200: "$.botType: missing (expected 'Bot', got None)".

Cause 2 — "$.botVersion: type_mismatch (expected None, got 'DRAFT')" on lex-models-v2-bot-alias-update-settings task#4 (CreateBotAlias 202), task#6 (UpdateBotAlias 202) and task#5 (DescribeBotAlias 200). The CreateBotAlias request carried no botVersion. The same wrong value also appears in the ListBotAliases page of lexv2-bot-alias-listing-and-removal task#8, where the recorded summary for the customer alias has botVersion absent.

Cause 3 — lex-models-v2-bot-alias-update-settings task#5 DescribeBotAlias 200 -> 200: "$.botAliasHistoryEvents: type_mismatch (expected None, got [{'botVersion': 'DRAFT', 'startDate': 1796848731.811}])".

Cause 4 — lex-models-v2-bot-tag-edits-and-test-alias-tags task#9 ListBotAliases 200 -> 200: "$.botAliasSummaries[0].description: missing (expected 'test bot alias', got None)" (cluster also covers lex-models-v2-bot-tag-set-edits-and-default-alias#task#9 and lexv2-bot-alias-listing-and-removal#task#4). "test bot alias" is the built-in TestBotAlias's own description; for a customer alias the value is whatever the create request sent.

Cause 5 — lex-models-v2-intent-describe-and-list task#4 CreateBotLocale 202 -> 202 and task#5 DescribeBotLocale 200 -> 200: "$.localeName: value_mismatch (expected 'English (GB)', got 'English (UK)')" for localeId en_GB (cluster also covers lex-models-v2-slot-and-slot-type-listing#task#4 and #task#5).

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): BotType enum = [Bot, BotNetwork]; CreateBotResponse/DescribeBotResponse/DescribeBotVersionResponse/BotSummary all carry botType; CreateBotAlias(+Response)/UpdateBotAlias botVersion -> NumericalBotVersion pattern ^[0-9]+$ while DescribeBotAliasResponse/BotAliasSummary botVersion -> BotVersion pattern ^(DRAFT|[0-9]+)$; DescribeBotAliasResponse.botAliasHistoryEvents -> BotAliasHistoryEventsList of BotAliasHistoryEvent{botVersion,startDate,endDate}; BotAliasSummary.description -> Description(0..2000); CreateBotLocaleResponse.localeName -> LocaleName (unconstrained string).

## Steps to Reproduce
Cause 1: CreateBot(botName=N, roleArn, dataPrivacy, idleSessionTTLInSeconds) with NO botType -> expect 202 with botType "Bot"; then DescribeBot(botId) and ListBots -> expect botType "Bot" on the bot and on its summary; create a locale, build it, CreateBotVersion and DescribeBotVersion(botId, botVersion) -> expect botType "Bot".
Cause 2: CreateBotAlias(botId, botAliasName=A) with NO botVersion -> expect 202 whose body has no botVersion member; DescribeBotAlias(botId, botAliasId) and UpdateBotAlias(botId, botAliasId, botAliasName=A) with no botVersion -> expect no botVersion in either body.
Cause 3: same alias, DescribeBotAlias -> expect no botAliasHistoryEvents member.
Cause 4: on a bot with the built-in TestBotAlias and one customer alias created with a description, ListBotAliases(botId) -> expect each summary to carry description ("test bot alias" for TSTALIASID).
Cause 5: CreateBotLocale(botId, botVersion=DRAFT, localeId="en_GB", nluIntentConfidenceThreshold=0.4) -> expect localeName "English (GB)"; DescribeBotLocale of the same locale -> same.
