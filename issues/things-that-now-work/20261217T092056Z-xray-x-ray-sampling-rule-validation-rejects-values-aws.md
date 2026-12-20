Issue-Source: trace-sweep-divergence
Issue-Trace: create-sampling-rule-service-name-past-model-length-accepted
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-sampling-rule-service-name-past-model-length-accepted sampling-rule-attribute-value-length-bounds xray-sampling-rule-boost-cooldown-floor xray-update-sampling-rule-boost-max-rate-bounds
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray|CreateSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|CreateSamplingRule|2xx->4xx|status
Issue-Key: xray|UpdateSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|UpdateSamplingRule|2xx->4xx|status
Issue-Key: xray|DeleteSamplingRule|2xx->4xx|$.SamplingRuleRecord
Issue-Key: xray|DeleteSamplingRule|2xx->4xx|status
Issue-Key: xray|UpdateSamplingRule|4xx->4xx|$.message
Issue-Key: xray|CreateSamplingRule|4xx->2xx|$.Message
Issue-Key: xray|CreateSamplingRule|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: xray|CreateSamplingRule|4xx->2xx|status
Issue-Key: xray|UpdateSamplingRule|2xx->2xx|$.SamplingRuleRecord.SamplingRule.SamplingRateBoost
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 481f74e9e41a566ebd3e26ecd6ed3c0f880fd010

# X-Ray sampling-rule validation rejects values AWS accepts and skips the constraints AWS enforces

> _Note: this issue was identified against the code base at commit `481f74e9e41a566ebd3e26ecd6ed3c0f880fd010`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSamplingRule

## Description
Six causes in the sampling-rule write path: the emulator enforces a modeled length bound AWS does not enforce server-side, does not enforce a boost bound AWS does enforce, words a map-constraint refusal differently, and leaves a stale SamplingRateBoost on an updated rule.

Cause 1 of 6: CreateSamplingRule refuses a ServiceName longer than the modeled maximum.
AWS: Smithy: SamplingRule.ServiceName targets ServiceName with @length min 0 max 64, but the recorded response shows X-Ray does NOT enforce that maximum on the wire: a CreateSamplingRule whose SamplingRule.ServiceName exceeds 64 characters returns HTTP 200 and a SamplingRuleRecord whose SamplingRule.ServiceName echoes the over-long value verbatim, alongside CreatedAt/ModifiedAt and the RuleARN arn:aws:xray:<region>:<account>:sampling-rule/<RuleName> (recorded behavior only for the non-enforcement).
Emulator: returns HTTP 400 and no SamplingRuleRecord at all ($.SamplingRuleRecord missing).
Why: a client that legitimately registers a rule whose ServiceName matcher is longer than 64 characters (AWS accepts it) cannot create the rule at all, and every later call keyed on that rule fails.
Fix: the CreateSamplingRule handler's request validation — the ServiceName @length max must not be enforced as a server-side refusal.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#2.

Cause 2 of 6: UpdateSamplingRule on that rule fails for the same reason.
AWS: Smithy: UpdateSamplingRule -> SamplingRuleUpdate.ServiceName, same @length 0..64, same non-enforcement; the recorded response is HTTP 200 with the updated SamplingRuleRecord (FixedRate changed, ServiceName still the over-long value).
Emulator: HTTP 400, no SamplingRuleRecord.
Why: the update path refuses the same over-long ServiceName, so even if the rule existed it could not be re-rated.
Fix: the UpdateSamplingRule handler's request validation.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#3.

Cause 3 of 6: DeleteSamplingRule on that rule fails for the same reason.
AWS: HTTP 200 with the deleted SamplingRuleRecord echoed back (recorded behavior; Smithy: DeleteSamplingRule returns SamplingRuleRecord).
Emulator: HTTP 400, no SamplingRuleRecord.
Why: the rule can be neither created, updated nor deleted, so the whole lifecycle is unavailable for a name AWS accepts.
Fix: the DeleteSamplingRule handler's request validation / rule lookup.
Traces: create-sampling-rule-service-name-past-model-length-accepted#task#5.

Cause 4 of 6: the attribute-value length refusal is worded per-entry instead of per-map.
AWS: Smithy: AttributeMap @length 0..5, key AttributeKey @length 1..32, value AttributeValue @length 1..32. For an over-long attribute VALUE, AWS returns HTTP 400 whose body member $.message is the protocol validation sentence: fixed text "1 validation error detected: Value '" + the whole attributes map rendered as {key=value[, key=value...]} + "' at 'samplingRuleUpdate.attributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 32, Member must have length greater than or equal to 1]". The only variable part is the rendered map, taken from the request.
Emulator: HTTP 400 but $.message names the single offending entry and only one half of the constraint: "1 validation error detected: Value '<value>' at 'samplingRuleUpdate.attributes.<key>' failed to satisfy constraint: Member must have length less than or equal to 32".
Why: a client parsing or asserting on the validation path (which member path failed, which constraint list) reads a path ('samplingRuleUpdate.attributes.<key>') AWS never emits and never sees the min-length half of the constraint.
Fix: the sampling-rule input validation that renders AttributeMap constraint violations.
Traces: sampling-rule-attribute-value-length-bounds#task#3 (and #task#4).

