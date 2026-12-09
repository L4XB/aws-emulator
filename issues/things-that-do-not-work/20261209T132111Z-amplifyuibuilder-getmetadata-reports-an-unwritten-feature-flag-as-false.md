Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-metadata-flag-overwrite
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-metadata-flag-overwrite
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|GetMetadata|2xx->2xx|$.features.autoGenerateForms
Issue-Key: amplifyuibuilder|GetMetadata|2xx->2xx|$.features.isGraphQLEnabled
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# GetMetadata reports an unwritten feature flag as false where the recorded wire reports true

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetadata

## Description
This bundle carries TWO causes with one root cause: the value GetMetadata reports for a UI-builder feature flag that no PutMetadataFlag has written in this app environment. Both must be closed before this issue is submitted.

Cause 1 of 2 - the starting value of the feature flags is wrong.
AWS: recorded behavior only - FeaturesMap is modelled as an open String -> String map naming no feature (smithy_query query=shape shape=FeaturesMap) and GetMetadataResponse$features is @required, so the model publishes no default. The recording shows GetMetadata answering 200 with autoGenerateForms = "true" and isGraphQLEnabled = "true" for an app environment in which nothing has written either flag.
Emulator: reports "false" for both. crate::state::METADATA_FEATURE_DEFAULT (src/state.rs:179) is the literal "false", documented there as "the emulator's OWN starting value", and crate::state::metadata_features (src/state.rs:980-998) substitutes it for every feature of the catalogue nothing has written.
Why: Amplify Studio and the Amplify CLI read these flags to decide whether to autogenerate forms and whether the GraphQL data source is available; a client reading "false" takes the opposite branch from the one it takes against AWS and silently skips form generation.
Fix: the metadata default in crate::state (METADATA_FEATURE_DEFAULT, and per-feature starting values if the flags do not share one) read by GetMetadata's projection.
Traces: amplifyuibuilder-metadata-flag-overwrite#task#2.

Cause 2 of 2 - isGraphQLEnabled still reports false on every later read of the overwrite sequence.
AWS: recorded behavior only - after the fixture's PutMetadataFlag writes, each GetMetadata 200 reports isGraphQLEnabled = "true", including the read after the flag is overwritten and the final read.
Emulator: reports "false" at all three reads.
Why: a client that sets or inspects a feature flag and then re-reads the metadata never observes the value AWS reports, so flag-driven behavior never turns on.
Fix: same component as cause 1 if these reads are of a flag nothing wrote (the default is then the whole story). Hypothesis: if a PutMetadataFlag in this sequence did address isGraphQLEnabled, then the write/read pair crate::state::set_metadata_flag / metadata_features (src/state.rs:980-1011) is not reporting the written value and that store path is the second thing to fix; the handler chain PutMetadataFlag -> set_metadata_flag -> GetMetadata -> metadata_features is where to check.
Traces: amplifyuibuilder-metadata-flag-overwrite#task#4 (also #task#6 and #task#8).

## Evidence
Replay of trace set simparity-wire-aws-v1, verdict mismatch, status matched 200 -> 200:

- GetMetadata, amplifyuibuilder-metadata-flag-overwrite#task#2: "$.features.autoGenerateForms: value_mismatch (expected 'true', got 'false')" and "$.features.isGraphQLEnabled: value_mismatch (expected 'true', got 'false')".
- GetMetadata, amplifyuibuilder-metadata-flag-overwrite#task#4 (3 steps affected: task#4, task#6, task#8): "$.features.isGraphQLEnabled: value_mismatch (expected 'true', got 'false')".

Code evidence: src/state.rs:172-179 - "What `GetMetadata` reports for a feature no `PutMetadataFlag` has set ... This is the emulator's OWN starting value - AWS publishes no default for these flags" / `pub const METADATA_FEATURE_DEFAULT: &str = "false";`. src/state.rs:155-170 METADATA_FEATURES is the five-flag catalogue reported on every call. src/ops/get_metadata.rs:177-181 reports exactly that map.

## Steps to Reproduce
1. GET /app/{appId}/environment/{environmentName}/metadata for an app environment on which no PutMetadataFlag has run -> emulator returns features with autoGenerateForms "false" and isGraphQLEnabled "false"; the recording returns "true" for both.
2. PUT .../metadata/features/<flag> with {"newValue":"true"}, then GET .../metadata again -> emulator still reports isGraphQLEnabled "false".
Replay fixture amplifyuibuilder-metadata-flag-overwrite.
