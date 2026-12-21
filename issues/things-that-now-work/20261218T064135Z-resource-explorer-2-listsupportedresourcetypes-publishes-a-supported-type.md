Issue-Source: trace-sweep-divergence
Issue-Trace: resource-explorer-2-catalog-list-supported-resource-types
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-explorer-2-catalog-list-supported-resource-types
Issue-Shape-Id: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Key: resource-explorer-2|ListSupportedResourceTypes|2xx->2xx|$.ResourceTypes[*]
Issue-Finder-Service: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Trace-Services: com.amazonaws.resourceexplorer2#ResourceExplorer
Issue-Commit: 03a14caf089625438c479778d29708b7c887f611

# resource-explorer-2: ListSupportedResourceTypes publishes a supported-type catalogue whose membership and identifier form diverge from AWS

> _Note: this issue was identified against the code base at commit `03a14caf089625438c479778d29708b7c887f611`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSupportedResourceTypes

## Description
Cause 1 of 1 (fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1): the static supported-type catalogue the emulator serves from ListSupportedResourceTypes is not the set AWS publishes. It carries identifiers AWS's answer does not, omits identifiers AWS's answer does, spells some nested identifiers in a non-ARN-path form, and drops a CFNResourceTypes value AWS publishes. Because the list is positional and both sides are sorted ascending by ResourceType, the surplus rows shift everything after them, so from roughly $.ResourceTypes[74] onward the element at nearly every position differs (the replay reports ~400 differing positions out of a ~742-element array).

AWS: recorded behavior only for the catalogue's CONTENTS. Smithy (services/service-com-amazonaws-resourceexplorer2-resourceexplorer): ListSupportedResourceTypes is POST /ListSupportedResourceTypes, HTTP 200, output ResourceTypes: ResourceTypeList of SupportedResourceType{ResourceType, Service, CFNResourceTypes}, paginated by NextToken/MaxResults (@range 1..1000); errors AccessDeniedException(403), ValidationException(400), ThrottlingException(429), InternalServerException(500). The model does not enumerate the supported types, so the recorded response is the requirement. The recording shows: (a) a nested type is published under its WHOLE ARN path, so AWS publishes `cassandra:keyspace/table` (CFNResourceTypes ["AWS::Cassandra::Table"]) and `cassandra:keyspace/table/stream` (CFNResourceTypes ["AWS::Cassandra::Stream"]); (b) AWS publishes `chime:media-insights-pipeline-configuration` WITH CFNResourceTypes ["AWS::Chime::MediaInsightsPipelineConfiguration"], plus `chime:media-pipeline-kinesis-video-stream-pool` ["AWS::Chime::MediaPipelineKinesisVideoStreamPool"], `chime:sma` ["AWS::Chime::SipMediaApplication"], `chime:vc` ["AWS::Chime::VoiceConnector"] and `cleanrooms-ml:training-dataset` ["AWS::CleanRoomsML::TrainingDataset"]; (c) AWS's answer reaches the `cassandra:` block at index 74, i.e. it publishes markedly fewer rows in the access-analyzer..budgets range than the emulator does.

Emulator: status 200 (matching) but a different array. At $.ResourceTypes[74] it serves {"Service":"batch","ResourceType":"batch:scheduling-policy","CFNResourceTypes":["AWS::Batch::SchedulingPolicy"]} where the recording has {"Service":"cassandra","ResourceType":"cassandra:keyspace/table","CFNResourceTypes":["AWS::Cassandra::Table"]}; at [75] bcm-data-exports:export vs cassandra:keyspace/table/stream; at [81]..[85] bedrock:flow, bedrock:flow/alias, bedrock:guardrail, bedrock:knowledge-base, bedrock:prompt vs chime:media-insights-pipeline-configuration, chime:media-pipeline-kinesis-video-stream-pool, chime:sma, chime:vc, cleanrooms-ml:training-dataset. Concretely the emulator's catalogue (1) spells the Cassandra table type `cassandra:table` instead of `cassandra:keyspace/table` and has no `cassandra:keyspace/table/stream` row at all, (2) publishes `chime:media-insights-pipeline-configuration` with an EMPTY cfn list, so the member is omitted instead of carrying AWS::Chime::MediaInsightsPipelineConfiguration, (3) has no `chime:media-pipeline-kinesis-video-stream-pool`, `chime:sma`, `chime:vc` or `cleanrooms-ml:training-dataset` row (it jumps straight from chime:media-insights-pipeline-configuration to cleanrooms:collaboration), and (4) carries about sixteen extra rows ahead of the cassandra block relative to the recording, which is what pushes every later index out of alignment.

Why: ListSupportedResourceTypes is the authority a client uses to decide which ResourceType values a Search/index filter may name and which CloudFormation type a Resource Explorer type maps to. A client that validates a filter against this answer rejects `cassandra:keyspace/table`, `chime:sma`, `chime:vc` and `cleanrooms-ml:training-dataset` as unsupported although AWS supports them, and accepts identifiers AWS never publishes. A client that maps a Resource Explorer type to CloudFormation gets no CloudFormation type for chime:media-insights-pipeline-configuration. Anything that paginates and diffs the catalogue positionally, or binary-searches it on the documented ascending ResourceType order, lands on the wrong row from index 74 onward.

