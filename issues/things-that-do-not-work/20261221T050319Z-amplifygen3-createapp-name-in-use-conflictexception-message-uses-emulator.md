Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifygen3.app-create-name-in-use-refused-unchanged
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3.app-create-name-in-use-refused-unchanged|run#16|AssertionError|assert (code, message) == ("ConflictException", f"App with name '{first}' already exists"), (
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 8bd426c4fcecfcfa28da0a5206cdb6b3c87d1d19

# CreateApp name-in-use ConflictException message uses emulator-authored wording instead of AWS's "App with name '<AppName>' already exists"

> _Note: this issue was identified against the code base at commit `8bd426c4fcecfcfa28da0a5206cdb6b3c87d1d19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
Cause 1 of 1: the ConflictException raised when CreateApp is called with an AppName that is already in use carries prose the emulator invented rather than AWS's message text for that error class.

NOTE: the open wire issue 20261217T133139Z-amplifygen3-app-and-environment-not-found-and-conflict.md describes the same emulator behavior for CreateApp (its "Cause 3 of 5") from the wire corpus; that issue is still open and does not carry this behavioral check's replay key, so this check is filed here and bound to it. A fixer closing this one should re-replay the check id listed in trace_ids.

AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json — CreateApp (POST /apps) takes a required AppName (@length min 1, max 40) and models ConflictException with httpError 409 ("The request conflicts with the current state of the resource."). The model does not fix the message text; recorded behavior shows AWS's template for a duplicate app name is: "App with name '<AppName>' already exists". Fixed text: "App with name '", then "' already exists" — including AWS's single quotes around the name and NO trailing period. Variable part: <AppName>, taken verbatim from the request's AppName member. The generated name in any one run only fills that slot and is not part of the template.

Emulator: returns ConflictException (HTTP status and error code are correct) with the message "There is already an app named <AppName> in this account." — a different sentence entirely: it drops AWS's "App with name" lead-in, drops the single quotes around the name, appends " in this account" which AWS never emits, and terminates with a period AWS does not emit.

Why: a client relying on AWS's behavior gets the wrong text wherever the message is surfaced, logged, or matched. Error-handling code commonly keys on message substrings when the error type alone is too coarse — ConflictException is raised for several conflict classes in this service, so distinguishing "the app name is taken" from another conflict means inspecting the message. Against the emulator such a match never fires, and message/golden-file assertions on the refusal fail even though the status and code are right. The rest of the check's contract holds: the refused create does not mutate the existing app (ARN, CreatedAt, tags and both default-environment execution roles are unchanged) and the same request under a free name succeeds — only the message diverges.

Fix: the error-construction site on the duplicate-name path of the CreateApp handler (or, better, the shared app-lookup/conflict helper it calls, since the sibling not-found refusals in this service diverge the same way), so the message is built from AWS's template with the requested AppName interpolated into the quoted slot.

Traces: behavioral check amplifygen3.app-create-name-in-use-refused-unchanged.

## Evidence
Behavioral check amplifygen3.app-create-name-in-use-refused-unchanged, verdict: mismatch.

The check creates an app, then re-issues the identical CreateApp request under the same AppName with a different execution role, and asserts the (code, message) pair of the refusal:

  check_amplifygen3_app_create_name_in_use_refused_unchanged.py:171
    assert (code, message) == ("ConflictException", f"App with name '{first}' already exists")

  AssertionError: CreateApp with a name in use gave ('ConflictException',
    'There is already an app named sim2real-behav-ag3-ad0da07c6ef4 in this account.')

Expected (AWS): code "ConflictException", message "App with name '<AppName>' already exists"
Actual (emulator): code "ConflictException", message "There is already an app named <AppName> in this account."

The error code matches, so the divergence is confined to $.message. Fixed vs variable: "App with name '" and "' already exists" are AWS's fixed text; <AppName> is the variable part and is the name from the request (the value sim2real-behav-ag3-ad0da07c6ef4 above is a per-run generated name filling that slot, not a requirement). The emulator interpolates the correct name into the wrong template.

Assertions after the refusal (unchanged AppArn/CreatedAt, tags {"edition": "first"}, both default environments still on the original role) were not reached because the message assertion fails first.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an IAM role usable as an amplifygen3 execution role and note its ARN.
3. Call CreateApp with a free AppName and a DefaultEnvironmentsConfiguration naming that role for PRODUCTION and PREVIEW; it succeeds and returns AppArn.
4. Call CreateApp again with the SAME AppName (any DefaultEnvironmentsConfiguration / Tags).
5. The call is refused with HTTP 409 ConflictException (correct). Read the Error.Message: the emulator returns "There is already an app named <AppName> in this account." where AWS returns "App with name '<AppName>' already exists".
6. Equivalently, replay the behavioral check amplifygen3.app-create-name-in-use-refused-unchanged, which asserts exactly that (code, message) pair.
