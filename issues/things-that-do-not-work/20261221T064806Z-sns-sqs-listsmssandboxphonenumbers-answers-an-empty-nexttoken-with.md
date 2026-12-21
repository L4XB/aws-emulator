Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page
Issue-Key: sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page|_refusal#22|AssertionError|raise AssertionError(f"the call was answered instead of refused: {result!r}")
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.sns#AmazonSimpleNotificationService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 94b85f328a492d75ad73508963f1cd29ddec3a52

# sns__sqs: ListSMSSandboxPhoneNumbers answers an empty NextToken with HTTP 200 and a first page instead of refusing it 400 InvalidParameter

> _Note: this issue was identified against the code base at commit `94b85f328a492d75ad73508963f1cd29ddec3a52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSMSSandboxPhoneNumbers

## Description
Cause 1 of 1: `ListSMSSandboxPhoneNumbers` called with `NextToken=""` is answered with HTTP 200 and a page of results, where AWS refuses the empty token with a 400 `InvalidParameter`. Failing check id: sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page.

AWS: Smithy (com.amazonaws.sns) — ListSMSSandboxPhoneNumbers input member NextToken targets `nextToken` and the operation models InvalidParameterException with awsQueryError code `InvalidParameter` and httpResponseCode 400. The recording shows AWS treating an EMPTY NextToken on this operation not as "the first page" but as an invalid parameter value, and refusing it. Unlike the SNS listings proper (ListTopics, ListSubscriptions, ListSubscriptionsByTopic, ListPlatformApplications, ListPhoneNumbersOptedOut), which the same check confirms do answer an empty token with HTTP 200 and the same walk as no token at all, the two SMS listings served by AWS End User Messaging refuse it. The refusal is HTTP 400, error code `InvalidParameter`, message `Invalid parameter: The following parameters are null, empty or invalid: ['nextToken']` — the whole sentence is fixed text for this error class except the bracketed list, whose members are the wire names of the offending input members taken from the request (here the single member `nextToken`).

Emulator: the call is accepted. `sns.list_sms_sandbox_phone_numbers(NextToken="")` returns HTTP 200 with `{'PhoneNumbers': []}` — no error at all — so the check fails with `AssertionError: the call was answered instead of refused`. The emulator is evidently normalising an empty token to "no token" for every paginated SNS listing, instead of distinguishing the handful of operations that reject an empty value.

Why: a client that builds a pagination loop seeded with an empty-string token (a very common way to express "start at the beginning") gets a successful first page from the emulator and a 400 InvalidParameter from AWS, so code validated against the emulator breaks on the real service. Conversely, a client with error handling for that refusal never exercises it under the emulator, and negative-path tests that assert the refusal silently pass as successes.

Fix: ListSMSSandboxPhoneNumbers' input validation in its SNS operation handler — an explicitly supplied but empty `nextToken` must be rejected with InvalidParameterException (HTTP 400, code `InvalidParameter`) carrying the message above, rather than being coerced to an absent token by the shared pagination-token handling. Note the check's next assertion — ListOriginationNumbers with an empty NextToken must be refused `ValidationException` / `Invalid parameter: NextToken` (that operation models ValidationException at HTTP 400) — was never reached because the run aborted here, so it is unverified against the emulator; the same shared coercion is the likely reason it would also be wrongly accepted, and whoever fixes this should check that sibling operation in the same pass.

Traces: sns__sqs.list-operations-treat-an-empty-next-token-as-the-first-page (assertion at check line 136 via _refusal at line 41).

## Evidence
Expected (AWS): `ListSMSSandboxPhoneNumbers(NextToken="")` -> HTTP 400, Error.Code `InvalidParameter`, Error.Message `Invalid parameter: The following parameters are null, empty or invalid: ['nextToken']`. Fixed text: `Invalid parameter: The following parameters are null, empty or invalid: [...]`; variable part: the bracketed list of offending member wire names from the request, here `'nextToken'`.

Actual (emulator): HTTP 200 with a normal result page —
`AssertionError: the call was answered instead of refused: {'PhoneNumbers': [], 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}`

The same check confirms the emulator is correct for the listings that DO accept an empty token: ListTopics, ListSubscriptions, ListSubscriptionsByTopic, ListPlatformApplications and ListPhoneNumbersOptedOut each answered an empty token HTTP 200 and produced the same item walk as the token-less call, including the check's own topic and subscription. The divergence is confined to the operations that must refuse it.

## Steps to Reproduce
1. Call `sns:ListSMSSandboxPhoneNumbers` with no NextToken and confirm it answers HTTP 200 with a `PhoneNumbers` list (this part matches AWS).
2. Call `sns:ListSMSSandboxPhoneNumbers(NextToken="")`.
   Observed: HTTP 200 with `{'PhoneNumbers': []}`.
   Expected: HTTP 400, Error.Code `InvalidParameter`, Error.Message `Invalid parameter: The following parameters are null, empty or invalid: ['nextToken']`.
3. (Same pass, not reached in this run) Call `sns:ListOriginationNumbers(NextToken="")` and confirm it is refused HTTP 400 `ValidationException` with message `Invalid parameter: NextToken`.
4. Confirm no regression on the listings that accept an empty token: ListTopics, ListSubscriptions, ListSubscriptionsByTopic, ListPlatformApplications and ListPhoneNumbersOptedOut with `NextToken=""` must each still answer HTTP 200 and return the same items as the call without a token.