Fix: the service's static catalogue data, not the handler — the row table must be reconciled with the recorded answer in both directions (drop rows the answer does not carry, add the rows it does, spell every nested identifier as its whole ARN path `<service>:<parent>/<child>`, and attach every CloudFormation identifier the answer registers for a row), keeping the ascending-ResourceType invariant the handler pages over.

Traces: resource-explorer-2-catalog-list-supported-resource-types#task#1.

## Evidence
Fixture resource-explorer-2-catalog-list-supported-resource-types, step task#1, operation ListSupportedResourceTypes, verdict mismatch.

Expected status 200, actual status 200 — the divergence is entirely in the body.

Replay detail (representative positions):
  $.ResourceTypes[74]: expected {'CFNResourceTypes': ['AWS::Cassandra::Table'], 'ResourceType': 'cassandra:keyspace/table', 'Service': 'cassandra'}
                       got      {'Service': 'batch', 'ResourceType': 'batch:scheduling-policy', 'CFNResourceTypes': ['AWS::Batch::SchedulingPolicy']}
  $.ResourceTypes[75]: expected {'CFNResourceTypes': ['AWS::Cassandra::Stream'], 'ResourceType': 'cassandra:keyspace/table/stream', 'Service': 'cassandra'}
                       got      {'Service': 'bcm-data-exports', 'ResourceType': 'bcm-data-exports:export', 'CFNResourceTypes': ['AWS::BCMDataExports::Export']}
  $.ResourceTypes[81]: expected {'CFNResourceTypes': ['AWS::Chime::MediaInsightsPipelineConfiguration'], 'ResourceType': 'chime:media-insights-pipeline-configuration', 'Service': 'chime'}
                       got      {'Service': 'bedrock', 'ResourceType': 'bedrock:flow', 'CFNResourceTypes': ['AWS::Bedrock::Flow']}
  $.ResourceTypes[82]: expected chime:media-pipeline-kinesis-video-stream-pool ['AWS::Chime::MediaPipelineKinesisVideoStreamPool'] / got bedrock:flow/alias
  $.ResourceTypes[83]: expected chime:sma ['AWS::Chime::SipMediaApplication'] / got bedrock:guardrail
  $.ResourceTypes[84]: expected chime:vc ['AWS::Chime::VoiceConnector'] / got bedrock:knowledge-base
  $.ResourceTypes[85]: expected cleanrooms-ml:training-dataset ['AWS::CleanRoomsML::TrainingDataset'] / got bedrock:prompt

The divergence key lists roughly 400 differing $.ResourceTypes[n] positions spanning n=27..741, i.e. the arrays diverge from index 74 to the end of the page.

Corroborating emulator source (citations only):
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/ops/list_supported_resource_types.rs:4-6 — the op pages crate::state::supported_types::CATALOGUE ascending by ResourceType.
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:337-341 — rows are cassandra:keyspace, cassandra:table, cassandra:type; there is no cassandra:keyspace/table and no cassandra:keyspace/table/stream.
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:349-352 — chime:media-insights-pipeline-configuration carries an empty cfn list and is followed directly by cleanrooms:collaboration, so chime:media-pipeline-kinesis-video-stream-pool, chime:sma, chime:vc and cleanrooms-ml:training-dataset have no row.
  services/service-com-amazonaws-resourceexplorer2-resourceexplorer/src/state/supported_types.rs:305-336 — the 16 rows between batch:scheduling-policy and cassandra:keyspace that account for the positional drift.

No existing open issue covers this; the only other open resource-explorer-2 issue (20261209T124555Z-cloudformation-resource-explorer-2-resource-explorer-getindex-answers-resourcenotfoundexception-after-a-cloudformation.md) is about GetIndex after a CloudFormation-created index and does not touch the supported-type catalogue.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture `resource-explorer-2-catalog-list-supported-resource-types`, step `task#1`: POST /ListSupportedResourceTypes to the resource-explorer-2 endpoint with the fixture's recorded body (no MaxResults / NextToken overrides).
3. The response is HTTP 200. Compare the returned `ResourceTypes` array element-by-element against the recorded one.
4. Observe element 74 is {"Service":"batch","ResourceType":"batch:scheduling-policy",...} instead of the recorded {"Service":"cassandra","ResourceType":"cassandra:keyspace/table","CFNResourceTypes":["AWS::Cassandra::Table"]}, and that every position from 74 to the end of the page likewise differs (~400 positions across n=27..741).
5. Equivalently, filter the returned array for ResourceType values `cassandra:keyspace/table`, `cassandra:keyspace/table/stream`, `chime:media-pipeline-kinesis-video-stream-pool`, `chime:sma`, `chime:vc` and `cleanrooms-ml:training-dataset`: all six are absent although the recorded answer carries them, while `cassandra:table` — which the recorded answer does not carry — is present.
6. Also check the `chime:media-insights-pipeline-configuration` row: the emulator omits `CFNResourceTypes` entirely where the recorded answer publishes ["AWS::Chime::MediaInsightsPipelineConfiguration"].
