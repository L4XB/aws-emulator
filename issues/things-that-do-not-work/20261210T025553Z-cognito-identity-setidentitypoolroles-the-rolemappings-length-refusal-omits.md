Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.role-mappings-eleventh-provider-entry-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.role-mappings-eleventh-provider-entry-rejected|run#22|AssertionError|assert _masked(message) == expected, f"refusal message was {message!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f

# cognito-identity SetIdentityPoolRoles: the RoleMappings @length refusal omits the offending value from AWS's "1 validation error detected" message

> _Note: this issue was identified against the code base at commit `8c5b13a1ce6d65bc2a31d7f7eeaca2d7b996758f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetIdentityPoolRoles

## Description
Cause 1 of 1: SetIdentityPoolRoles correctly refuses an over-limit RoleMappings map with ValidationException, but the message drops the `Value '{...}' ` clause that AWS's constraint envelope always carries, so the refusal does not name the value that failed the constraint.

AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice): SetIdentityPoolRoles.RoleMappings targets RoleMappingMap with @length {min: 0, max: 10}; the service answers a modeled constraint violation as HTTP 400 ValidationException. AWS renders a single constraint violation in its standard framework envelope, which names the member AND the rejected value:
  `1 validation error detected: Value '<rendered value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to <max>`
Fixed text of this message class: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `. Variable parts, all taken from the request and the model: the rendered rejected value (for a map, the map as the service prints it — entries `key=<value object reference>`, in no documented order; the check therefore masks each value and sorts the keys before comparing), the member name as it appears on the wire (`roleMappings`), and the modeled maximum (10 for RoleMappingMap). Nothing in this message is specific to one run — the keys are exactly the `<providerName>:<clientId>` keys the caller sent.

Emulator: for the same request the emulator answers ValidationException (code is right) with the value clause removed entirely:
  actual:   `1 validation error detected: Value at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10`
  expected: `1 validation error detected: Value '{<key1>=<mapping>, ..., <key11>=<mapping>}' at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10`
So the emulator emits `Value at '` where AWS emits `Value '<value>' at '`. The member name, constraint sentence and limit match; only the rejected value is missing.

Why: a client (or a human reading a log) relying on AWS's envelope cannot tell WHICH value was refused. Tooling that parses the envelope — extracting the rejected value between `Value '` and `' at '`, a very common pattern for surfacing which input a batch of providers broke on — either fails to match or mis-parses the member name as the value, and any assertion on the AWS-worded message fails even though the status and error code are right. It also makes the counted-envelope form inconsistent with other constraint refusals that do include the value.

Fix: the SetIdentityPoolRoles constraint-validation path for the cognito-identity service — the shared constraint-report/message formatter that builds the `1 validation error detected: ...` envelope must render the offending value (for a map input, its entry rendering) into the `Value '<...>'` slot for @length violations on map members, rather than emitting the envelope with the slot elided. Side conditions already observed correct and to keep: HTTP 400 / `ValidationException`, and the refused update leaves the previously stored ten-entry mapping untouched.

Traces: cognito-identity.role-mappings-eleventh-provider-entry-rejected — stores a ten-entry RoleMappings, reads it back, then submits an eleventh entry and compares the (value-masked, key-sorted) refusal message against AWS's envelope.

## Evidence
Check: cognito-identity.role-mappings-eleventh-provider-entry-rejected [mismatch]

AssertionError raised at check_cognito_identity_role_mappings_eleventh_provider_entry_rejected.py:119
  assert _masked(message) == expected, f"refusal message was {message!r}"
  AssertionError: refusal message was "1 validation error detected: Value at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10"

Error code assertion passed (ValidationException), so only the message diverges.

Expected (AWS wording, value masked / keys sorted by the check):
  1 validation error detected: Value '{<provider>:<clientId_1>=<mapping>, ... , <provider>:<clientId_11>=<mapping>}' at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10
Actual (emulator):
  1 validation error detected: Value at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10

Model basis: SetIdentityPoolRoles input member RoleMappings -> RoleMappingMap, @length {min 0, max 10}; modeled errors include a 400 client-side validation refusal.

## Steps to Reproduce
1. cognito-idp: CreateUserPool, then CreateUserPoolClient 11 times (GenerateSecret=False) to get 11 client ids.
2. cognito-identity: CreateIdentityPool(AllowUnauthenticatedIdentities=False) with CognitoIdentityProviders listing all 11 (ProviderName=cognito-idp.<region>.amazonaws.com/<userPoolId>, ClientId=<each>).
3. Build keys `<providerName>:<clientId>` and mappings {"Type": "Token", "AmbiguousRoleResolution": "Deny"}.
4. SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={}, RoleMappings=<first 10 keys>) — succeeds; GetIdentityPoolRoles reads the ten back.
5. With botocore parameter_validation disabled (so the oversized map reaches the service), call SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={}, RoleMappings=<all 11 keys>).
6. Observe the ClientError: Code is ValidationException as expected, but Message is `1 validation error detected: Value at 'roleMappings' failed to satisfy constraint: Member must have length less than or equal to 10` — missing the `Value '{<entries>}'` clause AWS includes between `Value ` and ` at 'roleMappings'`.
