Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sesv2.send-email-for-tenant-rejected-until-each-referenced-resource-is-associated sesv2.send-email-for-disabled-tenant-rejected-until-reinstated sesv2.send-bulk-email-for-tenant-rejected-until-its-stored-template-is-associated sesv2.send-bulk-email-headers-naming-ses-set-fields-rejected sesv2.send-bulk-email-malformed-replacement-data-entry-rejected-beside-sent-entry sesv2.send-bulk-email-through-paused-configuration-set-entry-reports-sending-paused
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2.send-email-for-tenant-rejected-until-each-referenced-resource-is-associated|_refused#21|AssertionError|raise AssertionError(f"the send was expected to be refused, but it returned {answer!r}")
Issue-Key: sesv2.send-email-for-disabled-tenant-rejected-until-reinstated|_until#24|AssertionError|raise AssertionError(f"{what} never held; last read {value!r}")
Issue-Key: sesv2.send-bulk-email-for-tenant-rejected-until-its-stored-template-is-associated|run#23|AssertionError|assert got == denied, f"SendBulkEmail with the unassociated template gave {got!r}"
Issue-Key: sesv2.send-bulk-email-headers-naming-ses-set-fields-rejected|_refusal#5|AssertionError|raise AssertionError(f"the bulk send was accepted although it should be refused: {answer!r}")
Issue-Key: sesv2.send-bulk-email-malformed-replacement-data-entry-rejected-beside-sent-entry|run#12|AssertionError|assert (refused["Status"], refused.get("Error")) == (
Issue-Key: sesv2|SendBulkEmail|SendingPausedException
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: e33768e7f8137b1a53394767b796b5d654444831

# sesv2 send path: tenant resource/status gating is never enforced, reserved headers are accepted, and SendBulkEmail reports a paused set and a render failure wrongly (4 causes)

