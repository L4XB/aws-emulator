Issue-Source: trace-sweep-divergence
Issue-Trace: api-key-credential-provider-create-length-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: api-key-credential-provider-create-length-edges api-key-credential-provider-name-charset-edge api-key-credential-provider-update-validation
Issue-Shape-Id: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Key: bedrock-agentcore-control|CreateApiKeyCredentialProvider|2xx->2xx|$.apiKeySecretArn.secretArn
Issue-Finder-Service: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Trace-Services: com.amazonaws.bedrockagentcorecontrol#AmazonBedrockAgentCoreControl
Issue-Commit: e9369f2c49f9d268e208d6a1fac1957ace52a75c

# CreateApiKeyCredentialProvider mints apiKeySecretArn without the per-provider discriminator segment

> _Note: this issue was identified against the code base at commit `e9369f2c49f9d268e208d6a1fac1957ace52a75c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiKeyCredentialProvider

## Description
Cause 1 of 1: the Secrets Manager ARN the emulator returns in CreateApiKeyCredentialProvider's `apiKeySecretArn.secretArn` is one path segment short of the ARN AWS mints, because the emulator appends only Secrets Manager's random 6-character suffix to the credential-provider name and never inserts the per-provider discriminator AWS puts between them.

AWS: Smithy (com.amazonaws.bedrockagentcorecontrol): CreateApiKeyCredentialProvider -> CreateApiKeyCredentialProviderResponse.apiKeySecretArn targets the structure `Secret`, whose member `secretArn` is @required with pattern `^arn:(aws|aws-us-gov):secretsmanager:[A-Za-z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$`; the input member `name` targets `CredentialProviderName` (@length 1..128, pattern `^[a-zA-Z0-9\\-_]+$`). HTTP 201 on success. The model does not state the secret's naming layout, so for the layout this is recorded behavior only: the recording shows AWS creating the backing secret at `bedrock-agentcore-identity!default/apikey/<name>-<discriminator>-<smSuffix>`, i.e. the request's `name` verbatim, then a hyphen and an 8-character lowercase-hex discriminator minted by AgentCore per credential provider, then a hyphen and the 6-character random suffix Secrets Manager itself appends. Three hyphen-separated parts follow `apikey/`. Both the discriminator and the Secrets Manager suffix are per-run values; their PRESENCE and ordering are the requirement, their literal characters are not.

Emulator: the replayed step returns HTTP 201 (status matches) but `$.apiKeySecretArn.secretArn` ends `.../apikey/<name>-<6charSuffix>` — the name followed directly by a single 6-character suffix, with the 8-hex discriminator segment absent. In the replayed step the recorded ARN ended `...bb61f47-7841a18e-by77aY` (name tail `...bb61f47`, discriminator `7841a18e`, Secrets Manager suffix `by77aY`) while the emulator produced `...bb61f47-RLHN1w` — same account, region, token-vault prefix and provider name, one fewer hyphen-separated segment. The same shortfall shows on the read path: GetApiKeyCredentialProvider echoes the same truncated layout (recorded `...a411b97-594c139c-ZkNWgC` vs emulator `...a411b97-C5ippn`), so it is the ARN construction and not one response's serializer.

Why: a client that stores or re-derives the backing secret from this ARN gets a secret id AWS would never issue. Callers that strip Secrets Manager's trailing 6-character suffix to recover the secret NAME (the documented way to turn a secret ARN into a name) recover `<name>` from the emulator but `<name>-<discriminator>` from AWS, so any subsequent secretsmanager GetSecretValue/DescribeSecret built from the emulator's ARN addresses a different secret, and code that asserts the provider name is NOT the whole final path segment (because AWS always inserts a discriminator) breaks only against the emulator. It also makes two providers created with the same name indistinguishable at the secret layer, which the discriminator exists to prevent.

Fix: the API-key credential-provider handler's secret-ARN construction in the bedrock-agentcore-control identity component — where the backing secret's name is composed from the request's `name` before the Secrets Manager suffix is appended. It must emit `<name>-<8 lowercase hex chars>-<6-char suffix>`, generating and persisting the discriminator with the provider so the create response, GetApiKeyCredentialProvider and ListApiKeyCredentialProviders all report the same ARN. Do not hardcode the recorded discriminator or suffix: both are generated per provider.

Traces: api-key-credential-provider-create-length-edges#task#2 (representative), api-key-credential-provider-name-charset-edge#task#2, api-key-credential-provider-update-validation#setup#1 — all three are the same cluster (divergence_key `service=bedrock-agentcore-control|CreateApiKeyCredentialProvider|status=201->201|keys=$.apiKeySecretArn.secretArn`). The related read-path cluster on GetApiKeyCredentialProvider (bedrock-agentcore-control-api-key-provider-delete-name-length-edge#task#3, bedrock-agentcore-control-api-key-provider-get-name-length-edge#task#3) is reported as owned by the open issue 20261216T194527Z-bedrock-agentcore-control-control-plane-errors-name-the-wrong-resource-and.md and is named here only as corroborating evidence, not re-filed.

## Evidence
Replay cluster (verdict=mismatch, expected_status=201, actual_status=201), fixture api-key-credential-provider-create-length-edges step task#2:

  $.apiKeySecretArn.secretArn: value_mismatch
    expected 'arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/sim2real-probe-akcp-nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn7df3a0ab58b6f9cb211f591fddfff17ad8aa196ee080255adea912ca0bb61f47-7841a18e-by77aY'
    got      'arn:aws:secretsmanager:us-west-2:000000000000:secret:bedrock-agentcore-identity!default/apikey/sim2real-probe-akcp-nnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnn7df3a0ab58b6f9cb211f591fddfff17ad8aa196ee080255adea912ca0bb61f47-RLHN1w'

Everything up to and including the provider name matches; AWS then has TWO more hyphen-separated segments (8-hex discriminator + 6-char Secrets Manager suffix) where the emulator has ONE (6-char suffix only).

Corroboration from the GetApiKeyCredentialProvider cluster (already owned by an open issue, listed for shape only):
    expected '...a926a411b97-594c139c-ZkNWgC'  got '...a926a411b97-C5ippn'

Requirement vs per-run value: the segment COUNT and layout `<name>-<8 lowercase hex>-<6 char>` is the requirement; '7841a18e'/'by77aY'/'594c139c'/'ZkNWgC' are per-run generated values and the account id, region and host are environment values — none of those literals are part of it.

Model citation: Smithy Secret.secretArn — @required, pattern ^arn:(aws|aws-us-gov):secretsmanager:[A-Za-z0-9-]{1,64}:[0-9]{12}:secret:[a-zA-Z0-9-_/+=.@!]+$ ; CredentialProviderName — @length 1..128, pattern ^[a-zA-Z0-9\\-_]+$ ; CreateApiKeyCredentialProvider http code 201.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture api-key-credential-provider-create-length-edges, step task#2: POST /identities/CreateApiKeyCredentialProvider with a valid `name` (1..128 chars matching ^[a-zA-Z0-9\\-_]+$) and an `apiKey`.
3. Read `$.apiKeySecretArn.secretArn` from the 201 response and split the path after `apikey/` on '-'.
4. Observed: the provider name is followed by exactly one 6-character suffix. Expected (per the recording): the provider name, then an 8-character lowercase-hex discriminator, then the 6-character Secrets Manager suffix.
5. Same check on fixtures api-key-credential-provider-name-charset-edge#task#2 and api-key-credential-provider-update-validation#setup#1 reproduces it; GetApiKeyCredentialProvider on the created provider echoes the same short ARN.
