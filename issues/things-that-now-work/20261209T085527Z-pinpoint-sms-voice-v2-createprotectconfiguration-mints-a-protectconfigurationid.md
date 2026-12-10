Issue-Severity: HIGH
Issue-Commit: 0d02d1c2cdf633b6ee5741c448a9885279123feb

# pinpoint-sms-voice-v2: CreateProtectConfiguration mints a ProtectConfigurationId of the form 'protect-configuration-<32-digit counter>' instead of the service's 'protect-<32 lowercase hex>'

> _Note: this issue was identified against the code base at commit `0d02d1c2cdf633b6ee5741c448a9885279123feb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProtectConfiguration

## Description
One net-new root cause, grounded in the single pinpoint-sms-voice-v2 check that is neither blocked by an unimplemented scaffold stub nor OWNED by an open issue.

Cause 1 of 1: the identifier CreateProtectConfiguration mints for a new protect configuration has the wrong shape — the emulator prefixes it with the full resource-type word and fills the body with a zero-padded decimal counter, where End User Messaging SMS and Voice mints a short type prefix followed by 32 lowercase hex characters. Failing check: pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected.

AWS: Smithy (com.amazonaws.pinpointsmsvoicev2) CreateProtectConfiguration output member ProtectConfigurationId is required, @length min 1 max 64, @pattern ^[A-Za-z0-9_-]+$, and ProtectConfigurationArn is required, @length min 1 max 256, @pattern ^arn:\S+$. The model's pattern is permissive, so the concrete form is recorded behavior only: the recording shows the service's protect-configuration identifier is the literal prefix 'protect-' followed by exactly 32 lowercase hexadecimal characters (the check asserts ^protect-[0-9a-f]{32}$ on both the first create and a later fresh-token create), and the ARN is 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<that id>'. Note the asymmetry that the recording fixes: the ARN resource segment is the long word 'protect-configuration', the identifier's own prefix is the short 'protect-'. The sibling identifiers this same model/service mints follow the same hex-suffix rule and are asserted by the sibling deploy checks: 'attachment-<32 hex>' for a registration attachment and 'registration-<32 hex>' for a registration. The 32 characters are random hex per creation, never a sequence number — that is the shape requirement; no single recorded id value is part of it.

Emulator: the first create answers ProtectConfigurationId 'protect-configuration-00000000000000000000000000000001' — the wrong prefix ('protect-configuration-' instead of 'protect-'), and a body that is not hex-random but a 32-character zero-padded monotonic counter. The check fails on its first assertion (line 64, 'ProtectConfigurationId has an unexpected shape'), so every leg behind it — the ARN shape assertion, the identical-ClientToken replay returning the first configuration unchanged, the ConflictException 'Token used for different request' refusal when the same token is sent with different Tags, the 'refused create created nothing / left the first configuration's tags untouched' invariants, and the fresh-token create — was never exercised and may carry further defects.

Why: a client that parses or validates protect-configuration identifiers (regex checks, IAM policy resource patterns, ARN construction and the reverse id-from-ARN split, log correlation, CDK/CFN wiring, any code that assumes the id is disjoint from the ARN's resource-type segment) is handed a value AWS never issues: the longer prefix overflows id-length budgets and double-prefixes when an ARN is reassembled, and the sequential counter makes ids guessable and collidable across runs — two separately-seeded emulator states mint the same id for different configurations. The same counter shape also makes the identifier contain the account number as a substring on an emulator serving an all-zero account; open issue 20261127T072956Z-cloudformation-pinpoint-sms-voice-v2-2-net-new.md names that account-redaction collision for the echoed id and does NOT cover this one — that issue is filed against cloudformation__pinpoint-sms-voice-v2 and faults only the degenerate account value, never claiming the minted prefix or the counter body is wrong.

Fix: the protect-configuration id allocator in the pinpoint-sms-voice-v2 state component, and CreateProtectConfiguration's handler where it composes the id and the derived ProtectConfigurationArn — mint 'protect-' + 32 random lowercase hex characters, and keep the ARN's resource segment the long 'protect-configuration' word so the two remain distinct. The same allocator rule applies to the sibling attachment-/registration- ids this service mints.

Traces: pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected.

## Evidence
Check pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected, line 64:
  assert _PROTECT_ID.match(first_id), f"ProtectConfigurationId has an unexpected shape: {first_id!r}"
  AssertionError: ProtectConfigurationId has an unexpected shape: 'protect-configuration-00000000000000000000000000000001'
where _PROTECT_ID = re.compile(r"^protect-[0-9a-f]{32}$") and first_id = sms.create_protect_configuration(ClientToken=<token>, DeletionProtectionEnabled=False, Tags=[{'sim2real':...},{'run':...}])['ProtectConfigurationId'].

Expected (AWS): the minted ProtectConfigurationId is 'protect-' followed by 32 lowercase hex characters drawn fresh per creation, and ProtectConfigurationArn is 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<that id>'.
Actual (emulator): the id is 'protect-configuration-' followed by a 32-character zero-padded decimal counter. The prefix and the body shape are both wrong; the counter value itself is per-run and is not the requirement.

Smithy grounding: CreateProtectConfiguration output ProtectConfigurationId {required, length 1..64, pattern ^[A-Za-z0-9_-]+$}, ProtectConfigurationArn {required, length 1..256, pattern ^arn:\S+$}. Both emulator and AWS satisfy the modelled pattern, so the divergence is in the concrete form the recording fixes.

Not reached by the check and therefore unverified after this is fixed: the ARN assertion (line 67), the identical-token replay equality over ProtectConfigurationId/Arn/CreatedTimestamp/AccountDefault/DeletionProtectionEnabled, the ConflictException with Message exactly 'Token used for different request' for the token reused with different Tags, and the fresh-token create.

## Steps to Reproduce
1. Call CreateProtectConfiguration with ClientToken=<a fresh unique token>, DeletionProtectionEnabled=false and Tags=[{Key: sim2real, Value: <check>}, {Key: run, Value: <marker>}].
2. Read ProtectConfigurationId from the 200 response and match it against ^protect-[0-9a-f]{32}$: against AWS it matches; the emulator returns 'protect-configuration-' plus a 32-character zero-padded counter and does not match.
3. Read ProtectConfigurationArn and compare with 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<the id>' — note that on AWS the id's own prefix ('protect-') differs from the ARN resource segment ('protect-configuration').
4. Call CreateProtectConfiguration twice more with a second fresh token: the two ids differ and neither is a successor of the other in a decimal sequence on AWS, while the emulator's increment by one.
5. With the shape fixed, re-run the rest of the check: replay the FIRST token with identical parameters (must return the first configuration byte-identically), then send that token with Tags plus {Key: variant, Value: second} (must be refused ConflictException / 'Token used for different request', must create nothing, and must not add the tag to the first configuration), then create with a fresh token and confirm DescribeProtectConfigurations+ListTagsForResource reports exactly the two ids of this run.
