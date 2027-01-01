Issue-Source: trace-sweep-divergence
Issue-Trace: notifications-get-managed-notification-event-category-length-and-not-found
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: notifications-get-managed-notification-event-category-length-and-not-found notifications-managed-notification-event-reads-bounds
Issue-Shape-Id: com.amazonaws.notifications#Notifications
Issue-Key: notifications|GetManagedNotificationEvent|4xx->4xx|$.message
Issue-Key: notifications|GetManagedNotificationEvent|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: notifications|GetManagedNotificationEvent|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.notifications#Notifications
Issue-Trace-Services: com.amazonaws.notifications#Notifications
Issue-Commit: e371ed8e0e7a5720f70520b7754d4532ac25c04d

# notifications GetManagedNotificationEvent answers 401 UnauthorizedException for an arn path label that breaks its modeled @pattern instead of 400 ValidationException

> _Note: this issue was identified against the code base at commit `e371ed8e0e7a5720f70520b7754d4532ac25c04d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetManagedNotificationEvent

## Description
Cause 1 of 1: a `GET /managed-notification-events/{arn}` whose `arn` path label does not satisfy the label's modeled `@pattern` is answered by a front-door stage that reports the caller as unauthenticated, instead of by the modeled input-constraint refusal.

AWS: `GetManagedNotificationEvent` binds `arn` as a required `@httpLabel` of type `ManagedNotificationEventArn`, constrained by `@pattern` `^arn:[a-z-]{3,10}:notifications::[0-9]{12}:managed-notification-configuration/category/[a-zA-Z0-9\-]{3,64}/sub-category/[a-zA-Z0-9\-]{3,64}/event/[a-z0-9]{27}$`, and models `ValidationException` at HTTP 400 for an input that fails validation (Smithy: GetManagedNotificationEvent.arn @httpLabel @pattern on ManagedNotificationEventArn; errors AccessDeniedException 403, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400, InternalServerException 500 — `UnauthorizedException` is NOT in this operation's error set, nor in the service's common errors). A label whose category/sub-category segment is outside the 3..64 bound, or whose event id is not 27 lowercase alphanumerics, is a constraint failure on a present member, and the recorded answer for it is HTTP 400 with `x-amzn-errortype: ValidationException` and the body message `1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z-]{3,10}:notifications::[0-9]{12}:managed-notification-configuration/category/[a-zA-Z0-9\-]{3,64}/sub-category/[a-zA-Z0-9\-]{3,64}/event/[a-z0-9]{27}`. In that message the fixed text is `1 validation error detected: Value at '` … `' failed to satisfy constraint: Member must satisfy regular expression pattern: `; the variable parts are the offending member path taken from the request (`arn`) and the requirement taken from the model (the member's `@pattern` expression rendered without the whole-value `^`/`$` anchors). No value the caller submitted appears in it.

Emulator: the request is answered HTTP 401 with header `x-amzn-errortype: UnauthorizedException` and body `{"message":"Unauthorized"}`. The cause is a deliberate front-door stage placed ahead of everything else for exactly this one route: `EmulatedService::override_operation` checks `addressed_route::addresses_nothing::<ManagedEventRead<Eng>>` and, when any `@httpLabel` member of the input schema has a constraint violation, returns `::service_common::front_door::UnauthorizedTarget` instead of the gated operation — so the authorization gate, the validating walk (which is what would produce the 400 sentence above, with the unanchored `@pattern` rendering this service already implements) and the handler are all bypassed. Every other route of the service keeps the modeled 400 for a malformed ARN label; only this route is diverted to a 401.

Why: a client that sends a syntactically bad managed-notification-event ARN is told its credentials were rejected rather than that its input is malformed. `UnauthorizedException`/401 is not in the operation's modeled error set, so a generated SDK cannot deserialize it as a modeled error and surfaces it as an unknown/transport-level failure; credential-refreshing middleware and retry policies treat 401 as an authentication problem and will re-sign or re-authenticate and retry a request that can never succeed, while the validation detail naming the `arn` member and its required pattern is never delivered. Call-site error handling written against `ValidationException` never fires.

Fix: the front-door stage in `services/service-com-amazonaws-notifications-notifications/src/service/addressed_route.rs` and the branch that consults it in `EmulatedService::override_operation`. A path-label value that merely violates the label's modeled `@pattern`/length constraints must NOT be diverted to `UnauthorizedTarget`; it must fall through to the gated operation so the centralized deserialize → validate walk refuses it and `override_refusal` (src/service/validation.rs) words it as the modeled `ValidationException` at HTTP 400.

Traces: notifications-get-managed-notification-event-category-length-and-not-found#task#1 (representative) and notifications-managed-notification-event-reads-bounds#task#3 — both GetManagedNotificationEvent reads with an out-of-form `arn` label, both answered 401 instead of 400.

## Evidence
Replay cluster divergence_key `service=notifications|GetManagedNotificationEvent|status=400->401|keys=$.message,$headers.x-amzn-errortype,status`, verdict `mismatch`, affected_count 2.

Expected (recorded AWS answer):
  HTTP 400
  x-amzn-errortype: ValidationException
  $.message: "1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z-]{3,10}:notifications::[0-9]{12}:managed-notification-configuration/category/[a-zA-Z0-9\\-]{3,64}/sub-category/[a-zA-Z0-9\\-]{3,64}/event/[a-z0-9]{27}"

Actual (emulator):
  HTTP 401
  x-amzn-errortype: UnauthorizedException
  $.message: "Unauthorized"

Replay detail, verbatim: "status: expected 400, got 401 / $.message: value_mismatch (expected \"1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[a-z-]{3,10}:notifications::[0-9]{12}:managed-notification-configuration/category/[a-zA-Z0-9\\-]{3,64}/sub-category/[a-zA-Z0-9\\-]{3,64}/event/[a-z0-9]{27}\", got 'Unauthorized') / $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'UnauthorizedException')".

Code evidence: services/service-com-amazonaws-notifications-notifications/src/service.rs lines 277-281 return `::service_common::front_door::UnauthorizedTarget` when `addressed_route::addresses_nothing::<ManagedEventRead<Eng>>(self, req)` holds; services/service-com-amazonaws-notifications-notifications/src/service/addressed_route.rs lines 67-74 define that predicate as "any constraint violation on a member the input schema binds with @httpLabel", i.e. a plain @pattern failure on `arn`. No open issue covers this route's 401; the nearest open notifications issues (20261231T201141Z-notifications-updateeventrule-..., 20261108T010234Z-notifications-tag-plane-204-..., 20261104T055216Z-notifications-cloudwatch-alarm-...) concern other operations and other responses, and the two filed stub issues are for GetManagedNotificationChildEvent and ListManagedNotificationChannelAssociations.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `notifications-get-managed-notification-event-category-length-and-not-found`, step `task#1` (also reproduced by fixture `notifications-managed-notification-event-reads-bounds`, step `task#3`).
2. Equivalently, by hand: send a signed `GET /managed-notification-events/<arn>` to the notifications endpoint where `<arn>` is a managed-notification-event ARN whose category segment is shorter than 3 or longer than 64 characters (or whose trailing `/event/<id>` is not 27 lowercase alphanumerics), so the value breaks the label's modeled @pattern but is otherwise well formed.
3. Observe the response is HTTP 401 with `x-amzn-errortype: UnauthorizedException` and body `{"message":"Unauthorized"}`.
4. Expected: HTTP 400 with `x-amzn-errortype: ValidationException` and a message of the form `1 validation error detected: Value at 'arn' failed to satisfy constraint: Member must satisfy regular expression pattern: <the member's @pattern without its ^/$ anchors>`.
