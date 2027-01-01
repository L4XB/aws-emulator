Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-notify-code-configuration-channels-and-tags
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-notify-code-configuration-channels-and-tags endusermessaging-notify-code-configuration-validation-and-idempotency endusermessaging-notify-code-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationArn
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationId
Issue-Finder-Service: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Trace-Services: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# endusermessaging CreateNotifyCodeConfiguration mints an identifier whose recorded shape does not match

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
CreateNotifyCodeConfiguration answers 200 with a well-formed body, but the system-generated identifier it mints does not have the shape the recorded AWS response has, so the shape assertion on `$.notifyCodeConfiguration.notifyCodeConfigurationId` (and, where it is asserted, on the `notifyCodeConfigurationArn` that embeds that same identifier) fails on every create step in the corpus. Both causes below are the same fault in the identifier minting used by this resource; they are separated because the replay reports them as two clusters over two different fixtures and a fixer must re-replay both.

Cause 1 of 2: the minted id AND the ARN built from it both diverge.
  AWS: recorded behavior only. Smithy says nothing about the identifier's form: NotifyCodeConfigurationId is a plain string with @length(1..64) and pattern ^[A-Za-z0-9_-]+$, documented as "The unique identifier of a notify code configuration. This is the bare ID, not an ARN. Treat identifiers as opaque values and don't assume a length or format"; NotifyCodeConfiguration.notifyCodeConfigurationArn targets AmazonResourceName with @length(20..256) and pattern ^arn:[A-Za-z0-9_:/-]+$. The model therefore pins no format, and the requirement here is the one the RECORDING carries: the create response's identifier has a particular shape, which the fixture asserts by shape rather than by literal value (the recorded literal is not asserted, so the expected side prints as '<shaped-not-asserted>'), and the resource field of the returned ARN is that same identifier. The operation returns HTTP 200 on both sides, so the status and the error channel are not at issue — only the value's shape is.
  Emulator: the replay reports, for this step, `$.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-1652aa2f3fdd1abf3')` and `$.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-1652aa2f3fdd1abf3')`. The emulator mints the identifier as the literal resource prefix `ncc`, a hyphen, and a body of exactly 17 characters drawn uniformly from the lowercase hexadecimal digits only, and then builds the ARN as `<partition-arn-prefix>:notify-code-configuration/<that id>`. The specific id and ARN quoted above are one run's random values and are not themselves the requirement; what diverges is the FORM (prefix, body length and body character class) that every run produces, which is why every create step in the corpus diverges on the same two keys. The ARN key diverges only as a consequence: its resource field carries the same wrongly-shaped identifier, and the rest of the ARN (partition, the `end-user-messaging` namespace from the model's aws.api#service arnNamespace, region and account fields) is per-environment and not a requirement.
  Why: a client that round-trips the identifier is fine, but anything that validates or parses the value AWS returns is not: a caller that checks the id against the form this API actually issues, stores it in a typed/constrained column, or derives the ARN's resource field from it sees a value real AWS would never return, and a recorded-response comparison in a client's own test suite fails against the emulator while passing against AWS. It also makes the emulator's ARNs non-interchangeable with recorded ones for this resource.
  Fix: the identifier minting for this resource in the service's state component (the shared minted-id helper and the notify-code-configuration id minter it is called from), plus the ARN builder that embeds the result — not the operation handler, which already reports whatever the state hands it through the single resource view. Make the minted form match the form the recording shows for this resource rather than reusing the brand-profile body width and a hexadecimal-only alphabet.
  Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1 (representative) and endusermessaging-notify-code-configuration-validation-and-idempotency#task#2 (same cluster). Code: services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs lines 86-117 (MINTED_ID_DIGITS, MINTED_ID_BODY_LENGTH aliased to BRAND_PROFILE_ID_BODY_LENGTH = 17, minted_id), lines 289-305 (mint_notify_code_configuration_id), line 611 (notify_code_configuration_arn); services/service-com-amazonaws-endusermessaging-endusermessaging/src/state/notify_code_configuration_ids.rs line 19 (NOTIFY_CODE_CONFIGURATION_ID_PREFIX); services/service-com-amazonaws-endusermessaging-endusermessaging/src/ops/create_notify_code_configuration.rs lines 251-273.