> _Note: this issue was identified against the code base at commit `e33768e7f8137b1a53394767b796b5d654444831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendEmail

## Description
This issue bundles 4 net-new causes; all four must be closed before submitting.

Cause 1 of 4: a send naming a tenant is accepted even though the resources it references are not associated with that tenant, and even when the tenant's sending is disabled.
AWS: Smithy SendEmail/SendBulkEmail take TenantName (@length min 1); CreateTenant returns a TenantArn and CreateTenantResourceAssociation binds a resource ARN to the tenant. Recorded behavior: a send that names a tenant and references a resource (the sending identity, a configuration set or a stored template) that is NOT associated with it is refused HTTP 400 AccessDeniedException with the message 'Tenant not associated with resources [<resource ARN>].' - fixed text 'Tenant not associated with resources [' ... '].' with the unassociated resource's ARN from the request/state; the same send is accepted once the association exists, and is refused again with the identical message after the association is deleted. A send through a tenant whose sending has been disabled is refused HTTP 400 MessageRejected 'Sending disabled for <tenant ARN>. For more information, please check the resource configuration and status.' - fixed text around the tenant ARN - and is accepted again once the tenant is reinstated. The same request WITHOUT TenantName is accepted throughout.
Emulator: every one of these sends answers HTTP 200 and mints a MessageId (SendBulkEmail returns an entry with Status SUCCESS), with no refusal at any point; ListTenantResources is consistent, so the association state exists but the send path never consults it.
Why: tenant isolation is the whole point of the feature - the emulator lets a caller send through a tenant that was never granted the identity, configuration set or template, and through a tenant whose sending is switched off, so a client cannot test or trust its multi-tenant authorization model.
Fix: the SendEmail and SendBulkEmail handlers' tenant gate - resolve TenantName, verify every referenced resource ARN (identity, configuration set, template) is associated with it, and check the tenant's sending status, before accepting the message.
Traces: sesv2.send-email-for-tenant-rejected-until-each-referenced-resource-is-associated, sesv2.send-email-for-disabled-tenant-rejected-until-reinstated, sesv2.send-bulk-email-for-tenant-rejected-until-its-stored-template-is-associated.

Cause 2 of 4: SendBulkEmail accepts message headers that name fields SES sets itself.
AWS: recorded behavior - a bulk send whose template default headers or per-entry replacement headers name an SES-set field (From, To, Reply-To, Date, Content-Type, ...) is refused HTTP 400 BadRequestException 'Header <NAME> is not supported', where 'Header <' and '> is not supported' are fixed text and NAME is the offending header as supplied; the match is case-insensitive (a 'content-type' header is refused as 'Header <content-type> is not supported'), the refusal names the FIRST such header in request order, it applies to per-entry replacement headers as well, and an otherwise identical request carrying only custom (X-) header names sends every entry.
Emulator: the bulk send is accepted - HTTP 200 with BulkEmailEntryResults [{Status: SUCCESS, MessageId: ...}] - for every reserved header name.
Why: a client building headers gets no error and then has its production request refused by AWS; the emulator also lets callers override envelope fields SES owns.
Fix: the SendBulkEmail handler's header validation (shared with SendEmail), applied case-insensitively to both the default content headers and each entry's replacement headers, before any entry is accepted.
Traces: sesv2.send-bulk-email-headers-naming-ses-set-fields-rejected.

Cause 3 of 4: a SendBulkEmail entry whose replacement template data is malformed carries the wrong Error text.
AWS: Smithy BulkEmailEntryResult {Status -> BulkEmailStatus, Error -> ErrorMessage, MessageId}; BulkEmailStatus includes INVALID_PARAMETER. Recorded behavior: an entry whose ReplacementTemplateData is not valid JSON occupies its own result slot with Status INVALID_PARAMETER, Error 'The template data is invalid' (fixed text, no request value) and no MessageId, while the sibling entry in the same request is sent.
Emulator: the slot carries Status INVALID_PARAMETER (correct) but Error 'Template rendering data is invalid' - emulator wording.
Why: the per-entry Error string is how a bulk caller classifies which entries to fix; text AWS never emits breaks that classification.
Fix: the SendBulkEmail handler's per-entry template-rendering failure message.
Traces: sesv2.send-bulk-email-malformed-replacement-data-entry-rejected-beside-sent-entry.

Cause 4 of 4: SendBulkEmail through a configuration set with sending disabled faults the whole request instead of refusing the entry.
AWS: SendBulkEmail models SendingPausedException(400), and BulkEmailStatus includes CONFIGURATION_SET_SENDING_PAUSED. Recorded behavior: after PutConfigurationSetSendingOptions(SendingEnabled=false), SendBulkEmail through that set answers HTTP 200 whose single entry is {Status: 'CONFIGURATION_SET_SENDING_PAUSED', Error: 'Sending is paused for configuration set <NAME>'} with NO MessageId - fixed text 'Sending is paused for configuration set ' plus the set name from the request - while a sibling set still delivers, and the set delivers again once sending is re-enabled.
Emulator: the whole call is refused HTTP 400 SendingPausedException with the message 'Sending is paused for configuration set <NAME>' - the right sentence raised at the wrong level, so no BulkEmailEntryResults come back at all.
Why: a bulk caller that batches across configuration sets loses every entry's result (including entries that would have been accepted) and has to treat a per-entry condition as a whole-request failure, which is the opposite of SendBulkEmail's contract.
Fix: the SendBulkEmail handler's sending-pause check - evaluate it per entry and report CONFIGURATION_SET_SENDING_PAUSED in that entry's BulkEmailEntryResult instead of raising SendingPausedException for the request.
Traces: sesv2.send-bulk-email-through-paused-configuration-set-entry-reports-sending-paused.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

Cause 1 - sesv2.send-email-for-tenant-rejected-until-each-referenced-resource-is-associated: AssertionError: the send was expected to be refused, but it returned {'HTTPStatusCode': 200, ..., 'MessageId': '010001a2833edd21-...'}; expected ('AccessDeniedException', 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:identity/<domain>].'). sesv2.send-email-for-disabled-tenant-rejected-until-reinstated: AssertionError: the disabled tenant refused never held; last read {'HTTPStatusCode': 200, ..., 'MessageId': ...}; expected ('MessageRejected', 'Sending disabled for <tenant ARN>. For more information, please check the resource configuration and status.'). sesv2.send-bulk-email-for-tenant-rejected-until-its-stored-template-is-associated: AssertionError: SendBulkEmail with the unassociated template gave {'HTTPStatusCode': 200, 'BulkEmailEntryResults': [{'Status': 'SUCCESS', 'MessageId': ...}]}; expected ('AccessDeniedException', 'Tenant not associated with resources [arn:aws:ses:<region>:<account>:template/<template>].').

Cause 2 - sesv2.send-bulk-email-headers-naming-ses-set-fields-rejected: AssertionError: the bulk send was accepted although it should be refused: {'HTTPStatusCode': 200, 'BulkEmailEntryResults': [{'Status': 'SUCCESS', 'MessageId': ...}]}; expected ('BadRequestException', 'Header <From> is not supported') and, for the case-insensitive and per-entry probes, 'Header <content-type> is not supported', 'Header <Reply-To> is not supported' (first-named wins) and 'Header <To> is not supported'.

Cause 3 - sesv2.send-bulk-email-malformed-replacement-data-entry-rejected-beside-sent-entry: AssertionError: the second entry's slot must hold its refusal, got {'Status': 'INVALID_PARAMETER', 'Error': 'Template rendering data is invalid'}; expected {'Status': 'INVALID_PARAMETER', 'Error': 'The template data is invalid'} with no MessageId.

Cause 4 - sesv2.send-bulk-email-through-paused-configuration-set-entry-reports-sending-paused: botocore.errorfactory.SendingPausedException: An error occurred (SendingPausedException) when calling the SendBulkEmail operation: Sending is paused for configuration set <NAME>; expected HTTP 200 with BulkEmailEntryResults [{'Status': 'CONFIGURATION_SET_SENDING_PAUSED', 'Error': 'Sending is paused for configuration set <NAME>'}] and no MessageId.

(ARNs, tenant/set/template names and message ids above are per-run values; only the fixed sentence text and the member/status names are the requirement.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1; re-replay the check ids in trace_ids.
2. Cause 1: CreateTenant, then SendEmail(TenantName=T) naming an identity/configuration set that is not associated with T -> expect 400 AccessDeniedException 'Tenant not associated with resources [<arn>].'; CreateTenantResourceAssociation and retry -> accepted; DeleteTenantResourceAssociation and retry -> refused again. Disable the tenant's sending and SendEmail through it -> expect 400 MessageRejected 'Sending disabled for <tenant arn>. For more information, please check the resource configuration and status.'; reinstate -> accepted. Repeat the unassociated-template case through SendBulkEmail.
3. Cause 2: SendBulkEmail whose DefaultContent template headers include {'Name': 'From'} -> expect 400 BadRequestException 'Header <From> is not supported'; repeat with 'content-type' (case-insensitive), with Reply-To listed before Date (refusal names Reply-To) and with a per-entry replacement header 'To'; a request using only X- headers must send every entry.
4. Cause 3: SendBulkEmail with two entries, the second carrying ReplacementTemplateData that is not valid JSON -> expect the second slot {Status: INVALID_PARAMETER, Error: 'The template data is invalid'} and no MessageId, with the first entry SUCCESS.
5. Cause 4: PutConfigurationSetSendingOptions(SendingEnabled=false) on a set, then SendBulkEmail through it -> expect HTTP 200 with the entry Status CONFIGURATION_SET_SENDING_PAUSED and Error 'Sending is paused for configuration set <name>', not a 400 SendingPausedException; a sibling set must still deliver and the set must deliver again once re-enabled.
