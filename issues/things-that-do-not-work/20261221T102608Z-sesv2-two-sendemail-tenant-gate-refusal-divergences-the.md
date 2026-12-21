Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.send-email-for-disabled-tenant-rejected-until-reinstated sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.send-email-for-disabled-tenant-rejected-until-reinstated|run#27|AssertionError|assert refused == paused, f"SendEmail for the disabled tenant gave {refused!r}"
Issue-Key: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected|run#20|AssertionError|assert bare == missing(set_arn, domain_arn), (
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 11e7c268cb64f37cad81608277edc88db9c70198

# sesv2: two SendEmail tenant-gate refusal divergences — the disabled-tenant MessageRejected message drops the angle brackets around the tenant ARN, and the tenant missing-resources list names the From address's own identity instead of the sending domain identity (and in the wrong order)

> _Note: this issue was identified against the code base at commit `11e7c268cb64f37cad81608277edc88db9c70198`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
This issue carries 2 net-new causes; BOTH must be closed before submitting. Both are in the SendEmail tenant gate of the sesv2 emulator, which now refuses these sends but words/populates the refusal differently from AWS.

Cause 1 of 2: the refusal of a send through a tenant whose customer-managed sending status is DISABLED omits the angle brackets AWS puts around the tenant ARN. Failing check: sesv2.send-email-for-disabled-tenant-rejected-until-reinstated.
AWS: Smithy SendEmail (POST /v2/email/outbound-emails, success 200) models MessageRejected as a client error with httpError 400; TenantName is target TenantName with @length min 1. Recorded behavior for a tenant whose CustomerManagedStatus.Status is DISABLED (set via UpdateReputationEntityCustomerManagedStatus on the RESOURCE reputation entity for the tenant ARN): HTTP 400, error code MessageRejected, message `Sending disabled for <TENANT_ARN>. For more information, please check the resource configuration and status.` The FIXED text is `Sending disabled for <`, then `>. For more information, please check the resource configuration and status.` — the angle brackets are part of that fixed text. The single VARIABLE part is TENANT_ARN, the tenant's own ARN from the emulator's state (shape arn:aws:ses:<region>:<account-id>:tenant/<tenant-name>/tn-<id>); the region, account id, tenant name and tn- suffix are per-run values that only fill the template.
Emulator: same status and same error code, but the message is emitted with the ARN bare — replay shows ('MessageRejected', 'Sending disabled for arn:aws:ses:<region>:<account>:tenant/<tenant>/tn-<id>. For more information, please check the resource configuration and status.') — i.e. the `<` and `>` delimiters are missing, so the message differs from AWS's wording for this error class.
Why: a client that matches or parses this refusal (to extract the tenant ARN between the delimiters, or to distinguish a tenant-level sending pause from other MessageRejected causes) sees a message AWS never emits; its extraction yields `arn...` with a trailing period glued on, or fails outright, while the same code works against real SES.
Fix: the SendEmail handler's tenant sending-status gate — the message template used when the resolved tenant's customer-managed sending status is DISABLED.
Traces: sesv2.send-email-for-disabled-tenant-rejected-until-reinstated.

Cause 2 of 2: when a tenant is associated with none (or only some) of the resources a send references, the AccessDeniedException the emulator now returns lists the WRONG identity ARN — the From address's own address identity instead of the sending domain identity the From address resolves to — and lists the ARNs in the wrong order. Failing check: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected.
AWS: AccessDeniedException is not among SendEmail's modelled errors (Smithy lists AccountSuspendedException, BadRequestException, LimitExceededException, MailFromDomainNotVerifiedException, MessageRejected, NotFoundException, SendingPausedException, TooManyRequestsException), so this refusal is recorded behavior only: HTTP 400, code AccessDeniedException, message `Tenant not associated with resources [<ARN>, <ARN>, ...].` The FIXED text is `Tenant not associated with resources [` ... `].` and the separator `, `. The VARIABLE part is the list of the referenced resources that are NOT associated with the tenant, in the order the send references them — first the configuration-set ARN (arn:aws:ses:<region>:<account>:configuration-set/<set>) when ConfigurationSetName is given and unassociated, then the identity ARN of the identity the send RESOLVES to. The resolution rule is the requirement: a From address under a verified domain resolves to the DOMAIN identity (arn:aws:ses:<region>:<account>:identity/<domain>), so associating the address identity (identity/<local>@<domain>) does not satisfy the gate and the refusal must still name the domain identity ARN.
Emulator: for a tenant with nothing associated, replay shows ('AccessDeniedException', 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/<local>@<domain>, arn:aws:ses:<region>:<account>:configuration-set/<set>].') where AWS gives 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:configuration-set/<set>, arn:aws:ses:<region>:<account>:identity/<domain>].' — two defects in the variable part: the identity named is the From ADDRESS identity rather than the resolved sending DOMAIN identity, and the identity is emitted before the configuration set instead of after it. Status 400 and the error code match.
Why: a client uses this ARN list to discover exactly which CreateTenantResourceAssociation calls it still has to make. Against the emulator it is told to associate the address identity; doing so makes the emulator accept the send, while real SES keeps refusing because the domain identity is still unassociated — so tenant authorization wiring that passes locally fails in production. Code that compares the message or the ARN list positionally also mismatches on the ordering.
Note: open issue 20261221T003957Z-sesv2-sendemail-with-tenantname-accepts-the-send-although.md describes the earlier state of this check (the send was accepted 200 with no refusal at all) and its replay key is the 'call succeeded' assertion; the emulator now refuses, so that issue does not cover this wording/content divergence, and the replay report does not mark this check as owned by it. If that issue is closed first, this one still has to be closed on the ARN set and order.
Fix: the SendEmail handler's tenant resource gate — resolve the From address to the identity SES uses (the verified domain, not the address identity) before collecting missing ARNs, and emit the missing-ARN list in referenced order (configuration set, then resolved identity).
Traces: sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 — [mismatch] sesv2.send-email-for-disabled-tenant-rejected-until-reinstated
check_sesv2_send_email_for_disabled_tenant_rejected_until_reinstated.py, line 142, in run:
    assert refused == paused, f"SendEmail for the disabled tenant gave {refused!r}"
