Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: notifications.get-managed-child-event-other-subcategory-arn-rejected
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications.get-managed-child-event-other-subcategory-arn-rejected|run#20|AssertionError|assert inside == ("ResourceNotFoundException", f"{granted_arn} does not exist"), (
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: 045551c497210c2ed01f2e8456755b1948582a8e

# Implement notifications GetManagedNotificationChildEvent: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `045551c497210c2ed01f2e8456755b1948582a8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetManagedNotificationChildEvent

## Description
`GetManagedNotificationChildEvent` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-notifications-notifications/src/ops/get_managed_notification_child_event.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `GetManagedNotificationChildEvent` call, so each one unblocks only when `GetManagedNotificationChildEvent` works: `notifications.get-managed-child-event-other-subcategory-arn-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-notifications-notifications/src/ops/get_managed_notification_child_event.rs`. Replaying the corpus, the emulator refused the `GetManagedNotificationChildEvent` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_notifications_get_managed_child_event_other_subcategory_arn_rejected.py", line 143, in run
    assert inside == ("ResourceNotFoundException", f"{granted_arn} does not exist"), (
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: a child-event ARN under the granted sub-category must reach the lookup; got ('NotImplemented', 'operation GetManagedNotificationChildEvent is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the notifications emulator
Call GetManagedNotificationChildEvent and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
