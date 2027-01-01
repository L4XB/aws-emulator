Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-catalog-list-inference-profiles
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-catalog-list-inference-profiles
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 89be7c4fd543bd50bcd7fff277b16584640a0dc1

# bedrock ListInferenceProfiles serves an emulator-authored SYSTEM_DEFINED inference-profile catalog

> _Note: this issue was identified against the code base at commit `89be7c4fd543bd50bcd7fff277b16584640a0dc1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInferenceProfiles

## Description
Cause 1 of 1: ListInferenceProfiles returns a built-in SYSTEM_DEFINED inference-profile catalog that is not the catalog AWS serves — the list differs in membership, in ordering, and in the per-profile fields, at essentially every position of the response array.

AWS: Smithy: ListInferenceProfiles is a read-only GET /inference-profiles returning 200 with InferenceProfileSummaries (member InferenceProfileSummary: inferenceProfileName, inferenceProfileId, inferenceProfileArn, description, createdAt, updatedAt, models[].modelArn, status, type, toolboxArn); typeEquals filters SYSTEM_DEFINED vs APPLICATION. The model does not enumerate which profiles exist, so the catalog itself is recorded behavior only: the recorded AWS response for this region lists the cross-region system-defined profiles in a specific order, e.g. position 2 is inferenceProfileId 'us.meta.llama3-3-70b-instruct-v1:0' / inferenceProfileName 'US Meta Llama 3.3 70B Instruct' with description 'Routes requests to Meta Llama 3.3 70B Instruct in us-east-1, us-east-2 and us-west-2.', type SYSTEM_DEFINED, status ACTIVE and three models[].modelArn entries (the us-east-1, us-east-2 and us-west-2 foundation-model ARNs for that model), and position 3 is 'us.deepseek.r1-v1:0'. Every summary AWS serves is a profile that actually fans out to foundation models the account's regions serve, and each summary's description, createdAt/updatedAt and models[] list describe that profile.

Emulator: the operation answers 200, but with a hand-maintained list of its own. At position 2 it serves 'us.anthropic.claude-3-5-sonnet-20240620-v1:0' ('US Anthropic Claude 3.5 Sonnet') where the recording has the Meta Llama 3.3 70B Instruct profile, and the replay's divergence key reports the same mismatch across all 104 positions of $.inferenceProfileSummaries (indices 0 through 103) — i.e. the entire array is a different set of profiles in a different order, with correspondingly different inferenceProfileId/Arn, inferenceProfileName, description, createdAt/updatedAt and models[] values. No HTTP status or error code diverges; the payload does.

Why: a client that enumerates system-defined inference profiles to pick a cross-region routing target gets profiles that do not exist in AWS and is missing the ones that do. Any code that reads ListInferenceProfiles and then invokes the chosen inferenceProfileId (or resolves it to an ARN, or asserts on a profile's member model ARNs and regions) selects a non-existent profile here and a different one in AWS, so profile discovery, region-fanout assertions and ordering- or pagination-sensitive consumers (maxResults/nextToken paging over this list) all behave differently against the emulator than against AWS.

Fix: belongs in the bedrock control-plane ListInferenceProfiles handler's state — the seeded SYSTEM_DEFINED inference-profile catalog it reads and the order in which it emits it — not in the serializer: the wire shape is already correct, the rows are wrong. The seed needs to be the recorded AWS catalog (membership, order, and each row's id/ARN/name/description/createdAt/updatedAt/models[]/status/type), and it should be derived from the foundation-model catalog rather than hand-written a second time, so the two lists cannot drift apart. Note: the sibling ListFoundationModels catalog divergence is already tracked by the open issue 'ListFoundationModels serves a stale, hand-maintained foundation-model catalog' (20261228T072533Z); this issue is the inference-profile catalog, which no open issue carries (the earlier ListInferenceProfiles catalog issues, e.g. 20261229T041131Z and 20261206T233201Z, are resolved and do not cover this replay).

Traces: bedrock-catalog-list-inference-profiles#task#1 (ListInferenceProfiles, 200 -> 200, mismatch on $.inferenceProfileSummaries[0..103]).

## Evidence
Fixture bedrock-catalog-list-inference-profiles, step task#1, operation ListInferenceProfiles, verdict mismatch, expected_status 200, actual_status 200.

Divergence key: service=bedrock|ListInferenceProfiles|status=200->200|keys=$.inferenceProfileSummaries[0] .. $.inferenceProfileSummaries[103] (all 104 positions).

Representative detail from the replay:
- $.inferenceProfileSummaries[2]: expected {'inferenceProfileId': 'us.meta.llama3-3-70b-instruct-v1:0', 'inferenceProfileName': 'US Meta Llama 3.3 70B Instruct', 'description': 'Routes requests to Meta Llama 3.3 70B Instruct in us-east-1, us-east-2 and us-west-2.', 'createdAt': '2024-12-17T19:17:00Z', 'updatedAt': '2024-12-19T18:32:20.723095033Z', 'status': 'ACTIVE', 'type': 'SYSTEM_DEFINED', 'toolboxArn': None, 'models': [<us-east-1>, <us-east-2>, <us-west-2> foundation-model ARNs for meta.llama3-3-70b-instruct-v1:0]}; got {'inferenceProfileId': 'us.anthropic.claude-3-5-sonnet-20240620-v1:0', 'inferenceProfileName': 'US Anthropic Claude 3.5 Sonnet', 'description': 'Routes requests to Anthropic Claude 3.5 Sonnet in us-east-1, us-east-2 and us-west-2.', 'createdAt': '2024-08-26T00:00:00Z', 'updatedAt': '2024-08-26T00:00:00Z', ...}.
- $.inferenceProfileSummaries[3]: expected inferenceProfileId 'us.deepseek.r1-v1:0' (createdAt '2025-02-25T00:00:00Z', description 'Routes requests to DeepSeek-R1 in us-east-1, us-east-2 and us-west-2.'); the emulator serves a different profile at that position.

The ARN account id, host and region values above are environment-specific and are not themselves the requirement; the requirement is the set of profiles, their order, and each profile's id/name/description/lifecycle timestamps/member model ARNs as recorded.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture bedrock-catalog-list-inference-profiles.
2. At step task#1 the client issues GET /inference-profiles (bedrock ListInferenceProfiles) with no typeEquals filter.
3. Compare the 200 response's $.inferenceProfileSummaries against the recorded AWS response: the emulator's array differs at every index 0..103 — position 2 is 'us.anthropic.claude-3-5-sonnet-20240620-v1:0' instead of 'us.meta.llama3-3-70b-instruct-v1:0', position 3 is not 'us.deepseek.r1-v1:0', and the rest of the membership/order and the per-row description, createdAt/updatedAt and models[] values differ.
4. Equivalently: `aws bedrock list-inference-profiles --type SYSTEM_DEFINED` against the emulator returns a profile set that is not AWS's.
