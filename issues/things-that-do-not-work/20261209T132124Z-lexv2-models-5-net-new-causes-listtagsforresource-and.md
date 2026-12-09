Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lexv2-models.create-bot-settings-served-on-bot-and-test-alias lexv2-models.tag-resource-merges-and-replaces-bot-tags lexv2-models.tag-resource-rejects-arn-of-never-created-bot-alias lexv2-models.untagging-added-keys-restores-the-bot-tag-set lexv2-models.bot-policy-statements-build-and-dissolve-the-policy lexv2-models.policy-statement-delete-denies-only-the-removed-grant lexv2-models.update-resource-policy-moves-a-role-grant-to-another-action lexv2-models.create-bot-locale-settings-read-back-with-fallback-intent lexv2-models.bot-export-describe-serves-create-specification-and-archive
Issue-Shape-Id: com.amazonaws.lexmodelsv2#LexModelBuildingServiceV2
Issue-Key: lexv2-models|ListTagsForResource|NotImplemented
Issue-Key: lexv2-models.bot-policy-statements-build-and-dissolve-the-policy|_expect_no_policy#9|AssertionError|assert code == "ResourceNotFoundException", f"{when}: the policy read answered code {code!r}"
Issue-Key: lexv2-models.policy-statement-delete-denies-only-the-removed-grant|_refused#20|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: lexv2-models.update-resource-policy-moves-a-role-grant-to-another-action|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: lexv2-models.create-bot-locale-settings-read-back-with-fallback-intent|run#15|AssertionError|assert described["localeName"] == "English (GB)", (
Issue-Key: lexv2-models.bot-export-describe-serves-create-specification-and-archive|run#38|AssertionError|assert (meta.get("fileFormat"), meta.get("resourceType")) == ("LexJson", "BOT"), (
Issue-Commit: 70e89c15aee54d561b138ed139f223897f50e03e

# lexv2-models: 5 net-new causes — ListTagsForResource and DescribeResourcePolicy are still 501 scaffold stubs, no request is ever authorized (an unprivileged role's DescribeBot answers 200), DescribeBotLocale names en_GB "English (UK)", and a bot export's manifest.json uses a "metadata" key with no fileFormat/resourceType

