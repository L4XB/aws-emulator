Issue-Source: trace-sweep-divergence
Issue-Trace: elasticmapreduce-application-ui-error-paths
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticmapreduce-application-ui-error-paths emr-add-tags-cluster-id-length-bound
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: elasticmapreduce|GetPersistentAppUIPresignedURL|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.__type
Issue-Key: elasticmapreduce|AddTags|4xx->4xx|$.message
Issue-Related: 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 57b52a999a227e5bc642686eb416c767b25af205

# EMR persistent-app-UI and AddTags refusals return InvalidRequestException with a message AWS does not emit

> _Note: this issue was identified against the code base at commit `57b52a999a227e5bc642686eb416c767b25af205`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPersistentAppUIPresignedURL

## Description
This issue bundles 2 net-new root causes in the EMR crate (service token `elasticmapreduce`). Both are 400 refusals where the emulator returns the WRONG exception type (`InvalidRequestException` where AWS answers `ValidationException`) together with a message that is not AWS's message for that error class: one reports a resource-existence failure instead of the input-validation failure the request actually has, the other drops the rejected value and renders the literal string `null` in its place. The HTTP status, the error code and the error message are each requirements; every sentence quoted below is given as fixed text plus variable parts taken from the request, never as one recording's literal values.

Note: open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md describes the same family of fault (a refusal naming the wrong member and carrying a synthesized SDK trailer) on CreateStudio, and 20261217T001156Z-elasticmapreduce-emr-security-configuration-persistent-app-ui-and-release.md describes it on CreatePersistentAppUI. Neither carries a replay key for either step below, so neither covers them.

