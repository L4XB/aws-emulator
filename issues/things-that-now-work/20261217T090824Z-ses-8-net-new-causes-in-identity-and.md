Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses.list-identities-max-items-above-1000-rejected ses.list-identities-max-items-outside-one-to-thousand-rejected ses.verify-domain-identity-malformed-domain-rejected ses.verify-domain-identity-again-returns-the-stored-token ses.verify-domain-identity-token-survives-reverify-and-delete ses.send-email-reject-message-mail-from-without-mx-rejected ses.send-raw-email-reject-message-mail-from-without-mx-rejected ses.send-email-unknown-configuration-set-outranks-mail-from-rejection ses.send-email-from-a-deeper-subdomain-applies-the-verified-subdomain-mail-from-rejected ses.send-email-ignores-mail-from-of-a-pending-subdomain-identity ses.send-raw-email-unverified-from-header-rejected ses.send-raw-email-malformed-recipient-beside-a-valid-one-rejects-the-message ses.send-bulk-templated-email-default-template-data-past-262144-characters-rejected ses.send-bulk-templated-email-fails-only-the-malformed-destinations
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses.list-identities-max-items-above-1000-rejected|run#8|AssertionError|assert refused == (
Issue-Key: ses.list-identities-max-items-outside-one-to-thousand-rejected|run#8|AssertionError|assert got == expected, f"MaxItems={bad}: expected {expected!r}, got {got!r}"
Issue-Key: ses.verify-domain-identity-malformed-domain-rejected|run#8|AssertionError|assert got == ("InvalidParameterValue", f"Invalid domain name {name}."), (
Issue-Key: ses.verify-domain-identity-again-returns-the-stored-token|run#25|AssertionError|assert reborn == token, (
Issue-Key: ses.verify-domain-identity-token-survives-reverify-and-delete|run#20|AssertionError|assert reborn == token, (
Issue-Key: ses.send-email-reject-message-mail-from-without-mx-rejected|_until_refused#20|AssertionError|raise AssertionError(f"expected the send to be refused, but it kept succeeding: {result!r}")
Issue-Key: ses.send-raw-email-reject-message-mail-from-without-mx-rejected|_until_refused#20|AssertionError|raise AssertionError(f"expected the send to be refused, but it kept succeeding: {result!r}")
Issue-Key: ses.send-email-unknown-configuration-set-outranks-mail-from-rejection|_until_refused#26|AssertionError|raise AssertionError(f"expected the send to be refused, but it kept succeeding: {result!r}")
Issue-Key: ses.send-email-from-a-deeper-subdomain-applies-the-verified-subdomain-mail-from-rejected|_until_refused#19|AssertionError|raise AssertionError(f"expected the send to be refused, but it kept succeeding: {result!r}")
Issue-Key: ses.send-email-ignores-mail-from-of-a-pending-subdomain-identity|_first_refusal#27|Timeout|time.sleep(min(2.0 * 2**attempt, 20.0))
Issue-Key: ses.send-raw-email-unverified-from-header-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected SES to refuse the send, but it accepted it: {result!r}")
Issue-Key: ses.send-raw-email-malformed-recipient-beside-a-valid-one-rejects-the-message|run#11|AssertionError|assert via_header == expected, (
Issue-Key: ses.send-bulk-templated-email-default-template-data-past-262144-characters-rejected|run#16|AssertionError|assert got == (
Issue-Key: ses.send-bulk-templated-email-fails-only-the-malformed-destinations|run#15|AssertionError|assert mixed[2] == {"Status": "InvalidParameterValue", "Error": "The template data is invalid"}, (
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# ses: 8 net-new causes in identity and the send path — MAIL FROM RejectMessage never enforced, unverified raw From header accepted, bulk replacement data unvalidated, and four refusals carry emulator-authored codes/messages

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
Eight independent root causes in the SES (v1) identity and send surfaces, all found by replaying the behavioral suite against the emulator. Each cause below must be closed before this issue is submitted.

