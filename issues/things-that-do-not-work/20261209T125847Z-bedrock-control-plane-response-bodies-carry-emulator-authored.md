Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-policy-timestamps-utc-z-date-time
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-policy-timestamps-utc-z-date-time bedrock-catalog-list-inference-profiles bedrock-custom-prompt-router-create-list-delete bedrock-foundation-model-availability-and-agreement-offers bedrock-foundation-model-availability-unknown-id-invalid bedrock-foundation-model-reads-and-application-profile-source
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreateAutomatedReasoningPolicy|2xx->2xx|$.createdAt
Issue-Key: bedrock|CreateAutomatedReasoningPolicy|2xx->2xx|$.updatedAt
Issue-Key: bedrock|GetAutomatedReasoningPolicy|2xx->2xx|$.createdAt
Issue-Key: bedrock|GetAutomatedReasoningPolicy|2xx->2xx|$.updatedAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-525c1580"].createdAt
Issue-Key: bedrock|ListAutomatedReasoningPolicies|2xx->2xx|$.automatedReasoningPolicySummaries[name="sim2real-probe-bedrock-arts-525c1580"].updatedAt
Issue-Key: bedrock|ListInferenceProfiles|2xx->2xx|$.inferenceProfileSummaries[*]
Issue-Key: bedrock|CreatePromptRouter|2xx->2xx|$.promptRouterArn
Issue-Key: bedrock|GetFoundationModelAvailability|2xx->2xx|$.modelId
Issue-Key: bedrock|ListFoundationModelAgreementOffers|2xx->2xx|$.offers[*]
Issue-Key: bedrock|GetFoundationModel|2xx->2xx|$.modelDetails.modelName
Issue-Commit: f1d60474c2072b61103f7fea6522ffa00e2e9ff0

# bedrock control-plane response bodies carry emulator-authored values: timestamp precision, prompt-router ARN, echoed modelId, profile catalog, offer terms and model branding

