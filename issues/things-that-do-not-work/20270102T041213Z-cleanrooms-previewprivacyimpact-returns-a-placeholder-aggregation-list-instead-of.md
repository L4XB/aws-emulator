Issue-Source: trace-sweep-divergence
Issue-Trace: preview-privacy-impact-epsilon-and-noise
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: preview-privacy-impact-epsilon-and-noise
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|PreviewPrivacyImpact|2xx->2xx|$.privacyImpact.differentialPrivacy.aggregations[*]
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 8d470ca6ab851662c2cc3eea359b19d72b828831

# PreviewPrivacyImpact returns a placeholder aggregation list instead of computing per-type maxCount

> _Note: this issue was identified against the code base at commit `8d470ca6ab851662c2cc3eea359b19d72b828831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PreviewPrivacyImpact

## Description
Cause 1 of 1: PreviewPrivacyImpact's differential-privacy aggregation estimate is a static placeholder list rather than a computed privacy-impact estimate. Fixture preview-privacy-impact-epsilon-and-noise, steps task#3, task#4 and task#5 (one cluster, representative task#3).

AWS: Smithy model services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda — PreviewPrivacyImpact POST /memberships/{membershipIdentifier}/previewprivacyimpact, HTTP 200, output PreviewPrivacyImpactOutput.privacyImpact (union PrivacyImpact) -> DifferentialPrivacyPrivacyImpact.aggregations (required, DifferentialPrivacyPreviewAggregationList of DifferentialPrivacyPreviewAggregation{type: DifferentialPrivacyAggregationType (required), maxCount: Integer @range min 0 (required)}). The model documents maxCount as "The maximum number of aggregations that the member who can query can run given the epsilon and noise parameters" — i.e. maxCount is a FUNCTION of the request's DifferentialPrivacyPreviewParametersInput.epsilon (@range 1..20) and usersNoisePerQuery (@range 10..100), and differs per aggregation type. Recorded behavior only (the model fixes neither the list order nor the wire spelling of the STDDEV member): the recording shows the real service answering 200 with the aggregations list in the fixed order COUNT_DISTINCT, COUNT, SUM, AVG, STD_DEV, with a distinct maxCount per entry derived from the supplied epsilon/noise (the recorded run yields 1 for COUNT_DISTINCT and 0 for the rest — those particular numbers are this run's computed values, not a requirement), and with the standard-deviation aggregation type serialized on the wire as the token STD_DEV, not the model's member name STDDEV.

Emulator: answers 200 but serializes a constant, type-independent list. Per the replay, $.privacyImpact.differentialPrivacy.aggregations comes back as [{type AVG, maxCount 10}, {type COUNT, maxCount 10}, {type COUNT_DISTINCT, maxCount 10}, {type STDDEV, maxCount 10}, {type SUM, maxCount 10}]. Three things diverge at once: (a) every maxCount is the same value and tracks the request's usersNoisePerQuery rather than being computed per aggregation type from epsilon and noise — the three steps task#3/task#4/task#5 vary epsilon and usersNoisePerQuery and the emulator's maxCount never varies per type; (b) the list is emitted in alphabetical order of the enum member name instead of the service's fixed order COUNT_DISTINCT, COUNT, SUM, AVG, STD_DEV; (c) the standard-deviation entry is emitted as STDDEV where the service emits STD_DEV.

Why: a client calling PreviewPrivacyImpact calls it precisely to decide whether a chosen epsilon/usersNoisePerQuery budget admits enough queries, so a constant maxCount makes the preview carry no information — every budget looks identical and a caller cannot distinguish a workable configuration from one that permits no COUNT_DISTINCT at all. The fixed-order guarantee means clients that index aggregations positionally read the wrong aggregation type. Worst of all, STDDEV is not the token the service puts on the wire, so an SDK or consumer matching on STD_DEV falls through to its unknown-enum-variant branch for that entry and silently drops or misclassifies the standard-deviation estimate.

Fix: the PreviewPrivacyImpact handler in the cleanrooms service crate — the response builder for DifferentialPrivacyPrivacyImpact. It must compute maxCount per aggregation type from the request's epsilon and usersNoisePerQuery instead of echoing a single number, emit the list in the service's fixed COUNT_DISTINCT, COUNT, SUM, AVG, STD_DEV order, and serialize the standard-deviation type as STD_DEV in the serializer for DifferentialPrivacyAggregationType.

Traces: preview-privacy-impact-epsilon-and-noise#task#3 (representative), #task#4, #task#5. No open issue covers this operation; the five other cleanrooms clusters in this replay are owned by 20261230T155518Z-cleanrooms-membership-resolution-preempts-field-validation-and-not.md and 20261229T013354Z-cleanrooms-batchgetschema-schema-status-details-omit-the-additional-analysis.md, neither of which touches PreviewPrivacyImpact.

## Evidence
Fixture preview-privacy-impact-epsilon-and-noise, step task#3 (cluster also covers task#4, task#5). Verdict: mismatch. Expected status 200, actual status 200; the body diverges.

Expected $.privacyImpact.differentialPrivacy.aggregations:
  [0] {"type": "COUNT_DISTINCT", "maxCount": 1}
  [1] {"type": "COUNT",          "maxCount": 0}
  [2] {"type": "SUM",            "maxCount": 0}
  [3] {"type": "AVG",            "maxCount": 0}
  [4] {"type": "STD_DEV",        "maxCount": 0}

Actual $.privacyImpact.differentialPrivacy.aggregations:
  [0] {"type": "AVG",            "maxCount": 10}
  [1] {"type": "COUNT",          "maxCount": 10}
  [2] {"type": "COUNT_DISTINCT", "maxCount": 10}
  [3] {"type": "STDDEV",         "maxCount": 10}
  [4] {"type": "SUM",            "maxCount": 10}

Replay detail reports each of aggregations[0..4] as both missing and extra, which is the positional diff of two lists whose order and contents both differ.

Wire-token defect, independent of the numbers: the service spells the standard-deviation aggregation type STD_DEV on the wire; the emulator emits STDDEV (the Smithy member name). maxCount is required and @range min 0, so 10 is structurally legal but semantically a placeholder — it equals the request's usersNoisePerQuery rather than a per-type estimate.

Fixed vs variable: the aggregation type tokens (COUNT_DISTINCT, COUNT, SUM, AVG, STD_DEV) and their order are fixed text the service always returns; the five maxCount integers are values computed from the request's epsilon and usersNoisePerQuery and are NOT fixed — 1/0/0/0/0 is what this recording's parameters produce, not a constant to hard-code.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), trace set simparity-wire-aws-v1.
2. Fixture preview-privacy-impact-epsilon-and-noise drives cleanrooms PreviewPrivacyImpact: POST /memberships/{membershipIdentifier}/previewprivacyimpact with body {"parameters": {"differentialPrivacy": {"epsilon": <1..20>, "usersNoisePerQuery": <10..100>}}}, at steps task#3, task#4 and task#5, each with different epsilon/usersNoisePerQuery.
3. Read $.privacyImpact.differentialPrivacy.aggregations from each 200 response.
4. Observe that all five entries carry an identical maxCount equal to usersNoisePerQuery, that the list is ordered AVG, COUNT, COUNT_DISTINCT, STDDEV, SUM instead of COUNT_DISTINCT, COUNT, SUM, AVG, STD_DEV, and that the standard-deviation entry's type is STDDEV rather than STD_DEV.
5. Vary epsilon and usersNoisePerQuery across the three steps and observe the per-type maxCount never differentiates by aggregation type.
