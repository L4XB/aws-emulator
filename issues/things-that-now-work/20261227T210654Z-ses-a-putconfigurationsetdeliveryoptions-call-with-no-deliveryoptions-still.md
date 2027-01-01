Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ses.delivery-options-tls-policy-pinned-across-apis
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: ses.delivery-options-tls-policy-pinned-across-apis|run#16|AssertionError|assert "DeliveryOptions" not in after_empty_v2, (
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: 8b91313dbfd69bc16cb25def6fe98220ee75e404

# ses: a PutConfigurationSetDeliveryOptions call with no DeliveryOptions still leaves the configuration set reporting a DeliveryOptions block (now {SharedPoolDeliveryMode: ACCOUNT}) instead of none

> _Note: this issue was identified against the code base at commit `8b91313dbfd69bc16cb25def6fe98220ee75e404`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutConfigurationSetDeliveryOptions

## Description
This issue carries 1 root cause; it must be closed before submitting.

Cause 1 of 1: SESv1 PutConfigurationSetDeliveryOptions called with the optional DeliveryOptions member omitted does not remove the configuration set's delivery-options sub-resource. The put answers 200, but a subsequent read of the set still reports a DeliveryOptions structure. Failing check: ses.delivery-options-tls-policy-pinned-across-apis.

AWS: Smithy (services/service-com-amazonaws-ses-simpleemailservice/smithy-model/com-amazonaws-ses-simpleemailservice.json) models PutConfigurationSetDeliveryOptions input = {ConfigurationSetName (required, ConfigurationSetName), DeliveryOptions (OPTIONAL, ses#DeliveryOptions {TlsPolicy -> enum TlsPolicy [Require, Optional]})}; output is empty; success 200; modeled errors ConfigurationSetDoesNotExistException (awsQueryError code ConfigurationSetDoesNotExist, HTTP 400) and InvalidDeliveryOptionsException (InvalidDeliveryOptions, HTTP 400). DescribeConfigurationSet output declares DeliveryOptions as an OPTIONAL member, and sesv2 GetConfigurationSetResponse likewise declares DeliveryOptions as optional. Neither member is @required and neither model states a default, so the model alone does not settle presence — recorded behavior only: the recording this check replays does a put of DeliveryOptions={TlsPolicy: Require}, then a put that states NO DeliveryOptions at all, and then reads the set through BOTH surfaces; in both recorded 200 bodies the DeliveryOptions member is ABSENT. The omitting put is therefore the documented removal path: afterwards the set carries no delivery options, so neither SESv1 DescribeConfigurationSet(ConfigurationSetAttributeNames=["deliveryOptions"]) nor SESv2 GetConfigurationSet states the member. No status, error code or error message is involved in this cause — every call in it answers 200; the divergence is purely the member set of a successful read after the clearing put. (The valued round-trips in the same check pass: Require reads back as REQUIRE via v2 and Require via v1, Optional as OPTIONAL/Optional, an unknown set is refused ConfigurationSetDoesNotExist with "Configuration set <NAME> does not exist." — fixed text around the one variable part, the ConfigurationSetName from the request in angle brackets — and the identical put succeeds once the set is created.)

Emulator: after put(DeliveryOptions={TlsPolicy: "Require"}) followed by put(ConfigurationSetName only, no DeliveryOptions), sesv2 GetConfigurationSet answers 200 with the DeliveryOptions member STILL PRESENT, now serialized as {"SharedPoolDeliveryMode": "ACCOUNT"}. The check dies on that first read-back assertion, so the SESv1 DescribeConfigurationSet leg of the same clear is not observed in this run and plausibly diverges the same way; the requirement for both reads is identical.

Note on prior filings: the FIXED issue 20261222T044506Z-ses-putconfigurationsetdeliveryoptions-with-no-deliveryoptions-does-not-clear.md describes exactly this cause and carries exactly this check's replay key, but the check still fails against this checkout — the block is no longer the empty object {} it reported then, it is now {SharedPoolDeliveryMode: ACCOUNT}, so the member is still present and the assertion still fails. This is NOT a refusal (every call answers 200), so it is re-filed as the same still-open defect rather than as a new one. Two OPEN issues push the same member in the OPPOSITE direction for a DIFFERENT state — 20261226T070537Z-sesv2-getconfigurationset-omits-the-deliveryoptions-member-for-a.md and cause 1 of 20261227T013552Z-sesv2-successful-read-response-members-diverge-getconfigurationset-omits.md both require the structure PRESENT (with SharedPoolDeliveryMode 'ACCOUNT') on a set CREATED with no delivery-options write. Neither owns this check's replay key and neither covers it: those are the never-written set, this is the set whose stored block an explicit clearing put DELETED. The two readings must be reconciled rather than collapsed — a set that was never given delivery options reports the structure, a set whose sub-resource a clearing put removed reports no member at all.

Why: a client uses the PRESENCE of DeliveryOptions to decide whether a configuration set pins a TLS policy. With a present block containing only SharedPoolDeliveryMode, code that takes the "delivery options configured" branch and then does cfg['DeliveryOptions']['TlsPolicy'] raises a KeyError after a successful clear instead of taking the "no delivery options" branch. Configuration-drift detectors and infrastructure-as-code reconcilers see a managed attribute they can never remove: the clearing put reports 200 while every read still shows the sub-resource present, so the reconciler loops re-issuing the clear forever and never converges. The documented removal path is unobservable through both the v1 and the v2 surface.

Fix: the SESv1 PutConfigurationSetDeliveryOptions handler's write path and the configuration-set state the clear propagates into — an absent DeliveryOptions in the request must leave the set carrying NO delivery-options sub-resource across the account registry, and the shared read projection must then omit the member rather than resolving a default into a block that no longer exists. Because that projection is shared with the never-written-set reading required by the two open sesv2 issues above, the fix belongs in the state's representation of "carries the sub-resource" vs "carries none": the clearing put must land as the latter, and the account-registry publication/reconciliation between the two surfaces must carry that removal through instead of leaving the record's create-time block in place.

Traces: ses.delivery-options-tls-policy-pinned-across-apis. Relevant files: services/service-com-amazonaws-ses-simpleemailservice/src/ops/put_configuration_set_delivery_options.rs lines 191-203 (the write that sets delivery_options to the request's value and then calls crate::state::publish_configuration_set), services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/configuration_sets.rs lines 544-552 (reported_delivery_options, which reports the structure whenever the record holds one and resolves SharedPoolDeliveryMode to SHARED_POOL_DELIVERY_MODE_ACCOUNT), line 448 (ConfigurationSetRecord::new, which gives every created set delivery_options = Some(DeliveryOptions::default())) and lines 561-564 (configured_delivery_options, the published-override view that already distinguishes a block configuring no member), plus services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/get_configuration_set.rs (the DeliveryOptions projection in the response).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 207/221 checks passed (93.7%); 2 mismatched, 12 errored, 0 skipped, 0 unloadable. This is the ONLY failing check not marked ALREADY FILED or OWNED by an open issue.

[mismatch] ses.delivery-options-tls-policy-pinned-across-apis
  File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_ses_delivery_options_tls_policy_pinned_across_apis.py", line 77, in run
    assert "DeliveryOptions" not in after_empty_v2, (
  AssertionError: a put with no DeliveryOptions after Require must clear the block, v2 still has {'SharedPoolDeliveryMode': 'ACCOUNT'}

Expected (AWS / the recording this check replays): after ses.PutConfigurationSetDeliveryOptions(ConfigurationSetName=<name>) with no DeliveryOptions member, sesv2.GetConfigurationSet(ConfigurationSetName=<name>) returns 200 with NO 'DeliveryOptions' key, and ses.DescribeConfigurationSet(ConfigurationSetName=<name>, ConfigurationSetAttributeNames=['deliveryOptions']) returns 200 with NO 'DeliveryOptions' key.

Actual (emulator): sesv2.GetConfigurationSet returns 200 with 'DeliveryOptions': {'SharedPoolDeliveryMode': 'ACCOUNT'} — the member is present. The v1 read is never reached because the v2 assertion fails first.

All assertions BEFORE the clearing put pass, so the divergence is confined to the clearing path and not to the Require/Optional round-trip or to the ConfigurationSetDoesNotExist refusal: ses.PutConfigurationSetDeliveryOptions on an unknown set is correctly refused ConfigurationSetDoesNotExist / "Configuration set <NAME> does not exist.", and the identical put succeeds once the set exists.

Per-run values that are NOT part of the requirement: the generated configuration-set names (sim2real-behav-delopt-<suffix>, sim2real-behav-delopt-missing-<suffix>) and any request ids. The requirement is that for ANY configuration set, a put that omits DeliveryOptions leaves no DeliveryOptions member in either surface's subsequent read.

Comparison with the previous filing of the same check (20261222T044506Z, marked fixed): the reported block changed from {} to {'SharedPoolDeliveryMode': 'ACCOUNT'}, i.e. the fix altered the block's contents but did not remove the member, so the recorded behavior is still not met.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay behavioral check ses.delivery-options-tls-policy-pinned-across-apis.
2. ses.create_configuration_set(ConfigurationSet={'Name': <fresh name>}).
3. ses.put_configuration_set_delivery_options(ConfigurationSetName=<name>, DeliveryOptions={'TlsPolicy': 'Require'}); confirm sesv2.get_configuration_set(ConfigurationSetName=<name>)['DeliveryOptions']['TlsPolicy'] == 'REQUIRE' and ses.describe_configuration_set(ConfigurationSetName=<name>, ConfigurationSetAttributeNames=['deliveryOptions'])['DeliveryOptions']['TlsPolicy'] == 'Require' (these already pass).
4. ses.put_configuration_set_delivery_options(ConfigurationSetName=<name>) — no DeliveryOptions member at all. It answers 200.
5. sesv2.get_configuration_set(ConfigurationSetName=<name>): expect NO 'DeliveryOptions' key in the 200 body; observe 'DeliveryOptions': {'SharedPoolDeliveryMode': 'ACCOUNT'}.
6. ses.describe_configuration_set(ConfigurationSetName=<name>, ConfigurationSetAttributeNames=['deliveryOptions']): expect NO 'DeliveryOptions' key in the 200 body (same requirement; not reached in this run because step 5 fails first).
7. Regression guard for the two open sesv2 issues that require the opposite on a different state: a set created with NO delivery-options write must still report the DeliveryOptions structure with SharedPoolDeliveryMode 'ACCOUNT'; only the explicit clearing put of step 4 removes the member.
