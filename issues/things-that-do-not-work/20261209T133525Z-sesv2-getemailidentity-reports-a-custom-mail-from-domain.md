Issue-Source: trace-sweep-divergence
Issue-Trace: email-email-identity-verification-and-dkim-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: email-email-identity-verification-and-dkim-lifecycle sesv2-send-email-sending-authorization-identity-arn
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|GetEmailIdentity|2xx->2xx|$.MailFromAttributes.MailFromDomain
Issue-Key: sesv2|GetEmailIdentity|2xx->2xx|$.MailFromAttributes.MailFromDomainStatus
Issue-Related: 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md
Issue-Commit: 2c1b7f172262dc7e4a7fb4d38aa036e43871a7df

# sesv2 GetEmailIdentity reports a custom MAIL FROM domain and a spurious verification error on identities that have neither

> _Note: this issue was identified against the code base at commit `2c1b7f172262dc7e4a7fb4d38aa036e43871a7df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEmailIdentity

## Description
Two net-new causes in the SESv2 email-identity read path, both from the same root fault: the identity state seeds MAIL FROM and verification fields with fabricated values instead of leaving them unset, so GetEmailIdentity reports a custom MAIL FROM domain that was never configured and a verification error that never occurred. Smithy (com.amazonaws.sesv2, SimpleEmailService_v2): MailFromAttributes { MailFromDomain, MailFromDomainStatus, BehaviorOnMxFailure } — MailFromDomain is documented as 'the name of a domain that an email identity uses as a custom MAIL FROM domain', and BehaviorOnMxFailure USE_DEFAULT_VALUE is documented as 'the mail is sent using amazonses.com as the MAIL FROM domain', i.e. amazonses.com is the fallback used when NO custom MAIL FROM domain exists and is not itself a configured custom domain; VerificationInfo.ErrorType is documented as 'the reason for the failure describing why Amazon SES was not able to successfully verify the identity', so it is only present once verification has actually failed.

Cause 1 of 2: GetEmailIdentity on a freshly created domain identity invents both a custom MAIL FROM domain and a verification error. AWS: for an identity on which PutEmailIdentityMailFromAttributes has not been called, the read returns MailFromAttributes with BehaviorOnMxFailure USE_DEFAULT_VALUE and MailFromDomain / MailFromDomainStatus UNSET, and omits VerificationInfo.ErrorType entirely while nothing has failed. Emulator: MailFromDomain 'amazonses.com', MailFromDomainStatus 'SUCCESS' and VerificationInfo.ErrorType 'TYPE_NOT_FOUND'. Why: a client that reads MailFromDomain to decide whether a custom MAIL FROM domain is configured (and whether it must publish the MX record) concludes one is already configured and verified, so it skips the configuration it still needs; a client that polls VerificationInfo.ErrorType sees a hard DNS failure (TYPE_NOT_FOUND) on an identity whose verification has not even failed, and aborts a verification that would have succeeded. Fix: the GetEmailIdentity serializer plus the email-identity state's MAIL FROM / verification defaults — MailFromDomain and MailFromDomainStatus must stay absent until PutEmailIdentityMailFromAttributes sets them, and ErrorType must be emitted only on a failed verification. Traces: email-email-identity-verification-and-dkim-lifecycle#task#4.

Cause 2 of 2: the same fabricated MAIL FROM pair on an identity read in the sending-authorization flow. AWS: MailFromDomain and MailFromDomainStatus are unset for that identity too, because no custom MAIL FROM domain was ever put on it. Emulator: MailFromDomain 'amazonses.com', MailFromDomainStatus 'SUCCESS'. Why: as Cause 1 — the read is indistinguishable from an identity that genuinely has a verified custom MAIL FROM domain, so sending-authorization callers cannot tell the two states apart. Fix: as Cause 1 (the shared identity-state default, so the same read path serves every fixture). Traces: sesv2-send-email-sending-authorization-identity-arn#task#2.

Relation to open issues: 20261029T171854Z-sesv2-email-identity-dkim-and-mail-from-attributes-are.md covers MailFromAttributes being ABSENT and the DKIM members on this operation; it does not cover MailFromAttributes being PRESENT with fabricated MailFromDomain/MailFromDomainStatus values, and the replay reports both clusters here as unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 356/396 steps passed).
Cause 1 — fixture email-email-identity-verification-and-dkim-lifecycle, step task#4, GetEmailIdentity, status expected 200, got 200: $.MailFromAttributes.MailFromDomain expected unset (None), got 'amazonses.com'; $.MailFromAttributes.MailFromDomainStatus expected unset (None), got 'SUCCESS'; $.VerificationInfo.ErrorType expected unset (None), got 'TYPE_NOT_FOUND'.
Cause 2 — fixture sesv2-send-email-sending-authorization-identity-arn, step task#2, GetEmailIdentity, status expected 200, got 200: $.MailFromAttributes.MailFromDomain expected unset (None), got 'amazonses.com'; $.MailFromAttributes.MailFromDomainStatus expected unset (None), got 'SUCCESS'.
The diverging values are fixed enum/domain constants, not per-run values: 'amazonses.com' is the documented default-behavior fallback domain and 'SUCCESS'/'TYPE_NOT_FOUND' are modeled enum members, so none of this is environment-specific.

## Steps to Reproduce
1. Replay fixture email-email-identity-verification-and-dkim-lifecycle, step task#4, and fixture sesv2-send-email-sending-authorization-identity-arn, step task#2, against the emulator.
2. Cause 1: CreateEmailIdentity for a domain identity, then call GetEmailIdentity on it WITHOUT calling PutEmailIdentityMailFromAttributes. Inspect MailFromAttributes.MailFromDomain / MailFromDomainStatus (must be absent; only BehaviorOnMxFailure is reported) and VerificationInfo.ErrorType (must be absent).
3. Cause 2: create the sending-authorization identity used by that fixture and call GetEmailIdentity on it; inspect the same two MailFromAttributes members.
4. Then call PutEmailIdentityMailFromAttributes with a real MAIL FROM domain and re-read: only now may MailFromDomain and MailFromDomainStatus appear, and MailFromDomainStatus must start at PENDING rather than SUCCESS.
