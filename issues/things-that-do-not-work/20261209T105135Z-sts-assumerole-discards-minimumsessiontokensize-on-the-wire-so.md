Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-minimum-session-token-size-range
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-minimum-session-token-size-range
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|2xx->2xx|$.AssumeRoleResponse.AssumeRoleResult.SessionTokenSize
Issue-Related: 20261029T191504Z-sts-vended-credentials-and-policy-size-members-diverge.md
Issue-Commit: 1d27b396dfbec6c00488fd294aeff77f0ac8dba7

# sts AssumeRole discards MinimumSessionTokenSize on the wire, so SessionTokenSize, SessionTokenUtilization and PackedPolicySize describe a token that was never issued

> _Note: this issue was identified against the code base at commit `1d27b396dfbec6c00488fd294aeff77f0ac8dba7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 1: an AssumeRole request that asks for a session-token floor is answered 200 with the three token-sizing output members computed from the emulator's own unpadded token, not from a token honouring the request.
AWS: Smithy: sts#AssumeRole input member `MinimumSessionTokenSize` (minimumSessionTokenSizeType, @range min 0 max 4096); output members `SessionTokenSize` (sessionTokenSizeType, @range min 0), `SessionTokenUtilization` (sessionTokenUtilizationType, @range min 0) and `PackedPolicySize` (nonNegativeIntegerType, @deprecated since 2026-06-17, "Replaced by SessionTokenUtilization"). Recorded behavior: the issued session token is PADDED so SessionTokenSize equals the requested floor exactly, SessionTokenUtilization is that size as a whole-number percentage of the 4096-byte maximum (floor 4096 -> 100), and PackedPolicySize reports the packed session-policy/tag payload as a percentage of the allowance rather than a constant. The relation is the requirement; the specific numbers in any one recording are not.
Emulator: HTTP 200, but the response reports the unpadded token and a constant policy size: for a request at the 4096 floor it answers SessionTokenSize far below the floor, SessionTokenUtilization the matching small percentage, and PackedPolicySize 1 where the recording's packed payload is a much larger percentage. The Credentials.AccessKeyId in the same response also carries the emulator's 'EMULATOR' prefix instead of an STS temporary-credential key id — that part is already filed as 20261029T191504Z-sts-vended-credentials-and-policy-size-members-diverge and 20261122T123340Z-sts-2-net-new-causes-getsessiontoken-and-getfederationtoken, and is not what this issue asks to be fixed.
Why: MinimumSessionTokenSize exists so a client can reserve session-token room before it adds session policies and tags, and so proxies, header limits and downstream buffers can be sized from the largest token the client will present. A client that sizes itself from this response under-provisions and fails later against real AWS, and SessionTokenUtilization — the member that replaced PackedPolicySize for exactly this capacity signal — describes a credential the service never minted. PackedPolicySize pinned at 1 likewise hides the packed-policy headroom that drives PackedPolicyTooLarge.
Fix: the sts AssumeRole handler's credential-minting step plus its response serializer — pad the session token to MinimumSessionTokenSize and derive all three output members from the token and packed payload actually issued.
Traces: sts-assume-role-minimum-session-token-size-range#task#2.

Relation to open issues: the open BEHAVIORAL issue 20261127T121249Z-iam-sts-sts-ignores-minimumsessiontokensize-on-assumerole-and-getsessiontoken-the reports the same root cause from the behavioral suite (AssumeRole and GetSessionToken), but it carries no wire replay key, so this corpus step is not covered by it and would stay unexercised by a fix validated only against that issue. A fixer closing both should re-replay the fixture step named above. The sibling cluster sts-assume-role-minimum-session-token-size-range#task#4 is owned by the vended-credentials issue and is excluded here.

## Evidence
Replay of simparity-wire-aws-v1, fixture sts-assume-role-minimum-session-token-size-range step task#2, AssumeRole, expected status 200 / actual 200:
  $.AssumeRoleResponse.AssumeRoleResult.PackedPolicySize: value_mismatch (expected '100', got '1')
  $.AssumeRoleResponse.AssumeRoleResult.SessionTokenSize: value_mismatch (expected '4096', got '712')
  $.AssumeRoleResponse.AssumeRoleResult.SessionTokenUtilization: value_mismatch (expected '100', got '17')
  $.AssumeRoleResponse.AssumeRoleResult.Credentials.AccessKeyId: value_mismatch (expected '<shaped-not-asserted>', got 'EMULATORASESUNRAI2XC')

712 is the emulator's unpadded token length in this run and 'EMULATORASESUNRAI2XC' is one generated key id: neither is a requirement. The requirements are SessionTokenSize == the requested MinimumSessionTokenSize, SessionTokenUtilization == round(SessionTokenSize / 4096 * 100), and PackedPolicySize derived from the packed session policy/tags rather than fixed.

## Steps to Reproduce
Replay simparity-wire-aws-v1 fixture sts-assume-role-minimum-session-token-size-range, step task#2, or reproduce by hand: sigv4-sign a POST to the sts endpoint with Action=AssumeRole&Version=2011-06-15, a valid RoleArn and RoleSessionName, and MinimumSessionTokenSize=4096. Expect SessionTokenSize=4096 and SessionTokenUtilization=100 in AssumeRoleResult, with Credentials.SessionToken actually 4096 bytes long; observe SessionTokenSize=712, SessionTokenUtilization=17 and PackedPolicySize=1. Repeat with MinimumSessionTokenSize=2048 and expect (2048, 50).
