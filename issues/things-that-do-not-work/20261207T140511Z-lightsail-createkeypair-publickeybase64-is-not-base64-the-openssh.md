Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-catalog-and-operations-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-catalog-and-operations-lifecycle
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|CreateKeyPair|2xx->2xx|$.publicKeyBase64
Issue-Commit: e29a8c979749a722b7fcdadd1b4df378c65709d5

# Lightsail CreateKeyPair publicKeyBase64 is not base64: the OpenSSH line label is published inside the value

> _Note: this issue was identified against the code base at commit `e29a8c979749a722b7fcdadd1b4df378c65709d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateKeyPair

## Description
CreateKeyPair answers 200 and mints a real RSA key pair, but the value it publishes in `publicKeyBase64` is not a base64 value at all: it is the key's whole OpenSSH public-key LINE, i.e. the literal key-type token `ssh-rsa`, a space, and only then the base64 body. The replayed step's recorded AWS value is per-run key material, so the corpus asserts its SHAPE rather than its literal text, and the emulator's value fails that shape assertion. This bundle has 1 cause and it must be closed.

Cause 1 of 1: `publicKeyBase64` carries a non-base64 `<algorithm> <body>` line instead of the base64-encoded public key.
  AWS: 200 with `publicKeyBase64` holding a base64-encoded value. Smithy: CreateKeyPair -> CreateKeyPairResult.publicKeyBase64 -> com.amazonaws.lightsail#Base64 (a plain string shape, no @pattern/@length), documented verbatim as "A base64-encoded public key of the <code>ssh-rsa</code> type" — the member name and that sentence both make base64 the encoding of the value and `ssh-rsa` the TYPE of the key the base64 carries, not a text label inside the value. The sibling `privateKeyBase64` -> SensitiveBase64 is documented the same way ("A base64-encoded RSA private key"). The concrete bytes are key material that differ per call, so the recording does not assert the literal value; it asserts the value's shape, and that shape admits base64 only. Hypothesis: the shape assertion fails specifically on the `ssh-rsa` token and the space separator, because neither is in the base64 alphabet — a space cannot appear in any base64 value.
  Emulator: 200, `$.publicKeyBase64` = `ssh-rsa AAAAB3NzaC1yc2EAAAADAQAB...` — the key-type token, a single space, then the base64 of the key's RFC 4253 blob. Replay reports `$.publicKeyBase64: value_mismatch (expected '<shaped-not-asserted>', got 'ssh-rsa AAAAB3NzaC1yc2E...')`, i.e. the only divergence on the step is this member's encoding; the status, the surrounding `keyPair` projection and `operation` all match. The emulator does this deliberately: the state module builds the value as `format!("{SSH_RSA_ALGORITHM} {body}")` and documents the inlined label as intentional, and the handler reports that string verbatim as the output member.
  Why: a client that treats the member as its name and its model documentation state it is — base64-decoding `publicKeyBase64` to recover the ssh-rsa public key blob, or storing the decoded key — gets a decode failure or garbage, because the value is not base64. Conversely a client that pastes the value where AWS's base64 is expected now injects an extra algorithm token. The key material itself is correct, so the failure is silent until the decode step, which is the worst form: the call looks successful.
  Fix: the public-key rendering in the lightsail service crate's state module — `ssh_rsa_public_key` and the `MintedKeyPairMaterial::public_key` member it fills (the module already owns the body-only rendering used where the algorithm is reported separately), which CreateKeyPair's handler passes straight into the output member. Publishing the base64 body alone is the same change the sibling member that reports a public half (`DownloadDefaultKeyPair`) needs, and the import-side fingerprint reader already accepts the body-only form, so the mint/import round-trip survives it.
  Traces: lightsail-catalog-and-operations-lifecycle#setup#1.

Note: open issue 20261206T075049Z-lightsail-published-catalog-diverges-from-aws-getblueprints-and.md covers the GetBlueprints/GetBundles catalog divergences in this same corpus and does NOT cover this key-material encoding; open issue 20261127T163509Z-lightsail-response-payloads-diverge-from-aws-snapshot-availability.md covers snapshot/static-IP payloads and does not cover it either.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout: 1 net-new divergence cluster, verdict=mismatch, service=lightsail, operation=CreateKeyPair, expected status 200 / actual status 200 (the body diverges, not the status), stub_path empty and owned_by empty.

Divergence key: `service=lightsail|CreateKeyPair|status=200->200|keys=$.publicKeyBase64`
Fixture/step: lightsail-catalog-and-operations-lifecycle#setup#1 (affected_count 1).
Detail, verbatim: `$.publicKeyBase64: value_mismatch (expected '<shaped-not-asserted>', got 'ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQDrJtopoMmgJwdo04coygrBvBbY70QezkHpHO/id7vOFTuuoSfb60Yhc7R3CPN39F0h43VUQc6Wa2QPAKg5LaJIbmIwglnZeGbhum5ffXEjpK4XB/xD4aJkq781QjbknPhICuyCbDTYJoi+ZzEpvyLX+SoMImrUJQCZQcmcQCHQJys/zjCgle+brBBh00NcM7QlMxcrq5erv7arLXLL6A/Jc+DlLaq3gjmJpgufWM9TOU1p4VNX8iGWf0H5QlwhJTDcM0miUEcFf2F79ecnCQmR4/H4YRkn7DJqDr5xRx7aRlEN8gDMfyY99EefQRjw3mHE1859Ky83ZBha3pDlW7LR')`

Expected vs actual, as requirements rather than as one run's values:
- Expected: a base64 value (base64 alphabet only — no space, no `ssh-rsa` token). The recorded value is per-run RSA key material, so it is shape-asserted (`<shaped-not-asserted>`), never literal: the modulus bytes above are one run's key and are NOT part of the requirement.
- Actual: `<algorithm> <base64-body>` — the fixed text `ssh-rsa` plus a single space is the invariant, emulator-added part of the value; everything after the space is that run's key.

Model check (services/service-com-amazonaws-lightsail-lightsail-20161128/smithy-model/com-amazonaws-lightsail-lightsail-20161128.json):
- smithy_query(query="operation", operation="CreateKeyPair"): output {keyPair -> KeyPair, publicKeyBase64 -> Base64, privateKeyBase64 -> SensitiveBase64 (sensitive), operation -> Operation}; http POST /ls/api/2016-11-28/CreateKeyPair, success 200 (RPC protocol, bindings inert).
- smithy_query(query="doc", shape="CreateKeyPairResult", member="publicKeyBase64"): "<p>A base64-encoded public key of the <code>ssh-rsa</code> type.</p>".
- smithy_query(query="shape", shape="Base64"): com.amazonaws.lightsail#Base64, type string, no pattern/length constraint — so the model constrains the encoding only through that sentence, and nothing in it licenses an in-value algorithm label.

Code (emulator side):
- services/service-com-amazonaws-lightsail-lightsail-20161128/src/state/key_pairs.rs lines 360-376: `ssh_rsa_public_key` builds the value as `format!("{SSH_RSA_ALGORITHM} {}", openssh_key_body(&openssh)?)` with `SSH_RSA_ALGORITHM = "ssh-rsa"` (line 222); lines 71-94 document the inlined key-type token as intentional ("the key-type token is part of the value"), and lines 87-90 note the body-only rendering already exists for the member that reports an algorithm separately.
- services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/create_key_pair.rs lines 211-231 and 282-287: the minted material is reported verbatim — `public_key_base64: Some(minted.public_key)`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture lightsail-catalog-and-operations-lifecycle step setup#1 — CreateKeyPair with a fresh `keyPairName` matching the modelled ResourceName pattern `^\w[\w\-]*\w$`.
3. Read `$.publicKeyBase64` from the 200 response. It currently begins with the literal text `ssh-rsa ` (token plus one space) before the base64 body.
4. Base64-decode `$.publicKeyBase64` as the member's name and documentation require. The decode fails today because the space and the `ssh-rsa` token are outside the base64 alphabet; it must succeed and yield the key's ssh-rsa public-key blob.
5. Confirm nothing else on the step regressed: the status stays 200 and `keyPair` (name/arn/supportCode/createdAt/location/resourceType/tags/fingerprint) and `operation` still match the recording.
6. Re-run the step and check that the assertion holds for a second, different minted key — the requirement is the value's encoding, not any one run's key bytes.