Cause 1 of 2: GetPersistentAppUIPresignedURL answers a bad PersistentAppUIType with a not-found error for the UI id instead of refusing the enum member.
AWS: Smithy (com.amazonaws.emr#ElasticMapReduce) GetPersistentAppUIPresignedURL(PersistentAppUIId required target XmlStringMaxLen256 @length 0..256 @pattern, PersistentAppUIType target enum PersistentAppUIType values [SHS, TEZ, YTS], ApplicationId, AuthProxyCall, ExecutionRoleArn) -> errors InvalidRequestException (400), InternalServerError (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `PersistentAppUIType is not valid.` -- the whole message is FIXED text; EMR does not echo the rejected value, does not list the accepted enum set, and does not append an SDK trailer. The input-validation refusal takes precedence over any lookup of `PersistentAppUIId`.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `PersistentAppUI with ID '<persistentAppUIId>' does not exist (Service: EMRProfilers; Status Code: 400; Error Code: InvalidRequestException; Request ID: <uuid>; Proxy: null)` -- i.e. it skips the enum check, performs a store lookup, and reports a nonexistent UI, with a synthesized Java-SDK trailer appended (the UI id is taken from the request; the request id is per-run and is not part of the requirement).
Why: a client that sent an unsupported UI type is told its (valid) UI id does not exist, so it retries or recreates the persistent app UI instead of correcting the type; a generated SDK dispatching on `__type` also takes the wrong error branch, and the appended `(Service: ...; Request ID: ...)` trailer is text AWS's JSON error body never contains, so message-matching clients never match.
Fix: GetPersistentAppUIPresignedURL's input validation in the EMR crate -- validate `PersistentAppUIType` against the enum BEFORE the id lookup -- plus the EMR error serializer, which must emit `ValidationException` with the bare sentence and no SDK trailer.
Traces: elasticmapreduce-application-ui-error-paths#task#3.

Cause 2 of 2: AddTags' malformed-resource-id refusal names the wrong member, loses the supplied id and emits the wrong exception type.
AWS: Smithy: AddTags(ResourceId required target ResourceId (string), Tags required target TagList, ClusterId target ClusterId @length 0..256) -> errors InvalidRequestException (400), InternalServerException (500). Recorded behavior: HTTP 400 with `__type` = `ValidationException` and `message` = `clusterId '<value>' is not valid.` -- fixed text is `clusterId '` + the resource id EXACTLY as sent (original case preserved, however long) + `' is not valid.`; the member named in the sentence is `clusterId`.
Emulator: HTTP 400 with `__type` = `InvalidRequestException` and `message` = `Resource id 'null' is not valid.` -- a different member name (`Resource id`) and the literal four-character string `null` where the rejected value belongs, so the value the caller sent never appears in the response at all.
Why: a caller tagging several resources in sequence cannot tell WHICH id was rejected, because the emulator reports `null` instead of the value; and a generated SDK dispatching on `__type` takes the `InvalidRequestException` branch for what AWS classifies as a `ValidationException`, so retry/classification logic diverges.
Fix: AddTags' validation-message renderer and refusal branch in the EMR crate -- bind the echoed value to the request's `ResourceId` (it is currently read from an unset field) and raise `ValidationException` with the `clusterId '<value>' is not valid.` sentence.
Traces: emr-add-tags-cluster-id-length-bound#task#1 (cluster also covers task#2).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the booted emulator (summary: trace_set_id simparity-wire-aws-v1, emulator_up true, bootstrap_signal false, steps_total 856, steps_passed 792, steps_mismatched 64, steps_errored 0, steps_blocked 0, score_pct 92.5, divergence_count 34). Both clusters below are net-new: empty `stub_path`, empty `owned_by`; the other 32 clusters are owned by existing open issues.

1. elasticmapreduce-application-ui-error-paths#task#3 -- GetPersistentAppUIPresignedURL, expected_status 400, actual_status 400:
   `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`
   `$.message: value_mismatch (expected 'PersistentAppUIType is not valid.', got "PersistentAppUI with ID 'p-3SD91U2P1PANK' does not exist (Service: EMRProfilers; Status Code: 400; Error Code: InvalidRequestException; Request ID: 5f31be4b-c4ee-4bed-afed-8108acbcce9f; Proxy: null)")`
   divergence_key: service=elasticmapreduce|GetPersistentAppUIPresignedURL|status=400->400|keys=$.__type,$.message; affected_count 1.
   Expected message is entirely fixed text. In the actual message the UI id is the value from the request and the request id is a per-run value; neither the lookup sentence nor the `(Service: ...; Proxy: null)` trailer belongs in AWS's body.

2. emr-add-tags-cluster-id-length-bound#task#1 -- AddTags, expected_status 400, actual_status 400:
   `$.__type: value_mismatch (expected 'ValidationException', got 'InvalidRequestException')`
   `$.message: value_mismatch (expected "clusterId 'j-KKKK...K' is not valid.", got "Resource id 'null' is not valid.")`
   divergence_key: service=elasticmapreduce|AddTags|status=400->400|keys=$.__type,$.message; affected_count 2 (also emr-add-tags-cluster-id-length-bound#task#2).
   The long `j-KKK...K` id is the fixture's over-long resource id; the requirement is that whatever id the request carried is echoed verbatim after `clusterId `, not that this particular string appears.

## Steps to Reproduce
Boot the emulator and replay these steps from wire trace set simparity-wire-aws-v1 (service token `elasticmapreduce`). Both must pass before this issue is closed:
1. elasticmapreduce-application-ui-error-paths#task#3 -- call GetPersistentAppUIPresignedURL with a `PersistentAppUIType` outside [SHS, TEZ, YTS] (and an existing or non-existing `PersistentAppUIId`); assert HTTP 400, `__type` == `ValidationException`, and `message` == `PersistentAppUIType is not valid.` exactly -- no id echoed, no enum set listed, no `(Service: ...; Status Code: ...; Error Code: ...; Request ID: ...; Proxy: null)` trailer.
2. emr-add-tags-cluster-id-length-bound#task#1 (and task#2) -- call AddTags with a `ResourceId` that is not a well-formed cluster id (the fixture uses one past the 256-char bound); assert HTTP 400, `__type` == `ValidationException`, and `message` == `clusterId '<the ResourceId exactly as sent>' is not valid.` -- the member name is `clusterId` and the supplied value must appear, never the literal `null`.
