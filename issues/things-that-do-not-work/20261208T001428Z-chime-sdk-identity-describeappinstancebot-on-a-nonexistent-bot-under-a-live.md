Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-identity.describe-app-instance-bot-not-found-rejected
Issue-Shape-Id: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Key: chime-sdk-identity.describe-app-instance-bot-not-found-rejected|run#6|AssertionError|assert error["Code"] == "ForbiddenException", f"expected ForbiddenException, got {error!r}"
Issue-Commit: 1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09

# DescribeAppInstanceBot on a nonexistent bot under a live AppInstance answers 404 NotFoundException instead of AWS's 403 ForbiddenException

> _Note: this issue was identified against the code base at commit `1d73fdd6b43cc95fe51bc71bc6e1de0f21813e09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAppInstanceBot

## Description
Cause 1 of 1: the crate's single unresolved-ARN rule classifies an AppInstanceBotArn that resolves to no stored bot as an ABSENCE whenever the bot's parent AppInstance is still live, and DescribeAppInstanceBot then reports that absence as the modelled NotFoundException. AWS does not disclose the absence for this operation; it refuses the read.

Failing check: chime-sdk-identity.describe-app-instance-bot-not-found-rejected

AWS: Smithy (com.amazonaws.chimesdkidentity#DescribeAppInstanceBot) declares BOTH ForbiddenException (HTTP 403, "The client is permanently forbidden from making the request.") and NotFoundException (HTTP 404, "One or more of the resources in the request does not exist in the system."), so the model alone does not pick the class. Recorded behavior only: for a well-formed AppInstanceBotArn formed as <existing AppInstanceArn>/bot/<uuid> that was never minted — the parent AppInstance exists, is owned by the caller and is itself describable — AWS rejects the call with HTTP 403, error code ForbiddenException and the message "You are not allowed to make this request." That message is entirely FIXED text for this error class: it has no variable parts, names no ARN, id or member, and is the same sentence for every unresolved bot ARN. The AppInstance remains describable and ListAppInstanceBots lists no bot for that ARN, i.e. the refusal is a classification choice, not a state effect.

Emulator: the same call is answered with HTTP 404, error code "NotFoundException" and the message "AppInstanceBot arn:aws:chime:<region>:<account>:app-instance/<instance-uuid>/bot/<bot-uuid> does not exist" — a templated sentence whose fixed text is "AppInstanceBot " ... " does not exist" and whose single variable part is the AppInstanceBotArn echoed from the request. Both the status, the code and the message diverge.

Why: a client written against AWS cannot distinguish the cases it must handle. Code-based branching on ForbiddenException (permission/eligibility handling, surfacing the standard forbidden sentence, giving up rather than retrying) never fires, while NotFound-based branching (treat the bot as deleted, create it, reconcile) fires where AWS would never allow it. It is also an existence oracle: against AWS a caller probing bot ids under someone's AppInstance learns nothing, but against the emulator a 404 vs a 200 distinguishes a bot that exists from one that does not, so a test that asserts the emulator is not overly permissive passes against AWS and fails here.

Fix: the unresolved-ARN classification rule shared by this crate — `unresolved_arn_decision` in the service's `state.rs` — together with its use in the DescribeAppInstanceBot handler. An AppInstanceBot ARN under a LIVE AppInstance that resolves to no stored bot must take the Forbidden class (403, code ForbiddenException, the fixed forbidden sentence, naming no ARN), not the Absence class; only the handler's choice of enum variant and the rule's class for that input need to change, no state or serializer change is implied. The same rule currently reserves Forbidden only for ARNs under a DELETED AppInstance, which is a narrower condition than AWS applies.

Traces: chime-sdk-identity.describe-app-instance-bot-not-found-rejected; see ops/describe_app_instance_bot.rs (handler's unresolved-ARN branch) and state.rs (`unresolved_arn_decision`) in services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/.

## Evidence
Check chime-sdk-identity.describe-app-instance-bot-not-found-rejected.

Expected (AWS, recorded): ClientError with Error = {"Code": "ForbiddenException", "Message": "You are not allowed to make this request."}, HTTP 403.

Actual (emulator): AssertionError: expected ForbiddenException, got {'Message': 'AppInstanceBot arn:aws:chime:us-east-1:000000000000:app-instance/a8dac3f7-976a-4630-a0db-b164372a631c/bot/e400b83c-15cc-45b9-a6cb-6b47996be9b8 does not exist', 'Code': 'NotFoundException'} (HTTP 404).

Message anatomy — AWS: fixed text "You are not allowed to make this request.", no variable parts. Emulator: fixed text "AppInstanceBot " + <AppInstanceBotArn from the request> + " does not exist"; the ARN, account id, region and uuids shown above are one run's values and are not part of any requirement.

The check's other two assertions (ListAppInstanceBots does not list the fake bot; DescribeAppInstance on the parent succeeds) were not reached because the error-class assertion fails first.

## Steps to Reproduce
1. Point a botocore chime-sdk-identity client at the emulator, region us-east-1.
2. create_app_instance(Name=<unique>, Metadata="", ClientRequestToken=<uuid hex>, Tags=[{Key: sim2real-env, Value: behavioral}]) and keep the returned AppInstanceArn.
3. Build fake_bot_arn = f"{AppInstanceArn}/bot/{uuid.uuid4()}" — well formed, matches ChimeArn's pattern, never minted.
4. Call describe_app_instance_bot(AppInstanceBotArn=fake_bot_arn).
5. Observe HTTP 404 with Error.Code "NotFoundException" and Message "AppInstanceBot <arn> does not exist"; AWS returns HTTP 403 with Error.Code "ForbiddenException" and Message "You are not allowed to make this request."
6. Confirm the parent is unaffected: describe_app_instance(AppInstanceArn=...) succeeds and list_app_instance_bots(AppInstanceArn=...) lists no bot for fake_bot_arn.
