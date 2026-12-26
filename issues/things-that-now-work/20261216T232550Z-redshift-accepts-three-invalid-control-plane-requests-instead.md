Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.authentication-profile-nested-object-value-rejected redshift.authentication-profile-with-password-key-rejected redshift.create-tags-batch-with-one-invalid-key-rejected-and-applies-none
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.authentication-profile-nested-object-value-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: redshift.authentication-profile-with-password-key-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: redshift.create-tags-batch-with-one-invalid-key-rejected-and-applies-none|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {got!r}")
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift accepts three invalid control-plane requests instead of refusing them: two malformed authentication-profile contents and a tag batch holding an invalid key (3 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthenticationProfile

## Description
Three net-new causes where the emulator returns HTTP 200 for a request AWS refuses. The existing open issue 20261209T113558Z-redshift-nine-net-new-rejection-defects-four-invalid.md covers a different set of rejection defects and does not carry any of these checks. Numbered below with their own failing check ids; all three must be closed.

Cause 1 of 3: CreateAuthenticationProfile accepts an AuthenticationProfileContent whose value is a nested JSON object.
  AWS: Smithy: CreateAuthenticationProfile.AuthenticationProfileContent is a required String; the operation models InvalidAuthenticationProfileRequestFault (client error, httpError 400, awsQueryError code InvalidAuthenticationProfileRequestFault). AWS requires the content to be a flat JSON map of string keys to scalar values, and refuses a nested object with 400 InvalidAuthenticationProfileRequestFault whose message is the fixed text "The profile map file doesn't contain valid content in JSON format. Edit the map file to add valid content in JSON format or specify another map file that contains valid content in JSON format. You can include a path to the file. Instead of a file, you can specify a JSON string." (entirely fixed text; nothing from the request is interpolated).
  Emulator: the call returns HTTP 200 and echoes the profile back, e.g. AuthenticationProfileContent '{"App_Name": "etl-runner", "sslmode": {"mode": "require"}}', storing an unusable profile.
  Why: a client that mis-nests its profile content gets a stored profile here and a 400 on AWS; the invalid profile then reads back as if valid, so the error surfaces only when a driver tries to use it.
  Fix: CreateAuthenticationProfile's input validation — parse AuthenticationProfileContent and refuse any non-scalar value with InvalidAuthenticationProfileRequestFault.
  Traces: redshift.authentication-profile-nested-object-value-rejected

Cause 2 of 3: CreateAuthenticationProfile accepts an AuthenticationProfileContent containing a Password key.
  AWS: Smithy: same operation and the same modeled InvalidAuthenticationProfileRequestFault (400). AWS forbids credential keys in the profile map and refuses the request with 400 InvalidAuthenticationProfileRequestFault naming the disallowed key; the key name in the message is taken from the request.
  Emulator: the call returns HTTP 200 and stores the profile, echoing content that includes the Password member.
  Why: a secret the API is supposed to reject is persisted in a readable control-plane object, and a client is given no signal that it has put a password somewhere AWS would never keep it — the opposite of the guardrail this operation exists to provide.
  Fix: CreateAuthenticationProfile's input validation — reject a content map carrying a Password (credential) key.
  Traces: redshift.authentication-profile-with-password-key-rejected

Cause 3 of 3: CreateTags accepts a batch in which one tag key is invalid, instead of refusing the batch and applying none of it.
  AWS: Smithy: CreateTags models InvalidTagFault (client error, httpError 400, awsQueryError code InvalidTagFault). A key containing a character outside the allowed set (here 'build#number') makes the whole call fail with 400 InvalidTagFault whose message is the fixed text "Tag keys may only contain unicode letters, digits, whitespace, or one of these symbols: _ . : / = + - @" and NO tag from the batch is applied — CreateTags is all-or-nothing.
  Emulator: the call returns HTTP 200 with an empty body, so the batch is accepted and the valid tags land alongside the invalid key.
  Why: a client relying on CreateTags being atomic ends up with a partially-tagged resource and an illegal tag key that AWS would never store; its retry/rollback logic never runs because no error is raised.
  Fix: CreateTags' tag-key validation and its all-or-nothing application — validate every key in the batch before mutating any state and raise InvalidTagFault.
  Traces: redshift.create-tags-batch-with-one-invalid-key-rejected-and-applies-none

## Evidence
Cause 1 — "AssertionError: expected a refusal, but the call succeeded: {'AuthenticationProfileName': 'sim2real-rs-apnest-...', 'AuthenticationProfileContent': '{\"App_Name\": \"etl-runner\", \"sslmode\": {\"mode\": \"require\"}}', ... 'HTTPStatusCode': 200 ...}" (check line 58/41). Expected: 400 InvalidAuthenticationProfileRequestFault with the "profile map file doesn't contain valid content in JSON format..." message.

Cause 2 — "AssertionError: expected a refusal, but the call succeeded: {'AuthenticationProfileName': 'sim2real-rs-appwd-...', 'AuthenticationProfileContent': '{\"App_Name\": \"bi-dashboard\", \"DbUser\": \"report_reader\", \"Password\": \"...\"}', ... 'HTTPStatusCode': 200 ...}" (check line 52/35).

Cause 3 — "AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" (check line 87/43). Expected: 400 InvalidTagFault, message "Tag keys may only contain unicode letters, digits, whitespace, or one of these symbols: _ . : / = + - @", and none of the batch's tags applied.

## Steps to Reproduce
1. CreateAuthenticationProfile(AuthenticationProfileName=<name>, AuthenticationProfileContent='{"App_Name": "etl-runner", "sslmode": {"mode": "require"}}') — the emulator answers 200 instead of 400 InvalidAuthenticationProfileRequestFault.
2. CreateAuthenticationProfile(AuthenticationProfileName=<name2>, AuthenticationProfileContent='{"App_Name": "bi-dashboard", "DbUser": "report_reader", "Password": "<secret>"}') — the emulator answers 200 and stores the password.
3. CreateClusterParameterGroup in family redshift-2.0, then CreateTags(ResourceName=<its ARN>, Tags=[{stage:blue},{region-owner:data-eng},{build#number:7}]) — the emulator answers 200; DescribeTags then shows the valid tags applied. AWS refuses with InvalidTagFault and applies none.