Cause 2 of 2: the same minted id diverges on the lifecycle fixture's create, where only the id is asserted.
  AWS: recorded behavior only, exactly as in Cause 1 — the create response carries an identifier of the form this API issues, asserted by shape (expected side prints '<shaped-not-asserted>'), with HTTP 200.
  Emulator: `$.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-596ce54a80c6e6af1')` — the same `ncc-` + 17 lowercase-hex form, a second random draw of it. This cluster diverges on the id key alone because this fixture does not assert the ARN, so it is reported separately from Cause 1 even though the minting is the same.
  Why: same as Cause 1 — every notify code configuration this emulator creates is reported, and later listed and fetched, under an identifier of a shape AWS does not issue, so the identifier is wrong for the resource's whole lifetime, not just at create time.
  Fix: the same state-level identifier minting; once the minted form is corrected this cluster and Cause 1 both clear, but both fixtures must be re-replayed because they assert different key sets.
  Traces: endusermessaging-notify-code-configuration-lifecycle#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up=true, 113 steps, 108 passed, score 95.6%) reports 2 divergence clusters, both service=endusermessaging, operation=CreateNotifyCodeConfiguration, verdict=mismatch, expected_status=200 / actual_status=200, neither with a stub_path and neither owned_by an open issue.

Cluster 1 — divergence_key service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationArn,$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-channels-and-tags step task#1 (affected_count=2; also endusermessaging-notify-code-configuration-validation-and-idempotency#task#2)
  detail:
    $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-1652aa2f3fdd1abf3')
    $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-1652aa2f3fdd1abf3')

Cluster 2 — divergence_key service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationId
  fixture endusermessaging-notify-code-configuration-lifecycle step task#1 (affected_count=1)
  detail:
    $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-596ce54a80c6e6af1')

Expected (recording): an identifier whose shape the fixture asserts for this resource, with the returned ARN's resource field carrying that same identifier.
Actual (emulator): `ncc` + '-' + 17 characters drawn uniformly from [0-9a-f], produced by the shared minted_id helper with MINTED_ID_BODY_LENGTH aliased to BRAND_PROFILE_ID_BODY_LENGTH (17) and MINTED_ID_DIGITS = "0123456789abcdef" (services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs:86-117, :289-305), then embedded verbatim in the ARN by notify_code_configuration_arn (state.rs:611). The two quoted ids/ARNs are single-run random values; the divergence is the form, which is identical on every create.

Not at issue: the HTTP status (200 on both sides), the error channel, and the per-environment parts of the ARN (partition, region, account). No other endusermessaging step in the corpus diverges, so the identifier is accepted by the subsequent Get/Update/Delete/Send steps once minted — the defect is the shape of the value the create reports, not the state keyed by it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Observe fixture endusermessaging-notify-code-configuration-channels-and-tags, step task#1: CreateNotifyCodeConfiguration with channel parameters and tags returns HTTP 200, and the replay flags $.notifyCodeConfiguration.notifyCodeConfigurationId and $.notifyCodeConfiguration.notifyCodeConfigurationArn as value_mismatch against the fixture's shape assertion (got e.g. 'ncc-1652aa2f3fdd1abf3' and 'arn:aws:end-user-messaging:<region>:<account>:notify-code-configuration/ncc-1652aa2f3fdd1abf3').
3. Observe the same id mismatch at endusermessaging-notify-code-configuration-validation-and-idempotency step task#2 (the idempotent repeat reports the same stored, wrongly-shaped id) and at endusermessaging-notify-code-configuration-lifecycle step task#1 (id only; that fixture does not assert the ARN).
4. Equivalently, call CreateNotifyCodeConfiguration directly any number of times: every response's notifyCodeConfiguration.notifyCodeConfigurationId is 'ncc-' followed by 17 lowercase hexadecimal characters, which is the form under test — the random body differs per call, the form does not.
5. Re-replay all three fixture steps after changing the minting; a fix that only corrects one fixture leaves the other cluster diverging.
