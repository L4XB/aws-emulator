Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: notifications.delete-notification-configuration-outside-granted-arn-rejected notifications.explicit-deny-on-one-configuration-overrides-wildcard-allow notifications.list-managed-notification-configurations-unissued-token-rejected notifications.list-notification-configurations-unissued-next-token-rejected notifications.list-notification-events-start-after-end-rejected
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications.delete-notification-configuration-outside-granted-arn-rejected|run#21|AssertionError|assert code == "AccessDeniedException", (
Issue-Key: notifications.explicit-deny-on-one-configuration-overrides-wildcard-allow|run#19|AssertionError|assert code == "AccessDeniedException", (
Issue-Key: notifications.list-managed-notification-configurations-unissued-token-rejected|run#12|AssertionError|assert got == ("ValidationException", "Invalid nextToken"), (
Issue-Key: notifications.list-notification-configurations-unissued-next-token-rejected|run#18|AssertionError|assert got == refused, (
Issue-Key: notifications.list-notification-events-start-after-end-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected the request to be refused, it answered {resp!r}")
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: 045551c497210c2ed01f2e8456755b1948582a8e

# notifications: 3 causes — resource-scoped IAM denials answer ResourceNotFoundException, unissued nextToken refusal uses non-AWS wording, and ListNotificationEvents accepts a reversed time window

> _Note: this issue was identified against the code base at commit `045551c497210c2ed01f2e8456755b1948582a8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteNotificationConfiguration, GetNotificationConfiguration, ListNotificationConfigurations, ListManagedNotificationConfigurations, ListNotificationEvents

## Description
Three net-new root causes in the User Notifications emulator, all grounded in failing behavioral checks listed under `### notifications`.

