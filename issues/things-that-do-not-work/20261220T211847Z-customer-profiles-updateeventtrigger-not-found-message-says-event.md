Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete|run#35|AssertionError|assert revived == (
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: c38b9b09cc33b7a023ef3e51193ccf9c6b3fbae3

# customer-profiles UpdateEventTrigger not-found message says "Event trigger" instead of AWS's "Event Trigger"

> _Note: this issue was identified against the code base at commit `c38b9b09cc33b7a023ef3e51193ccf9c6b3fbae3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventTrigger

## Description
One net-new cause from the behavioral sweep. NOTE: the same root cause is already described as "Cause 6 of 7" of the OPEN wire issue 20261218T044927Z-customer-profiles-error-responses-diverge-from-aws-wording.md (Issue-Key customer-profiles|UpdateEventTrigger|4xx->4xx|$.Message); that issue is still open and is grounded in wire fixture steps only, so this behavioral check is filed here with its own replay key. Fixing either closes both.

Cause 1 of 1: UpdateEventTrigger against an event trigger that does not exist (here, one that was deleted) returns a ResourceNotFoundException whose message uses the GetEventTrigger wording, with a lowercase 't' in "trigger".

AWS: HTTP 404, x-amzn-errortype ResourceNotFoundException, body member `Message` = "Event Trigger with name <EventTriggerName> not found". Fixed text: `Event Trigger with name ` (capital T in "Trigger") and ` not found` (no trailing period). Variable part: <EventTriggerName>, taken verbatim from the request's EventTriggerName URI label. Smithy: UpdateEventTrigger http PUT /domains/{DomainName}/event-triggers/{EventTriggerName}; EventTriggerName is a required @httpLabel (name, @length 1..64, pattern ^[a-zA-Z0-9_-]+$); modeled errors include ResourceNotFoundException (errorKind client, httpError 404) whose only member is Message. The exact wording is recorded behavior only. Note that AWS deliberately differs per operation here: GetEventTrigger on the same missing trigger answers "Event trigger with name <name> not found" (lowercase 't'), which the same check asserts and the emulator gets right.

Emulator: 404 ResourceNotFoundException with Message "Event trigger with name <EventTriggerName> not found" — lowercase 't' in "trigger". The status and the error code are correct; only the fixed text of the message diverges. (In the failing replay the name slot held the check's per-run trigger name; that value is not part of the requirement.)

Why: a client that branches on AWS's exact message text to distinguish "the trigger is gone" from other 404s on this path does not match, and byte-exact message assertions against UpdateEventTrigger fail. The divergence is in fixed text, not a per-run value, so it reproduces on every call.

Fix: the not-found error construction in the UpdateEventTrigger handler of the customer-profiles service — it currently reuses the GetEventTrigger/shared event-trigger lookup message builder; UpdateEventTrigger needs its own capital-T wording while GetEventTrigger keeps the lowercase form.

Traces: behavioral check customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete (final assertion, after DeleteEventTrigger).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete, verdict mismatch:

  AssertionError: an update of the deleted trigger answered ('ResourceNotFoundException', 'Event trigger with name sim2real-et-trg-5586caf3af93 not found')

The check asserts (check source line 364-366):
  revived == ("ResourceNotFoundException", f"Event Trigger with name {trigger} not found")

Expected: error code ResourceNotFoundException, Message "Event Trigger with name <trigger> not found".
Actual:   error code ResourceNotFoundException, Message "Event trigger with name <trigger> not found".

Everything earlier in the same check passes, including the GetEventTrigger not-found assertion for the lowercase form ("Event trigger with name <trigger> not found"), so the emulator is emitting the Get wording from the Update handler. The trigger name shown is a per-run value filling the template's variable slot; the requirement is the fixed text plus substitution of the request's EventTriggerName.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the behavioral suite check customer-profiles.get-event-trigger-reflects-update-and-is-gone-after-delete, or reproduce by hand:
   a. CreateDomain, then PutProfileObjectType with a PROFILE/UNIQUE key.
   b. CreateEventTrigger(DomainName=d, EventTriggerName=t, ObjectTypeName=o, EventTriggerConditions=[...]).
   c. DeleteEventTrigger(DomainName=d, EventTriggerName=t).
   d. UpdateEventTrigger(DomainName=d, EventTriggerName=t, Description="third revision", EventTriggerConditions=[...]) — i.e. PUT /domains/{d}/event-triggers/{t}.
3. Observe the 404 body: Message is "Event trigger with name <t> not found"; AWS returns "Event Trigger with name <t> not found".