Cause 5 of 6: the SamplingRateBoost cooldown floor is not enforced on create.
AWS: Smithy: SamplingRateBoost.CooldownWindowMinutes @range min 0 — the model states no floor of 1, but the recording shows X-Ray refusing a CooldownWindowMinutes below 1 with HTTP 400 and $.Message = "SamplingRateBoost cooldownWindowMinutes must be greater than or equal to 1" (entirely fixed text, no variable parts) plus an x-amzn-errortype error code (InvalidRequestException is the modeled 400 for CreateSamplingRule).
Emulator: HTTP 200 — the rule is created with the sub-floor cooldown window and no Message or x-amzn-errortype is emitted.
Why: a client gets a rule AWS would have rejected, so the boost configuration it believes is live differs from what AWS would hold, and the validation it tests against never fires.
Fix: CreateSamplingRule validation of SamplingRule.SamplingRateBoost.
Traces: xray-sampling-rule-boost-cooldown-floor#task#2.

Cause 6 of 6: an updated rule keeps a SamplingRateBoost AWS does not return.
AWS: recorded behavior only — after the boost update at this step, the returned SamplingRuleRecord.SamplingRule carries NO SamplingRateBoost member at all (null/absent). Hypothesis: a boost update whose MaxRate is outside the modeled @range 0..1 must not be applied, and must leave no boost on the rule.
Emulator: returns SamplingRuleRecord.SamplingRule.SamplingRateBoost populated with the boost persisted by an earlier step (an object with MaxRate and CooldownWindowMinutes) where AWS returns none.
Why: a client reading the rule back believes a sampling-rate boost is active on the rule when AWS reports none, so it mis-models its own sampling behavior.
Fix: UpdateSamplingRule's state update for SamplingRateBoost (a rejected or absent boost must clear, not retain, the stored boost).
Traces: xray-update-sampling-rule-boost-max-rate-bounds#task#6.

## Evidence
Cause 1: expected status 200 with $.SamplingRuleRecord present; got 400 with $.SamplingRuleRecord missing (create-sampling-rule-service-name-past-model-length-accepted#task#2).
Cause 2: expected 200 with the updated SamplingRuleRecord; got 400, record missing (same fixture, task#3).
Cause 3: expected 200 with the deleted SamplingRuleRecord; got 400, record missing (same fixture, task#5).
Cause 4: $.message expected "1 validation error detected: Value '{<key>=<value>}' at 'samplingRuleUpdate.attributes' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 32, Member must have length greater than or equal to 1]"; got "1 validation error detected: Value '<value>' at 'samplingRuleUpdate.attributes.<key>' failed to satisfy constraint: Member must have length less than or equal to 32" (sampling-rule-attribute-value-length-bounds#task#3, #task#4).
Cause 5: expected status 400 with $.Message 'SamplingRateBoost cooldownWindowMinutes must be greater than or equal to 1' and an x-amzn-errortype header; got status 200 with neither (xray-sampling-rule-boost-cooldown-floor#task#2).
Cause 6: $.SamplingRuleRecord.SamplingRule.SamplingRateBoost expected absent/None; got an object carrying MaxRate and CooldownWindowMinutes (xray-update-sampling-rule-boost-max-rate-bounds#task#6).

## Steps to Reproduce
1. POST /CreateSamplingRule with a SamplingRule whose ServiceName is longer than 64 characters -> AWS 200 with the rule echoed; emulator 400 (fixture create-sampling-rule-service-name-past-model-length-accepted, task#2), then UpdateSamplingRule (task#3) and DeleteSamplingRule (task#5) on the same rule also 400.
2. POST /UpdateSamplingRule with SamplingRuleUpdate.Attributes holding a value longer than 32 characters -> compare $.message against AWS's map-constraint sentence (fixture sampling-rule-attribute-value-length-bounds, task#3/#task#4).
3. POST /CreateSamplingRule with SamplingRule.SamplingRateBoost.CooldownWindowMinutes below 1 -> AWS 400 'SamplingRateBoost cooldownWindowMinutes must be greater than or equal to 1'; emulator 200 (fixture xray-sampling-rule-boost-cooldown-floor, task#2).
4. Run fixture xray-update-sampling-rule-boost-max-rate-bounds to task#6 and read SamplingRuleRecord.SamplingRule.SamplingRateBoost -> AWS omits it, emulator returns the stale boost.