Cause 1 of 3: a configuration ARN the caller's identity policy does not allow (or explicitly denies) is answered with the not-found refusal instead of AccessDeniedException.
AWS: IAM authorization is not expressed in the Smithy model (Smithy: DeleteNotificationConfiguration and GetNotificationConfiguration both model `AccessDeniedException` @httpError 403 alongside ResourceNotFoundException/ValidationException), so this is recorded behavior only, grounded in the IAM policy-evaluation rules (https://docs.aws.amazon.com/service-authorization/latest/reference/list_notifications.html, https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_policies_evaluation-logic.html). A session whose inline policy allows the action only on one configuration ARN is refused for any sibling ARN with HTTP 403 AccessDeniedException and the message `User: <assumed-role session ARN> is not authorized to perform: <notifications:Action> on resource: <configuration ARN> because no identity-based policy allows the <notifications:Action> action`; when an explicit Deny on that ARN overrides a `configuration/*` Allow, the same code is returned with the trailing clause `with an explicit deny in an identity-based policy`. Fixed text is everything but the principal ARN, the action name and the resource ARN, which are taken from the request and the caller's credentials; the clause is chosen by which policy evaluation step refused. An ARN the policy DOES cover but the service does not hold must instead reach the resource lookup.
Emulator: both the unallowed ARN and the explicitly denied ARN are answered with ('ResourceNotFoundException', 'notification configuration with arn <arn> not found') — the request never passes through an authorization step, so a denial is indistinguishable from a missing resource.
Why: no least-privilege scoping holds over User Notifications; a client that catches AccessDeniedException to report a permissions problem (or that treats not-found as "already deleted" and proceeds) draws the opposite conclusion from the one AWS states, and a resource-scoped policy silently grants nothing.
Why this is not the open issue 20261229T143122Z-iam-notifications-user-notifications-is-served-without-iam-authorization-and.md: that issue carries only the five `iam__notifications.*` replay keys (ListNotificationHubs / ListNotificationConfigurations / GetNotificationConfiguration / ListTagsForResource). The two checks here are listed under `notifications`, are not marked OWNED by it, and cover DeleteNotificationConfiguration and the explicit-Deny-overrides-wildcard-Allow evaluation order; they must be re-replayed in their own right.
Fix: the authorization step shared by the notifications operation handlers, evaluated on the request's resource ARN before the state lookup, and the AccessDeniedException message rendering (deny-clause selection).
Traces: notifications.delete-notification-configuration-outside-granted-arn-rejected, notifications.explicit-deny-on-one-configuration-overrides-wildcard-allow.

Cause 2 of 3: a well-formed nextToken the service never issued is refused with an invented message.
AWS: the model constrains the token only by shape (Smithy: ListNotificationConfigurations.nextToken / ListManagedNotificationConfigurations.nextToken target NextToken, @length 1..4096, @pattern ^[\w+-/=]+$; error ValidationException @httpError 400), so the message is recorded behavior only: a token matching that pattern which no listing issued is refused with ValidationException and the message `Invalid nextToken` — fixed text with NO variable part, and in particular the submitted token is not echoed.
Emulator: answers ValidationException with the message `nextToken is not a token this service issued` (plus a fieldList entry `the value is not a pagination token this service issued`) — see services/service-com-amazonaws-notifications-notifications/src/ops/list_notification_configurations.rs:200 and the same construction in the managed listing's handler.
Why: the code matches but the message does not, so clients and tests that match on AWS's refusal text (and human operators reading it) see a message AWS never emits for this class.
Fix: the invalid-token refusal in the paginated notifications handlers (list_notification_configurations.rs, list_managed_notification_configurations.rs) — the shared page-token decode failure path.
Traces: notifications.list-managed-notification-configurations-unissued-token-rejected, notifications.list-notification-configurations-unissued-next-token-rejected.

Cause 3 of 3: ListNotificationEvents serves a window whose startTime is after its endTime instead of refusing it.
AWS: the model declares startTime and endTime as plain @timestamp query members with no ordering constraint (Smithy: ListNotificationEvents.startTime/endTime, timestampFormat date-time, httpQuery; error ValidationException @httpError 400), so the ordering rule is recorded behavior only: a reversed window is refused with ValidationException and the message `Invalid filter values. Start time <startTime> must be before end time <endTime>`. Fixed text is `Invalid filter values. Start time ` / ` must be before end time `; the two instants are the request's own startTime and endTime as submitted.
Emulator: answers HTTP 200 with {'notificationEvents': []} — the reversed window is accepted and silently yields an empty list.
Why: a client that transposes its window gets a successful empty answer instead of the modelled refusal, so a filtering bug reads as "no events in this period" and is never surfaced.
Fix: input validation in the ListNotificationEvents handler, before the event scan.
Traces: notifications.list-notification-events-start-after-end-rejected.

## Evidence
Cause 1: "deleting a configuration ARN the policy does not name gave 'ResourceNotFoundException', expected AccessDeniedException" (expected message `User: <session-arn> is not authorized to perform: notifications:DeleteNotificationConfiguration on resource: <other-arn> because no identity-based policy allows the notifications:DeleteNotificationConfiguration action`); "the explicitly denied configuration ARN gave 'ResourceNotFoundException', expected AccessDeniedException" (expected message `User: <session-arn> is not authorized to perform: notifications:GetNotificationConfiguration on resource: <denied-arn> with an explicit deny in an identity-based policy`).
Cause 2: "an unissued nextToken was refused with ('ValidationException', 'nextToken is not a token this service issued')" and "the managed listing answered an unissued nextToken with ('ValidationException', 'nextToken is not a token this service issued'), expected ('ValidationException', 'Invalid nextToken')". Both listings' own issued tokens resume correctly, so only the refusal text diverges.
Cause 3: "expected the request to be refused, it answered {'notificationEvents': []}" for startTime=<now-1h>, endTime=<now-2h>; expected ('ValidationException', 'Invalid filter values. Start time <startTime> must be before end time <endTime>').

## Steps to Reproduce
Cause 1: create an IAM role trusted by the account, attach an inline policy allowing notifications:DeleteNotificationConfiguration on exactly one configuration ARN, assume it, and call DeleteNotificationConfiguration on a different configuration ARN in the same account — expect 403 AccessDeniedException with the no-identity-based-policy wording, observe 404-class ResourceNotFoundException. Repeat with a policy that Allows notifications:GetNotificationConfiguration on `arn:<partition>:notifications::<account>:configuration/*` and Denies one specific ARN, then call GetNotificationConfiguration on that denied ARN — expect AccessDeniedException with the explicit-deny clause.
Cause 2: call ListManagedNotificationConfigurations (and ListNotificationConfigurations) with maxResults=1 and a nextToken that matches ^[\w+-/=]+$ but was never issued (e.g. a base64 string of your own) — expect ValidationException 'Invalid nextToken', observe 'nextToken is not a token this service issued'.
Cause 3: call ListNotificationEvents with startTime one hour ago and endTime two hours ago (startTime after endTime) — expect ValidationException naming both instants, observe HTTP 200 with an empty notificationEvents list.