> _Note: this issue was identified against the code base at commit `f1d60474c2072b61103f7fea6522ffa00e2e9ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutomatedReasoningPolicy

## Description
Eight net-new causes, all 200/201 responses whose bodies carry values the emulator authored rather than the values AWS's contract requires. Causes 1-3 are one defect observed at three operations; the rest are distinct.

Cause 1 of 8 - CreateAutomatedReasoningPolicy createdAt/updatedAt rendering.
AWS: Smithy CreateAutomatedReasoningPolicy output createdAt and updatedAt are @required Timestamp with @timestampFormat("date-time") — an RFC 3339 / ISO-8601 UTC instant.
Emulator: emits a 9-fractional-digit (nanosecond) rendering such as 2026-12-09T12:48:54.487389273Z, and the recording's shape assertion on both members fails against it.
Why: a client that parses date-time with up-to-millisecond fractional precision (the common SDK/JSON date parsers, and anything round-tripping the value through a millisecond clock) either loses data or fails to parse, for a @required member.
Fix: the date-time timestamp serializer used by the bedrock control-plane crate's automated-reasoning responses. Hypothesis: AWS renders these instants with at most millisecond fractional precision (e.g. 2026-12-09T12:48:54.487Z), so the sub-millisecond digits are the divergence. (Recorded behavior only for the exact digit count; the modeled requirement is date-time.)
Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#1.

Cause 2 of 8 - same defect on GetAutomatedReasoningPolicy createdAt/updatedAt (same @timestampFormat("date-time") members on the read path).
Fix: same serializer, reached through the policy read handler.
Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#2.

Cause 3 of 8 - same defect on ListAutomatedReasoningPolicies: each automatedReasoningPolicySummaries[].createdAt/.updatedAt carries the nanosecond rendering.
Fix: same serializer, reached through the list handler's summary projection.
Traces: automated-reasoning-policy-timestamps-utc-z-date-time#task#3.

Cause 4 of 8 - ListInferenceProfiles serves a different system-defined catalog from AWS.
AWS: Smithy ListInferenceProfiles returns inferenceProfileSummaries; recorded behavior shows AWS's SYSTEM_DEFINED profile set, in AWS's order, each entry carrying inferenceProfileId/Arn/Name, description, models[].modelArn for every region the profile routes to, status ACTIVE, type SYSTEM_DEFINED and createdAt/updatedAt.
Emulator: the list diverges from index 2 onward across ~90 positions — at the position where AWS has us.meta.llama3-1-70b-instruct-v1:0 ("US Meta Llama 3.1 70B Instruct") the emulator has us.mistral.mistral-7b-instruct-v0:2, i.e. its seeded catalog differs in membership and ordering.
Why: a client that resolves a cross-region inference profile by id, or that enumerates profiles to pick one, gets a set that does not contain AWS's profiles and cannot be matched position-for-position; profile-id-driven invocation paths fail or silently target a different model.
Fix: the seeded inference-profile catalog behind ListInferenceProfiles in the bedrock control-plane crate (membership and order), not the pagination code.
Traces: bedrock-catalog-list-inference-profiles#task#1.

Cause 5 of 8 - CreatePromptRouter promptRouterArn does not have the shape AWS returns for a created router.
AWS: Smithy CreatePromptRouter output promptRouterArn -> PromptRouterArn. Recorded behavior: the ARN AWS returns for a newly created custom router has a shape the fixture asserts, and the emulator's value fails that assertion.
Emulator: mints arn:aws:bedrock:<region>:<account>:default-prompt-router/<sequential-id> for a router created through CreatePromptRouter.
Why: the ARN is the handle the client passes to Get/Delete/invoke; an ARN whose resource segment or id form is not the one AWS mints is not interchangeable with a real one, and a client that parses it to tell a customer-created router from a service default mis-classifies it.
Fix: the prompt-router ARN construction in the CreatePromptRouter handler/state. Hypothesis: AWS distinguishes customer-created routers from service defaults in the ARN resource segment, so a created router should not be published under default-prompt-router/ (the recorded conflict message for the same fixture also shows AWS reporting the existing router by a short router id).
Traces: bedrock-custom-prompt-router-create-list-delete#task#1.

Cause 6 of 8 - GetFoundationModelAvailability does not echo the requested modelId.
AWS: Smithy GetFoundationModelAvailability (GET /foundation-model-availability/{modelId}) output modelId is @required and is the identifier from the request URI label, echoed back unchanged (recorded: the request's amazon.titan-embed-text-v2 comes back as amazon.titan-embed-text-v2).
Emulator: replaces it with its catalog's canonical id (amazon.titan-embed-text-v2:0), i.e. the response does not identify the model the caller asked about.
Why: a client correlating responses with its own request keys (or caching availability per requested id) cannot match the echoed id, and a version-suffixed id is a different identifier from the base one in bedrock's model namespace.
Fix: the GetFoundationModelAvailability handler — echo the httpLabel modelId in the response instead of the resolved catalog key.
Traces: bedrock-foundation-model-availability-and-agreement-offers#task#1 (cluster also covers bedrock-foundation-model-availability-unknown-id-invalid#task#1).

Cause 7 of 8 - ListFoundationModelAgreementOffers returns an offer with no terms.
AWS: Smithy ListFoundationModelAgreementOffers output offers is @required; recorded behavior shows each offer carrying offerId, offerToken and termDetails populated throughout — termDetails.usageBasedPricingTerm.rateCard with at least one entry (each with dimension, price, unit and description), termDetails.legalTerm.url, and termDetails.supportTerm.refundPolicyDescription.
Emulator: returns an offer whose rateCard is an empty list and whose legalTerm and supportTerm are empty objects.
Why: a client that reads pricing or legal/support terms before accepting an agreement finds nothing to show or check, and code that indexes rateCard[0] fails on a response that reported success.
Fix: the agreement-offer projection behind ListFoundationModelAgreementOffers — populate the term details for the seeded offers.
Traces: bedrock-foundation-model-availability-and-agreement-offers#task#3.

Cause 8 of 8 - GetFoundationModel serves a non-AWS model display name.
AWS: Smithy GetFoundationModel output modelDetails.modelName is the model's AWS display name (recorded for the Titan text-embeddings v2 model: "Titan Text Embeddings V2").
Emulator: "Titan Embed Text V2" — a name derived from the model id rather than the published display name.
Why: the display name is what a client shows in a model picker and sometimes matches against; a renamed model reads as a different model.
Fix: the foundation-model catalog entry's display name as projected by the GetFoundationModel handler (the per-model metadata, not the serializer).
Traces: bedrock-foundation-model-reads-and-application-profile-source#task#4 (cluster also covers task#5).

Related but not covering: open issue 20261208T011136Z-bedrock-listfoundationmodels-catalog-body-diverges-from-aws-in.md owns the ListFoundationModels catalog body (including its modelName branding) and is the reason the ListFoundationModels clusters of this replay are not filed here; GetFoundationModel (cause 8) is a separate read path and is not among its replay keys. 20261209T100707Z-bedrock-agentcore-control-epoch-second-timestamps-are-serialized-with-microsecond-precision.md reports the same class of timestamp-precision defect for service bedrock-agentcore-control, not for bedrock.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout; every step below answered with the expected status, so these are body divergences only.

Cause 1 - automated-reasoning-policy-timestamps-utc-z-date-time#task#1 (CreateAutomatedReasoningPolicy, 200 -> 200): $.createdAt and $.updatedAt failed the recording's shape assertion; actual value 2026-12-09T12:48:54.487389273Z (9 fractional digits).
Cause 2 - same fixture task#2 (GetAutomatedReasoningPolicy): same two members, same nanosecond rendering.
Cause 3 - same fixture task#3 (ListAutomatedReasoningPolicies): $.automatedReasoningPolicySummaries[name="<policy>"].createdAt/.updatedAt, same rendering.

Cause 4 - bedrock-catalog-list-inference-profiles#task#1 (ListInferenceProfiles, 200 -> 200): ~90 positions of $.inferenceProfileSummaries diverge (indexes 2-93). At index 7 expected {"inferenceProfileId": "us.meta.llama3-1-70b-instruct-v1:0", "inferenceProfileName": "US Meta Llama 3.1 70B Instruct", models: three region modelArns, status ACTIVE, type SYSTEM_DEFINED}; actual {"inferenceProfileId": "us.mistral.mistral-7b-instruct-v0:2", "inferenceProfileName": "US Mistral AI Mistral 7B Instruct", ...}.

Cause 5 - bedrock-custom-prompt-router-create-list-delete#task#1 (CreatePromptRouter, 200 -> 200): $.promptRouterArn failed the recording's shape assertion; actual arn:aws:bedrock:us-west-2:000000000000:default-prompt-router/0000012jvale.

Cause 6 - bedrock-foundation-model-availability-and-agreement-offers#task#1 (GetFoundationModelAvailability, 200 -> 200): expected $.modelId = "amazon.titan-embed-text-v2" (the id in the request URI), actual "amazon.titan-embed-text-v2:0". Cluster also covers bedrock-foundation-model-availability-unknown-id-invalid#task#1.

Cause 7 - bedrock-foundation-model-availability-and-agreement-offers#task#3 (ListFoundationModelAgreementOffers, 200 -> 200): expected $.offers[0] with termDetails.usageBasedPricingTerm.rateCard[0].{description,dimension,price,unit}, termDetails.legalTerm.url and termDetails.supportTerm.refundPolicyDescription all present; actual {"offerId": ..., "offerToken": ..., "termDetails": {"usageBasedPricingTerm": {"rateCard": []}, "legalTerm": {}, "supportTerm": {}}}.

Cause 8 - bedrock-foundation-model-reads-and-application-profile-source#task#4 (GetFoundationModel, 200 -> 200): expected $.modelDetails.modelName = "Titan Text Embeddings V2", actual "Titan Embed Text V2". Cluster also covers task#5.

Model citations: Smithy services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice — CreateAutomatedReasoningPolicy output createdAt/updatedAt @required Timestamp @timestampFormat("date-time"); ListInferenceProfiles output inferenceProfileSummaries; CreatePromptRouter output promptRouterArn -> PromptRouterArn; GetFoundationModelAvailability modelId @httpLabel in, @required out; ListFoundationModelAgreementOffers output offers @required. Generated ids, ARNs, account ids and wall-clock instants in the values above are per-environment and are not themselves requirements.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, replay simparity-wire-aws-v1.
2. Causes 1-3: run fixture automated-reasoning-policy-timestamps-utc-z-date-time — POST /automated-reasoning-policies (task#1), GET the policy (task#2), GET /automated-reasoning-policies (task#3); check the fractional-second precision of createdAt/updatedAt in all three bodies.
3. Cause 4: GET /inference-profiles and compare the SYSTEM_DEFINED summaries' membership and order with AWS's (fixture bedrock-catalog-list-inference-profiles, step task#1).
4. Cause 5: POST /prompt-routers and inspect the returned promptRouterArn's resource segment and id form (fixture bedrock-custom-prompt-router-create-list-delete, step task#1).
5. Cause 6: GET /foundation-model-availability/amazon.titan-embed-text-v2 and check that $.modelId echoes the requested id (fixture bedrock-foundation-model-availability-and-agreement-offers, step task#1).
6. Cause 7: GET /list-foundation-model-agreement-offers/{modelId} for a model with an agreement and check offers[0].termDetails is populated (same fixture, step task#3).
7. Cause 8: GET /foundation-models/amazon.titan-embed-text-v2:0 and check modelDetails.modelName (fixture bedrock-foundation-model-reads-and-application-profile-source, steps task#4/task#5).