> _Note: this issue was identified against the code base at commit `70e89c15aee54d561b138ed139f223897f50e03e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Five independent root causes on the lexmodelsv2 control plane: two operations that are still scaffold stubs, a missing authorization decision, and two representation defects.

Cause 1 of 5: ListTagsForResource answers HTTP 501 NotImplemented, so no tag set can ever be read back.
Failing checks: lexv2-models.create-bot-settings-served-on-bot-and-test-alias, lexv2-models.tag-resource-merges-and-replaces-bot-tags, lexv2-models.tag-resource-rejects-arn-of-never-created-bot-alias, lexv2-models.untagging-added-keys-restores-the-bot-tag-set.
AWS: Smithy lexmodelsv2 ListTagsForResource is GET /tags/{resourceARN} with input resourceARN (AmazonResourceName, len 1..1011, required, httpLabel) and output tags (TagMap, 0..200); it returns HTTP 200 with the tags a bot, bot alias or test set carries (the botTags/tags passed at create time, as merged and replaced by TagResource/UntagResource), and refuses an ARN of a resource that does not exist with ResourceNotFoundException (404). 501 is not a modeled answer for it.
Emulator: every call returns HTTP 501 with code NotImplemented and body message "operation ListTagsForResource is scaffolded but not implemented in this emulator"; the handler services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_tags_for_resource.rs still ends in Scaffolded::not_implemented("ListTagsForResource") and carries the SCAFFOLDED marker.
Why: tagging is write-only — a client cannot read the tags it set, cannot verify a merge/replace by TagResource or a removal by UntagResource, and cost-allocation or policy tooling that enumerates Lex resource tags fails with a 501 no SDK retry or error handler expects.
Fix: implement the handler in that file over the service state the Create*/TagResource/UntagResource paths already keep, including the ResourceNotFoundException branch for an unknown ARN.
Traces: the four checks above, each of which dies on the first ListTagsForResource after successfully creating and tagging its resources.

Cause 2 of 5: DescribeResourcePolicy answers HTTP 501 NotImplemented, so a bot's resource policy can never be read.
Failing check: lexv2-models.bot-policy-statements-build-and-dissolve-the-policy.
AWS: Smithy lexmodelsv2 DescribeResourcePolicy is GET /policy/{resourceArn} returning resourceArn, policy (the JSON document) and revisionId (pattern ^[0-9]+$), and models ResourceNotFoundException (404) as its only not-found error. For a resource that has no policy it answers 404 ResourceNotFoundException with the message "There is no policy for resourceArn <resourceArn>. Create a resource-based policy and try your request again." — fixed head "There is no policy for resourceArn ", the bot ARN from the request, and the fixed tail ". Create a resource-based policy and try your request again."
Emulator: HTTP 501, code NotImplemented, message "operation DescribeResourcePolicy is scaffolded but not implemented in this emulator" (handler services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/describe_resource_policy.rs, still SCAFFOLDED).
Why: the whole resource-policy surface is unreadable — a client cannot tell whether a bot has a policy, cannot fetch the revisionId the Create/Delete*ResourcePolicyStatement calls require for optimistic concurrency, and gets a 501 where it expects a 404 it is written to handle.
Fix: implement that handler, with the no-policy 404 message above.
Traces: that check, at its very first call (DescribeResourcePolicy on a fresh bot).

Cause 3 of 5: no request is authorized — an assumed-role session with no identity-based policy and no resource policy gets a successful DescribeBot.
Failing checks: lexv2-models.policy-statement-delete-denies-only-the-removed-grant, lexv2-models.update-resource-policy-moves-a-role-grant-to-another-action.
AWS: a sigv4 request signed by a session of a role that holds no permissions is refused with HTTP 400 AccessDeniedException and the message "User: <session ARN> is not authorized to perform: lex:<Action> on resource: <resource ARN> because no identity-based policy allows the lex:<Action> action" — fixed text, with the caller's session ARN, the operation name as the lex: action (DescribeBot, ListBotLocales, ...) and the target resource ARN as its variable parts. Access becomes allowed only once an identity-based or resource-based policy grants that action, and removing the granting statement denies it again.
Emulator: the call is simply executed. DescribeBot signed by a freshly assumed role with no grants returns HTTP 200 with the full bot body (botId/botName/roleArn/dataPrivacy/idleSessionTTLInSeconds/botStatus), so both checks fail at their baseline step before they ever attach a policy statement.
Why: every authorization-dependent behaviour is unobservable and untestable against the emulator — a resource policy grants nothing because nothing was denied, deleting a statement revokes nothing, and code paths that must handle AccessDeniedException are never exercised. Worse, a client validating a least-privilege policy against the emulator sees a pass for a policy real AWS rejects.
Fix: the authorization decision in the lexmodelsv2 request path (the engine's authorizer/middleware that resolves the signing principal, evaluates identity-based and bot resource policies, and returns the modeled AccessDeniedException) — it must deny by default when no policy allows the action.
Traces: the two checks above, each at the "with no policy the role is denied" step.

Cause 4 of 5: DescribeBotLocale reports localeName "English (UK)" for localeId en_GB.
Failing check: lexv2-models.create-bot-locale-settings-read-back-with-fallback-intent.
AWS: DescribeBotLocale.localeName (target LocaleName) carries the service's display name for the locale; for en_GB that name is "English (GB)", matching the supported-languages table in the Lex V2 developer guide (the Smithy model types the member as a plain string and enumerates no values, so the name set itself is recorded/documented behavior rather than a modeled constraint).
Emulator: the member is served as "English (UK)".
Why: a client that displays or matches the locale's name shows a name AWS never returns, and a round-trip that maps display name back to localeId fails.
Fix: the locale display-name table used by the DescribeBotLocale/ListBotLocales serializers in the lexmodelsv2 crate.
Traces: that check, after CreateBotLocale(localeId="en_GB") settles at NotBuilt; the rest of its read-back (status, threshold, voiceSettings, speechDetectionSensitivity, description) is reached only after this assertion.

Cause 5 of 5: a completed bot export's archive manifest is keyed "metadata" and carries no fileFormat/resourceType.
Failing check: lexv2-models.bot-export-describe-serves-create-specification-and-archive.
AWS: the ZIP a LexJson export's downloadUrl serves holds a root manifest.json whose top-level member is "metaData", and that object states the export's fileFormat ("LexJson", the value CreateExport was given) and resourceType ("BOT" for a botExportSpecification export), alongside the exported documents (<botName>/Bot.json, <botName>/BotLocales/<localeId>/BotLocale.json, .../Intents/<intentName>/Intent.json). This is the recorded archive layout the check replays; the Smithy model describes only the DescribeExport envelope (exportStatus/fileFormat/downloadUrl), not the archive.
Emulator: the downloaded archive's manifest.json has the single top-level key "metadata" (lower-case d), so a client reading manifest["metaData"] finds nothing and both fileFormat and resourceType read as absent.
Why: any consumer of a Lex export — the Lex console importer, a CI job that re-imports an archive, or AWS's own StartImport — reads metaData.fileFormat/resourceType to decide how to interpret the bundle; with the member mis-keyed the archive is not a valid Lex export even though DescribeExport reports Completed.
Fix: the export archive writer in the lexmodelsv2 crate (the manifest it serializes for CreateExport/DescribeExport downloads) — emit "metaData" with fileFormat and resourceType.
Traces: that check, after DescribeExport reports Completed and the downloadUrl returns HTTP 200 with a readable ZIP.

## Evidence
Suite simparity-behavioral-aws-v1, service heading `### lexv2-models` (33/75 passed). Ids, names and suffixes below are one run's values.

