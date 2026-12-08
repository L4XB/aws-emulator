Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: b0ff2bf7b7c45a7e4c4526955b0df581489ab492

# StartEdgeConfigurationUpdate stores EdgeConfig verbatim, so DeletionConfig's two documented defaults (DeleteAfterUpload true, EdgeRetentionInHours 720) are never materialised

_Filed: 2026-12-08T00:54:54Z_
_Operation: StartEdgeConfigurationUpdate | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b0ff2bf7b7c45a7e4c4526955b0df581489ab492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has an explicit, stated rule for a configuration member whose model documentation names the value the service applies when the caller provides none: the value is materialised into the stored structure so the read reports it. The rule is implemented for `ImageGenerationConfiguration.FormatConfig` (`crate::state::stored_image_generation_configuration`), and `UpdateImageGenerationConfiguration` says it is the rule for the whole configuration surface ("as every other documented default on this service's configuration surface is"). The crate's own test states the same RULE and enumerates the members it covers.

`StartEdgeConfigurationUpdate` skips that normalisation entirely: it stores `config: input.edge_config` as submitted, and `DescribeEdgeConfiguration` / `ListEdgeAgentConfigurations` report `edge.config.clone()`. So a submission whose `DeletionConfig` names only `LocalSizeConfig` is read back with `DeleteAfterUpload` absent, although the member's documentation says the default value is `true`, and with `EdgeRetentionInHours` absent, although the member's documentation says the default retention time is 720 hours. Both members are optional, so this is reachable on input the model allows, and the reported configuration then differs from the configuration the service says is in force.

## Evidence

Smithy, `smithy_query(query="shape", shape="DeletionConfig")` — member `DeleteAfterUpload`: "The `boolean` value used to indicate whether or not you want to mark the media for deletion, once it has been uploaded … Since the default value is set to `true`, configure the uploader schedule such that the media files are not being deleted before they are initially uploaded to the Amazon Web Services cloud." — member `EdgeRetentionInHours`: "The number of hours that you want to retain the data in the stream on the Edge Agent. The default value of the retention time is 720 hours, which translates to 30 days."

The crate's stated rule, src/state.rs:105-108:
```
/// An image-generation configuration as the service STORES it: the structure the caller
/// submitted, with the documented default of every optional member the call named no
/// value for materialised into it, so the read reports the value the service applies
/// rather than nothing.
```
and src/ops/update_image_generation_configuration.rs:217-222:
```
        // What is stored is the submitted structure with the documented default of every
        // optional member the call named no value for materialised into it, as every
        // other documented default on this service's configuration surface is
        // ([`crate::state::stored_image_generation_configuration`]), so the read reports
        // the value the service applies rather than nothing.
```

The handler that skips it, src/ops/start_edge_configuration_update.rs:286-296:
```
        let edge = crate::state::EdgeConfiguration {
            config: input.edge_config,
```
and the record it writes into, src/state.rs:532-534:
```
pub struct EdgeConfiguration {
    /// The configuration the caller submitted, reported back unchanged.
    pub config: EdgeConfig,
```
reported unchanged at src/ops/describe_edge_configuration.rs:228 (`edge_config: Some(edge.config.clone())`) and src/ops/list_edge_agent_configurations.rs:257.

Test that states the rule and omits these two members, tests/all/stream_configuration.rs:875-885:
```
/// RULE: where a configuration member's model documentation names the value the service
/// applies when the caller provides none, the service materialises that value as it
/// stores the configuration, so the read reports it; a value the caller did provide is
/// stored and reported unchanged.
…
/// such a value (`SingleMasterConfiguration.MessageTtlSeconds` and
/// `StreamStorageConfiguration.DefaultStorageTier`).
```
No existing test pins the partially-filled `DeletionConfig` case: the round-trip test at tests/all/stream_configuration.rs:1527-1588 asserts the echo only for a `full` config (every member present) and a `minimal` one (no `DeletionConfig` at all).

## Steps to Reproduce

1. Boot the emulator and POST /createStream with {"StreamName":"edge-defaults","DataRetentionInHours":24}; poll /describeStream until Status is ACTIVE.
2. POST /startEdgeConfigurationUpdate with {"StreamName":"edge-defaults","EdgeConfig":{"HubDeviceArn":"arn:aws:iot:us-east-1:000000000000:thing/edge-hub","RecorderConfig":{"MediaSourceConfig":{"MediaUriSecretArn":"arn:aws:secretsmanager:us-east-1:000000000000:secret:camera-credentials","MediaUriType":"RTSP_URI"}},"DeletionConfig":{"LocalSizeConfig":{"MaxLocalMediaSizeInMB":128}}}} — 200.
3. POST /describeEdgeConfiguration with {"StreamName":"edge-defaults"} — observe EdgeConfig.DeletionConfig carries neither DeleteAfterUpload (documented default true) nor EdgeRetentionInHours (documented default 720).
4. Compare with POST /updateImageGenerationConfiguration carrying no FormatConfig followed by /describeImageGenerationConfiguration, where the documented default {"JPEGQuality":"80"} IS materialised by crate::state::stored_image_generation_configuration.
