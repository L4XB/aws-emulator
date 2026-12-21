Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded with {result!r}")
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c

# sesv2 SendEmail with TenantName accepts the send although the tenant is associated with none of the resources it references, and never aggregates the missing ARNs

> _Note: this issue was identified against the code base at commit `e94056a0c4e7bdc41fb7c8ba1b3eed26bea6b30c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
This issue carries 1 net-new cause; it must be closed before submitting.

Cause 1 of 1: a SendEmail that names a tenant is accepted with HTTP 200 and a minted MessageId even when NOTHING is associated with that tenant, and the emulator never produces the aggregated list of missing resource ARNs that AWS reports, nor does it distinguish the identity the From address actually resolves to (the verified domain) from the From address's own address identity.

AWS: Smithy SendEmail (POST /v2/email/outbound-emails, success 200) takes TenantName (target TenantName, @length min 1), ConfigurationSetName and FromEmailAddress; the operation's modelled errors are AccountSuspendedException, BadRequestException, LimitExceededException, MailFromDomainNotVerifiedException, MessageRejected, NotFoundException, SendingPausedException and TooManyRequestsException - AccessDeniedException is not in that list, so the refusal below is recorded behavior only (SES returns it as a service-common error). Recorded behavior: a send naming a tenant is refused HTTP 400 AccessDeniedException with the message 'Tenant not associated with resources [<arn>, <arn>, ...].' - the fixed text is 'Tenant not associated with resources [' ... '].', and the variable part is the comma-and-space joined list of EVERY resource ARN the request references that is not associated with the tenant, taken from the request and the emulator's state (the configuration-set ARN arn:aws:ses:<region>:<account>:configuration-set/<set> and the identity ARN arn:aws:ses:<region>:<account>:identity/<identity>). The list shrinks as associations are created: with nothing associated the refusal names both the configuration set and the sending DOMAIN identity; after CreateTenantResourceAssociation for the configuration-set ARN it names only the domain identity; associating the From ADDRESS's own identity ARN does NOT satisfy the requirement, because the send resolves to the domain identity, so the refusal still names only the domain-identity ARN; a tenant send that names no configuration set at all is likewise refused for the domain identity alone. The same requests WITHOUT TenantName are accepted throughout and each accepted send returns a distinct MessageId.

Emulator: every one of these sends answers HTTP 200 with content-type application/json and a MessageId (replay shows MessageId '010001a296027791-...'), with no refusal at any point, even though ListTenantResources reports the association state correctly. The emulator therefore never emits an AccessDeniedException for this condition and never builds the missing-ARN list, so none of the narrowing steps (both missing -> only the domain -> still only the domain after the address identity is associated) can be observed.

Why: a client relying on AWS's behavior uses the ARN list in the refusal message to discover exactly which associations it still has to create, and relies on the rule that an address identity does not stand in for the domain identity its address resolves to. Against the emulator the call always succeeds, so a multi-tenant application cannot test its tenant authorization wiring at all, and code that parses the refusal's ARN list is never exercised; the same request then fails in production.

Note: open issue 20261217T091532Z-sesv2-send-path-tenant-resource-status-gating-is.md describes the tenant gate for single-resource cases but does not carry this check's replay key and says nothing about aggregating several missing ARNs in one message or about the address-identity-vs-domain-identity resolution rule; this check is not covered by it.

Fix: the SendEmail handler's tenant gate - resolve TenantName, resolve the From address to the identity SES would use (its verified domain, not the address identity), collect every referenced resource ARN (configuration set, resolved identity) that has no association with the tenant, and refuse with AccessDeniedException listing all of them in request order before the message is accepted.

Traces: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

[mismatch] sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected
check_sesv2_send_email_through_a_tenant_without_its_sending_resources_rejected.py, line 163, in run:
    bare = _refusal(lambda: through_tenant(ConfigurationSetName=config_set))
  line 80, in _refusal:
    raise AssertionError(f"expected a refusal, the call succeeded with {result!r}")
AssertionError: expected a refusal, the call succeeded with {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '76', ...}, 'RetryAttempts': 0}, 'MessageId': '010001a296027791-429d4915-8287-27c1-8802-000000000002-000000'}

Expected (recorded AWS): HTTP 400, error code AccessDeniedException, message 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:configuration-set/<set>, arn:aws:ses:<region>:<account>:identity/<domain>].'
After associating the configuration-set ARN: HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/<domain>].'
After additionally associating the From address's own identity ARN: still HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/<domain>].'
A tenant send naming no configuration set: HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/<domain>].'
Actual (emulator): HTTP 200 with a MessageId in all four cases.

Fixed text: 'Tenant not associated with resources [' and '].'. Variable parts: the comma-and-space joined ARNs of the request's unassociated resources, built from the request (configuration set name, From address) and the emulator's account/region/association state. The region, account id, generated identity/set/tenant names, message ids, dates and content-length above are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected.
2. Using the verified baseline sending domain D, CreateEmailIdentity for an address sender@D, CreateConfigurationSet(S) and CreateTenant(T).
3. SendEmail(FromEmailAddress=sender@D, ConfigurationSetName=S) without TenantName -> expect HTTP 200 with a MessageId.
4. SendEmail(FromEmailAddress=sender@D, ConfigurationSetName=S, TenantName=T) -> expect HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:configuration-set/S, arn:aws:ses:<region>:<account>:identity/D].'; ListTenantResources(TenantName=T) must still be empty (the refused send must not create associations). The emulator instead answers 200 with a MessageId.
5. CreateTenantResourceAssociation(TenantName=T, ResourceArn=<configuration-set ARN of S>); ListTenantResources must list only that ARN. Repeat the step-4 send -> expect HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/D].'
6. CreateTenantResourceAssociation(TenantName=T, ResourceArn=arn:aws:ses:<region>:<account>:identity/sender@D); ListTenantResources must list both ARNs. Repeat the send -> expect the SAME refusal naming only the domain identity ARN (the address identity does not substitute for the domain the From address resolves to).
7. SendEmail(FromEmailAddress=sender@D, TenantName=T) with no ConfigurationSetName -> expect HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/D].'
8. SendEmail(FromEmailAddress=sender@D, ConfigurationSetName=S) without TenantName -> expect HTTP 200 with a MessageId distinct from the one in step 3.