Cause 1 — expected HTTP 200 with the resource's tags; actual HTTP 501 `botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListTagsForResource operation: operation ListTagsForResource is scaffolded but not implemented in this emulator` in all four of: lexv2-models.create-bot-settings-served-on-bot-and-test-alias [error], lexv2-models.tag-resource-merges-and-replaces-bot-tags [error], lexv2-models.tag-resource-rejects-arn-of-never-created-bot-alias [error], lexv2-models.untagging-added-keys-restores-the-bot-tag-set [error]. Handler: services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/list_tags_for_resource.rs:161 `Err(crate::scaffolded::Scaffolded::not_implemented("ListTagsForResource"))`, SCAFFOLDED marker at line 4.

Cause 2 — expected ("ResourceNotFoundException", "There is no policy for resourceArn arn:aws:lex:<region>:<account>:bot/<botId>. Create a resource-based policy and try your request again."); actual code "NotImplemented": lexv2-models.bot-policy-statements-build-and-dissolve-the-policy [mismatch] — "AssertionError: a fresh bot: the policy read answered code 'NotImplemented'". Handler: services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/src/ops/describe_resource_policy.rs (SCAFFOLDED marker at line 4).

Cause 3 — expected ("AccessDeniedException", "User: <session ARN> is not authorized to perform: lex:DescribeBot on resource: <bot ARN> because no identity-based policy allows the lex:DescribeBot action"); actual HTTP 200: lexv2-models.policy-statement-delete-denies-only-the-removed-grant [mismatch] — "AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'botId': 'IV0AYTRP35', 'botName': 'sim2real-behav-lexstmt-5dc6c21d458a', 'roleArn': 'arn:aws:iam::000000000000:role/sim2real-behav-lexsvc-83b82394041a', 'botStatus': 'Available', ...}"; lexv2-models.update-resource-policy-moves-a-role-grant-to-another-action [mismatch] — same 200 body for a session of a role with no grants. Both checks reach this via sts:AssumeRole of a role whose trust policy allows the account root, so the session is authenticated but unprivileged.

Cause 4 — expected localeName "English (GB)" for localeId en_GB; actual "English (UK)": lexv2-models.create-bot-locale-settings-read-back-with-fallback-intent [mismatch] — "AssertionError: localeName for en_GB was 'English (UK)'".

Cause 5 — expected manifest.json with metaData.fileFormat == "LexJson" and metaData.resourceType == "BOT"; actual a manifest whose only top-level key is 'metadata', so both read as None: lexv2-models.bot-export-describe-serves-create-specification-and-archive [mismatch] — "AssertionError: the manifest (top-level keys ['metadata']) describes fileFormat None and resourceType None; the export was a whole bot as LexJson".

Smithy (services/service-com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2/smithy-model/com-amazonaws-lexmodelsv2-lexmodelbuildingservicev2.json): ListTagsForResource GET /tags/{resourceARN}, output tags TagMap(0..200), errors ResourceNotFoundException(404)/ValidationException(400)/ThrottlingException(429)/InternalServerException(500); DescribeResourcePolicy GET /policy/{resourceArn}, output resourceArn/policy/revisionId(^[0-9]+$), errors ResourceNotFoundException(404)/ThrottlingException(429)/InternalServerException(500); DescribeBotLocale output localeName -> LocaleName (string, no enumerated values).

No open issue covers these: 20261206T094010Z-lexv2-models-2-net-new-causes-in-request.md is about ListTestExecutions sortBy and DeleteCustomVocabulary, and the resolved stub issues (20261127T103301Z, 20261129T005925Z, 20261129T225513Z) name CreateUploadUrl/StartImport/DeleteSlotType/ListImports, not ListTagsForResource or DescribeResourcePolicy.

## Steps to Reproduce
Cause 1: CreateBot(botTags={...}); ListTagsForResource(resourceARN="arn:aws:lex:<region>:<account>:bot/<botId>") -> expect 200 with those tags (then TagResource/UntagResource and read back); actual 501 NotImplemented. Also ListTagsForResource on an ARN of a bot alias that was never created -> expect 404 ResourceNotFoundException.
Cause 2: CreateBot; DescribeResourcePolicy(resourceArn="arn:aws:lex:<region>:<account>:bot/<botId>") -> expect 404 ResourceNotFoundException "There is no policy for resourceArn <arn>. Create a resource-based policy and try your request again."; actual 501 NotImplemented.
Cause 3: iam:CreateRole with a trust policy allowing arn:aws:iam::<account>:root and NO permissions policy; sts:AssumeRole it; with those session credentials call lexv2-models DescribeBot(botId=<an existing bot>) -> expect 400 AccessDeniedException naming the session ARN, lex:DescribeBot and the bot ARN; actual HTTP 200 with the bot.
Cause 4: CreateBotLocale(botId, botVersion="DRAFT", localeId="en_GB", nluIntentConfidenceThreshold=0.55, ...); after it settles, DescribeBotLocale -> localeName must be "English (GB)".
Cause 5: CreateBot + locale + an intent; CreateExport(resourceSpecification={botExportSpecification:{botId, botVersion:"DRAFT"}}, fileFormat="LexJson"); poll DescribeExport to Completed; GET downloadUrl and open the ZIP; read manifest.json -> expect top-level "metaData" with fileFormat "LexJson" and resourceType "BOT".