AssertionError: SendEmail for the disabled tenant gave ('MessageRejected', 'Sending disabled for arn:aws:ses:us-west-2:000000000000:tenant/sim2real-tenant-6a159fd1d919/tn-678a98d050554025ef53e43ab4023f. For more information, please check the resource configuration and status.')
Expected (recorded AWS): HTTP 400, code MessageRejected, message 'Sending disabled for <arn:aws:ses:<region>:<account>:tenant/<tenant>/tn-<id>>. For more information, please check the resource configuration and status.'
Actual (emulator): same status/code, message with the ARN NOT wrapped in '<' '>'.
Fixed text: 'Sending disabled for <' + '>. For more information, please check the resource configuration and status.' Variable part: the tenant ARN from state. The region, account id, tenant name and tn- suffix shown are per-run values, not part of the requirement.

Cause 2 — [mismatch] sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected
check_sesv2_send_email_through_a_tenant_without_its_sending_resources_rejected.py, line 164, in run:
    assert bare == missing(set_arn, domain_arn)
AssertionError: a tenant with nothing assigned must refuse the send naming the configuration set and the sending domain identity, ('AccessDeniedException', 'Tenant not associated with resources [arn:aws:ses:us-west-2:000000000000:configuration-set/sim2real-tnsend-cs-7ed47137964b, arn:aws:ses:us-west-2:000000000000:identity/sim2real-baseline-91d016406050.example.net].'); got ('AccessDeniedException', 'Tenant not associated with resources [arn:aws:ses:us-west-2:000000000000:identity/sim2real-tnsend-89b0dcdcca1c@sim2real-baseline-91d016406050.example.net, arn:aws:ses:us-west-2:000000000000:configuration-set/sim2real-tnsend-cs-7ed47137964b].')
Expected (recorded AWS): HTTP 400 AccessDeniedException 'Tenant not associated with resources [<configuration-set ARN>, <resolved DOMAIN identity ARN>].'
Actual (emulator): HTTP 400 AccessDeniedException listing the From ADDRESS identity ARN first and the configuration-set ARN second.
Fixed text: 'Tenant not associated with resources [' ... '].' with ', ' between entries. Variable part: the unassociated referenced ARNs in referenced order, built from the request (ConfigurationSetName, FromEmailAddress) and the emulator's account/region/association state. The generated set, tenant, address and domain names above are per-run values.

## Steps to Reproduce
Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the two checks in trace_ids.

Cause 1 (sesv2.send-email-for-disabled-tenant-rejected-until-reinstated):
1. With the verified baseline sending domain D and a sender address sender@D, CreateTenant(T) and CreateTenantResourceAssociation(TenantName=T, ResourceArn=arn:aws:ses:<region>:<account>:identity/D). Note the TenantArn returned by CreateTenant.
2. SendEmail(FromEmailAddress=sender@D, Destination={ToAddresses:[success@simulator.amazonses.com]}, Content=<simple>, TenantName=T) -> HTTP 200 with a MessageId.
3. UpdateReputationEntityCustomerManagedStatus(ReputationEntityType=RESOURCE, ReputationEntityReference=<TenantArn>, SendingStatus=DISABLED); poll GetReputationEntity until SendingStatusAggregate == DISABLED.
4. Repeat the step-2 send -> expect HTTP 400 MessageRejected with the message 'Sending disabled for <<TenantArn>>. For more information, please check the resource configuration and status.' (the ARN wrapped in angle brackets). The emulator emits the same status and code but without the angle brackets.
5. The same send WITHOUT TenantName must still succeed, and after SendingStatus=REINSTATED the tenanted send must succeed again with a new MessageId.

Cause 2 (sesv2.send-email-through-a-tenant-without-its-sending-resources-rejected):
1. With the verified baseline domain D, CreateEmailIdentity(sender@D), CreateConfigurationSet(S), CreateTenant(T).
2. SendEmail(FromEmailAddress=sender@D, ConfigurationSetName=S, TenantName=T) -> expect HTTP 400 AccessDeniedException 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:configuration-set/S, arn:aws:ses:<region>:<account>:identity/D].' The emulator instead names identity/sender@D first and the configuration set second.
3. CreateTenantResourceAssociation(T, <configuration-set ARN of S>); repeat the send -> expect 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/D].'
4. CreateTenantResourceAssociation(T, arn:aws:ses:<region>:<account>:identity/sender@D); repeat the send -> expect the SAME refusal naming only identity/D (the address identity does not stand in for the domain).
5. SendEmail(FromEmailAddress=sender@D, TenantName=T) with no ConfigurationSetName -> expect 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/D].'
6. SendEmail without TenantName must succeed throughout with distinct MessageIds.
