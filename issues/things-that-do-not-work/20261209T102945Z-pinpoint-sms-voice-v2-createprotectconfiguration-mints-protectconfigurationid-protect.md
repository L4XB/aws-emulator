Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected
Issue-Shape-Id: com.amazonaws.pinpointsmsvoicev2#PinpointSMSVoiceV2
Issue-Key: pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected|run#9|AssertionError|assert _PROTECT_ID.match(first_id), f"ProtectConfigurationId has an unexpected shape: {first_id!r}"
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# pinpoint-sms-voice-v2: CreateProtectConfiguration mints ProtectConfigurationId 'protect-configuration-<32-digit counter>' instead of the service's 'protect-<32 lowercase hex>' (1 cause)

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProtectConfiguration

## Description
One net-new root cause, grounded in the only pinpoint-sms-voice-v2 failing check in this replay that is neither blocked by an unimplemented scaffold stub (CreatePool, PutKeyword, PutOptedOutNumber, CreateNotifyConfiguration, PutProtectConfigurationRuleSetNumberOverride — all ALREADY FILED) nor OWNED by an open issue.

NOTE ON OVERLAP: open issue 20261209T085527Z-pinpoint-sms-voice-v2-createprotectconfiguration-mints-a-protectconfigurationid.md describes this same class of defect, but it carries no Issue-Key/Issue-Trace-Ids header, so the replay harness does not report this check as OWNED by it and a fixer re-replaying is not pointed at it. This issue restates the cause with the failing check id bound to it; if the two are triaged together, close them together.

Cause 1 of 1: the identifier CreateProtectConfiguration mints for a new protect configuration has the wrong shape — the emulator uses the full resource-type word as the prefix and fills the body with a zero-padded decimal counter, where End User Messaging SMS and Voice mints a short type prefix followed by 32 lowercase hexadecimal characters drawn fresh per creation.
AWS: Smithy (com.amazonaws.pinpointsmsvoicev2) CreateProtectConfiguration output member ProtectConfigurationId is required, @length min 1 max 64, @pattern ^[A-Za-z0-9_-]+$; ProtectConfigurationArn is required, @length min 1 max 256, @pattern ^arn:\S+$. The modelled pattern is permissive, so the concrete form is recorded behavior only: the recording fixes the identifier as the literal prefix 'protect-' followed by exactly 32 lowercase hex characters (the check asserts ^protect-[0-9a-f]{32}$ on both the first create and a later fresh-token create), and the ARN as 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<that id>'. Note the asymmetry the recording fixes: the ARN's resource segment is the long word 'protect-configuration' while the identifier's own prefix is the short 'protect-'. The 32 characters are random hex per creation, never a sequence number — that is the shape requirement; no single recorded id value is part of it. The sibling ids this same service mints follow the same rule and are asserted by the sibling deploy checks: 'attachment-<32 hex>' for a registration attachment and 'registration-<32 hex>' for a registration.
Emulator: the first create answers ProtectConfigurationId 'protect-configuration-00000000000000000000000000000001' — the wrong prefix ('protect-configuration-' rather than 'protect-') and a body that is a 32-character zero-padded monotonic counter rather than random hex. The call itself succeeds with 200; only the minted value diverges. The check fails on its first assertion, so every leg behind it was never exercised and may carry further defects: the ARN shape assertion, the identical-ClientToken replay returning the first configuration unchanged across ProtectConfigurationId/Arn/CreatedTimestamp/AccountDefault/DeletionProtectionEnabled, the ConflictException with Message exactly 'Token used for different request' when the same token is sent with different Tags, the 'refused create created nothing and did not add the tag to the first configuration' invariants, and the fresh-token create.
Why: a client that parses or validates protect-configuration identifiers — regex checks, IAM policy resource patterns, ARN construction and the reverse id-from-ARN split, log correlation, CDK/CloudFormation wiring, any code that assumes the id is disjoint from the ARN's resource-type segment — is handed a value AWS never issues: the longer prefix overflows id-length budgets and double-prefixes when an ARN is reassembled, and the sequential counter makes ids guessable and collidable across runs, so two separately-seeded emulator states mint the same id for different configurations.
Fix: the protect-configuration id allocator in the pinpoint-sms-voice-v2 state component, and CreateProtectConfiguration's handler where it composes the id and the derived ProtectConfigurationArn — mint 'protect-' + 32 random lowercase hex characters while keeping the ARN's resource segment the long 'protect-configuration' word. The same allocator rule applies to the sibling attachment-/registration- ids.
Traces: pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected.

## Evidence
Cause 1 — check pinpoint-sms-voice-v2.protect-configuration-client-token-reused-with-other-parameters-rejected, line 64:
  assert _PROTECT_ID.match(first_id), f"ProtectConfigurationId has an unexpected shape: {first_id!r}"
  AssertionError: ProtectConfigurationId has an unexpected shape: 'protect-configuration-00000000000000000000000000000001'
where _PROTECT_ID = re.compile(r"^protect-[0-9a-f]{32}$") and first_id = sms.create_protect_configuration(ClientToken=<fresh token>, DeletionProtectionEnabled=False, Tags=[{'Key':'sim2real',...},{'Key':'run',...}])['ProtectConfigurationId'].

Expected (AWS): ProtectConfigurationId = 'protect-' + 32 lowercase hex characters drawn fresh per creation; ProtectConfigurationArn = 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<that id>'.
Actual (emulator): 'protect-configuration-' + a 32-character zero-padded decimal counter. The prefix and the body shape are both wrong; the counter value itself is a per-run value and is not the requirement.

Smithy grounding: CreateProtectConfiguration output ProtectConfigurationId {required, length 1..64, pattern ^[A-Za-z0-9_-]+$}, ProtectConfigurationArn {required, length 1..256, pattern ^arn:\S+$}. Both the emulator's value and AWS's satisfy the modelled pattern, so the divergence is in the concrete form the recording fixes.

Not reached by the check and therefore unverified until this is fixed: the ARN assertion, the identical-token replay equality, the ConflictException / 'Token used for different request' refusal, the no-side-effect invariants of the refused create, and the fresh-token create.

## Steps to Reproduce
1. Call CreateProtectConfiguration with ClientToken=<a fresh unique token>, DeletionProtectionEnabled=false and Tags=[{Key: sim2real, Value: <check>}, {Key: run, Value: <marker>}].
2. Read ProtectConfigurationId from the 200 response and match it against ^protect-[0-9a-f]{32}$: against AWS it matches; the emulator returns 'protect-configuration-' plus a 32-character zero-padded counter and does not match.
3. Read ProtectConfigurationArn and compare with 'arn:aws:sms-voice:<region>:<account>:protect-configuration/<the id>' — on AWS the id's own prefix ('protect-') differs from the ARN's resource segment ('protect-configuration').
4. Create two more configurations with fresh tokens: on AWS the ids are unrelated random hex; on the emulator each is the previous counter plus one.
5. With the shape fixed, re-run the rest of the check: replay the FIRST token with identical parameters (must return the first configuration unchanged), then send that token with Tags plus {Key: variant, Value: second} (must be refused ConflictException / 'Token used for different request', must create nothing, and must not add the tag to the first configuration), then create with a fresh token and confirm DescribeProtectConfigurations + ListTagsForResource reports exactly the two ids of this run.