Cause 1 of 8: ListIdentities MaxItems bound refusal uses an emulator-authored error class and sentence.
AWS: Smithy: ListIdentities.MaxItems targets MaxItems (integer, pageSize of the paginator); the operation declares no modeled errors, and the recorded behavior is an awsQuery client error with Code `InvalidParameterValue` and message `Value <n> for parameter MaxItems is invalid. MaxItems must be between 1 and 1000.` — fixed text `Value `, ` for parameter MaxItems is invalid. MaxItems must be between 1 and 1000.`, with `<n>` the rejected MaxItems value taken from the request. Both 0 and 1001 are refused this way; 1 and 1000 are accepted.
Emulator: answers Code `ValidationException` with `MaxItems must be between 1 and 1000 inclusive, got 1001` — a code SES does not use on this operation and a sentence SES never writes.
Why: a client that branches on `InvalidParameterValue` (or matches SES's sentence) sees an unknown error class and mishandles an out-of-range page size; botocore maps the code to a different exception class than the one the SDK models for SES.
Fix: the ListIdentities handler's MaxItems validation — it must raise the awsQuery `InvalidParameterValue` refusal with SES's sentence instead of the generic framework ValidationException.
Traces: ses.list-identities-max-items-above-1000-rejected, ses.list-identities-max-items-outside-one-to-thousand-rejected.

Cause 2 of 8: VerifyDomainIdentity's malformed-domain refusal uses the same emulator-authored class and sentence.
AWS: Smithy: VerifyDomainIdentity.Domain is required and declares no modeled error; recorded behavior is Code `InvalidParameterValue` with message `Invalid domain name <domain>.` — fixed text `Invalid domain name ` plus the rejected Domain from the request and a trailing period. An empty Domain is refused `InvalidParameterValue` / `Domain name not specified.` Names refused include an illegal character, a leading hyphen, an empty label and an `@`.
Emulator: answers Code `ValidationException` with `Domain must be a domain name of the form [SubDomain.]Domain.TopLevelDomain, got "<domain>"`.
Why: the same class/sentence mismatch as cause 1 on the identity-creation path — callers that detect a bad domain by SES's code cannot.
Fix: the VerifyDomainIdentity handler's domain validation.
Traces: ses.verify-domain-identity-malformed-domain-rejected.

Cause 3 of 8: the domain verification token is not stable — re-verifying a domain after DeleteIdentity mints a new token.
AWS: Smithy: VerifyDomainIdentity output VerificationToken is required. Recorded behavior: the token is a property of the domain, not of the identity record — a repeat call, a call with the domain in upper case, and a call after DeleteIdentity all return the identical token (base64 of 32 bytes), so a TXT record published once keeps verifying the domain.
Emulator: a repeat call returns the stored token, but after DeleteIdentity the next VerifyDomainIdentity mints a fresh token (`nkDwrst6...` where the earlier one was `e97cEXKP...`; second check: `evJxCPVl...` vs `whLw3BaR...`).
Why: an operator who deletes and re-adds a domain identity — or any tooling that re-runs VerifyDomainIdentity idempotently — is told to republish a different TXT record, and the already-published record no longer verifies the domain.
Fix: the identity state that holds domain verification tokens: the token must be derived from / retained for the domain across DeleteIdentity rather than regenerated per identity record.
Traces: ses.verify-domain-identity-again-returns-the-stored-token, ses.verify-domain-identity-token-survives-reverify-and-delete.

Cause 4 of 8: BehaviorOnMXFailure=RejectMessage is never enforced on the send path — a custom MAIL FROM domain with no MX record does not refuse the send.
AWS: Smithy: SendEmail/SendRawEmail/SendBulkTemplatedEmail all declare MailFromDomainNotVerifiedException (awsQueryError code `MailFromDomainNotVerifiedException`, HTTP 400), documented as "the message could not be sent because Amazon SES could not read the MX record required to use the specified MAIL FROM domain". Recorded behavior: with SetIdentityMailFromDomain(MailFromDomain=<no-MX domain>, BehaviorOnMXFailure=RejectMessage) on the verified identity, every send from that identity is refused with Code `MailFromDomainNotVerifiedException` and the fixed message `DNS setup for MAIL FROM domain is invalid.` (no variable part); switching to UseDefaultValue makes the identical send succeed. The setting is applied by the most granular verified identity: a sender one label below a verified subdomain is held to that subdomain's setting, while the parent apex, which carries no setting, is unaffected. An identity still Pending does not apply its own setting (it sends by inheritance from the verified parent) until it verifies.
Emulator: GetIdentityMailFromDomainAttributes reads the setting back correctly, but SendEmail and SendRawEmail keep returning 200 with a MessageId; the refusal never appears, even after bounded retries. In the precedence check the ConfigurationSetDoesNotExist refusal fires correctly and only the MAIL FROM stage is missing. ses.send-email-ignores-mail-from-of-a-pending-subdomain-identity times out waiting for the same refusal that never comes after the subdomain verifies.
Why: the MAIL FROM feature is inert — a client testing its bounce-domain configuration gets delivery confirmations for messages real SES refuses, and no test of the RejectMessage policy can fail against the emulator.
Fix: the SendEmail/SendRawEmail (and SendBulkTemplatedEmail) send-path validation: after the configuration-set check and before accepting, resolve the most granular verified identity for the Source/From domain and refuse with MailFromDomainNotVerifiedException when its MAIL FROM domain is unverified (no MX) and BehaviorOnMXFailure is RejectMessage.
Traces: ses.send-email-reject-message-mail-from-without-mx-rejected, ses.send-raw-email-reject-message-mail-from-without-mx-rejected, ses.send-email-unknown-configuration-set-outranks-mail-from-rejection, ses.send-email-from-a-deeper-subdomain-applies-the-verified-subdomain-mail-from-rejected, ses.send-email-ignores-mail-from-of-a-pending-subdomain-identity.

Cause 5 of 8: SendRawEmail does not check the MIME From header against the verified identities.
AWS: Smithy: SendRawEmail declares MessageRejected (awsQueryError `MessageRejected`, HTTP 400); SendRawEmail.Source is optional, and when the raw message carries a From header SES validates that header's address too. Recorded behavior: with a verified Source and a From header on an unverified domain, the send is refused with Code `MessageRejected` and message `Email address is not verified. The following identities failed the check in region <REGION>: <address>` — fixed text `Email address is not verified. The following identities failed the check in region `, `: `, with the upper-case region of the endpoint and the From header's address as the variable parts; the refused address and its domain are not registered as identities afterwards.
Emulator: accepts the send, returning 200 with a MessageId, so the From header is never checked.
Why: a client can send mail claiming any From identity through the emulator; the sender-authorization rule the whole SES identity model exists to enforce is not exercised.
Fix: the SendRawEmail handler's sender validation — parse the raw message's From header and hold it to the same identity check as Source.
Traces: ses.send-raw-email-unverified-from-header-rejected.

Cause 6 of 8: SendRawEmail's malformed-recipient refusal carries the wrong message when the recipient comes from the To header.
AWS: recorded behavior: a recipient without an `@domain` refuses the whole message with Code `InvalidParameterValue` and the fixed message `Missing final '@domain'` (no variable part), whether the address is named in Destinations or only in the message's To header; the same message with well-formed recipients is accepted with a MessageId.
Emulator: refuses the Destinations form correctly, but for the header-derived form answers `InvalidParameterValue` with `Domain contains control or whitespace` — a different sentence, which suggests the whole comma-separated To header is parsed as one address rather than split into addresses.
Why: a client matching SES's refusal text (or logging it for diagnosis) sees a defect report that names the wrong problem; the header address list is also mis-parsed.
Fix: SendRawEmail's recipient extraction/validation — split the To/Cc/Bcc headers into addresses and validate each with the same rule used for Destinations.
Traces: ses.send-raw-email-malformed-recipient-beside-a-valid-one-rejects-the-message.

Cause 7 of 8: SendBulkTemplatedEmail's DefaultTemplateData length refusal embeds the rejected value in the message.
AWS: Smithy: SendBulkTemplatedEmail.DefaultTemplateData is required with @length max 262144. Recorded behavior at 262145 characters: Code `ValidationError` with `1 validation error detected: Value at 'defaultTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144` — the fixed framework text, with the member name `defaultTemplateData` and the bound `262144` as its variable parts, and no copy of the value. Exactly 262144 characters is accepted and sent.
Emulator: answers the same code but splices the whole rejected payload into the sentence: `1 validation error detected: Value '{"k":"bound","pad":"xxx…' at 'defaultTemplateData' failed to satisfy constraint: Member must have length less than or equal to 262144`.
Why: the message no longer matches AWS's constraint-violation text, and a quarter-megabyte payload is echoed back into the error (and into client logs).
Fix: the constraint-violation serializer used by this operation's validation: the oversized-member form omits the value.
Traces: ses.send-bulk-templated-email-default-template-data-past-262144-characters-rejected.

Cause 8 of 8: SendBulkTemplatedEmail does not validate each destination's ReplacementTemplateData.
AWS: Smithy: SendBulkTemplatedEmail returns one BulkEmailDestinationStatus per destination, each carrying Status, optional Error and optional MessageId. Recorded behavior: a destination whose ReplacementTemplateData is not parseable as JSON fails only its own slot with `{"Status": "InvalidParameterValue", "Error": "The template data is invalid"}` (fixed text, no variable part), in request order, while the valid destinations beside it are each sent with their own MessageId — exactly as the malformed-address slot fails with `{"Status": "InvalidParameterValue", "Error": "Missing final '@domain'"}`.
Emulator: the malformed-address slot is reported correctly, but the slot carrying unparseable replacement data (`ticket=T-3`) comes back `{"Status": "Success", "MessageId": ...}`.
Why: a bulk caller is told a message was accepted whose per-recipient substitutions SES would have refused, so a broken merge payload is silently treated as delivered.
Fix: the SendBulkTemplatedEmail handler's per-destination validation — parse ReplacementTemplateData per slot and fill that slot's Status/Error instead of accepting it.
Traces: ses.send-bulk-templated-email-fails-only-the-malformed-destinations.

## Evidence
Replayed against the emulator (suite service heading `### ses`):

Cause 1 — expected ('InvalidParameterValue', 'Value 1001 for parameter MaxItems is invalid. MaxItems must be between 1 and 1000.'); got ('ValidationException', 'MaxItems must be between 1 and 1000 inclusive, got 1001'). Same for MaxItems=0.

Cause 2 — VerifyDomainIdentity(Domain='…_x!.example.com'): expected ('InvalidParameterValue', 'Invalid domain name …_x!.example.com.'); got ('ValidationException', 'Domain must be a domain name of the form [SubDomain.]Domain.TopLevelDomain, got "…_x!.example.com"').

Cause 3 — 'verifying the domain after DeleteIdentity minted 'nkDwrst6PA9tB9X5xtMx29uFjeHV6jrxNmc7Ox38+8A=', not the earlier 'e97cEXKPQ/Vmt8Yt9zyarL3rEnRPgKRZlDUKH5jmYa4='' and 're-verifying the deleted domain minted 'evJxCPVlDDh0bXDBoc4oKjWgLU4y2ykbBEb7NbxED+k='; the original token was 'whLw3BaRbTJAuKtnfo1jE2mWFHA1XV8BKglUPg8hG+o=''. (The literal tokens are per-run values; the requirement is that the three calls return one and the same token.)

Cause 4 — after SetIdentityMailFromDomain(..., BehaviorOnMXFailure='RejectMessage') reads back correctly, SendEmail/SendRawEmail answer HTTP 200 with a MessageId on every bounded retry: 'expected the send to be refused, but it kept succeeding: {'MessageId': '0100a97f1a408f7a-…', 'ResponseMetadata': {'HTTPStatusCode': 200, …}}'. Expected ('MailFromDomainNotVerifiedException', 'DNS setup for MAIL FROM domain is invalid.'). The pending-subdomain check simply times out (60 s) waiting for that refusal.

Cause 5 — raw send with verified Source and From header 'author@<unverified>.example.com' answered 200 with a MessageId; expected ('MessageRejected', 'Email address is not verified. The following identities failed the check in region <REGION>: author@<unverified>.example.com').

Cause 6 — To header holding one address with no @domain: expected ('InvalidParameterValue', "Missing final '@domain'"); got ('InvalidParameterValue', 'Domain contains control or whitespace'). The Destinations form of the same message is refused correctly.

Cause 7 — got ('ValidationError', '1 validation error detected: Value \'{"k":"bound","pad":"xxxx…\' at \'defaultTemplateData\' failed to satisfy constraint: Member must have length less than or equal to 262144'); expected the same code with 'Value at \'defaultTemplateData\' failed to satisfy constraint: …' (no value spliced in).

Cause 8 — Status[2] for the destination whose ReplacementTemplateData is 'ticket=T-3' came back {'Status': 'Success', 'MessageId': '0100c6dc4f796fda-…'}; expected {'Status': 'InvalidParameterValue', 'Error': 'The template data is invalid'}. Status[0] (malformed address) was correct.

## Steps to Reproduce
Replay the listed behavioral checks against the emulator (suite simparity-behavioral-aws-v1, service ses):
1. ses.list-identities-max-items-above-1000-rejected and ses.list-identities-max-items-outside-one-to-thousand-rejected — ListIdentities(MaxItems=1001) and (MaxItems=0).
2. ses.verify-domain-identity-malformed-domain-rejected — VerifyDomainIdentity with an illegal character, a leading hyphen, an empty label, an '@', and an empty Domain.
3. ses.verify-domain-identity-again-returns-the-stored-token / ses.verify-domain-identity-token-survives-reverify-and-delete — VerifyDomainIdentity(domain), repeat, upper-case, DeleteIdentity, then VerifyDomainIdentity(domain) again and compare tokens.
4. ses.send-email-reject-message-mail-from-without-mx-rejected, ses.send-raw-email-reject-message-mail-from-without-mx-rejected, ses.send-email-unknown-configuration-set-outranks-mail-from-rejection, ses.send-email-from-a-deeper-subdomain-applies-the-verified-subdomain-mail-from-rejected, ses.send-email-ignores-mail-from-of-a-pending-subdomain-identity — verify a subdomain, SetIdentityMailFromDomain(MailFromDomain='bounce.<subdomain>', BehaviorOnMXFailure='RejectMessage'), then SendEmail/SendRawEmail from that identity.
5. ses.send-raw-email-unverified-from-header-rejected — SendRawEmail with a verified Source and a From header on an unverified domain.
6. ses.send-raw-email-malformed-recipient-beside-a-valid-one-rejects-the-message — SendRawEmail with no Destinations and a To header listing one valid address and one with no @domain.
7. ses.send-bulk-templated-email-default-template-data-past-262144-characters-rejected — SendBulkTemplatedEmail with DefaultTemplateData of 262145 characters.
8. ses.send-bulk-templated-email-fails-only-the-malformed-destinations — SendBulkTemplatedEmail with three destinations, the third carrying ReplacementTemplateData='ticket=T-3'.
