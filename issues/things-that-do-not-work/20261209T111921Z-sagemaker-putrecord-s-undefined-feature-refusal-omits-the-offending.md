Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added
Issue-Key: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added|run#19|AssertionError|assert (code, msg) == refused, (
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# PutRecord's undefined-feature refusal omits the offending feature names: 'Provided values for Feature(s) contain invalid entries' instead of 'Provided values for Feature(s) [<names>]'

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
One cause.

Cause 1 of 1: the `ValidationError` message a Feature Store write answers for a record naming a feature the feature group does not declare is worded with a fixed placeholder phrase instead of the bracketed list of the undeclared feature names the request posted. Failing check: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added.

AWS: PutRecord is modelled `PUT /FeatureGroup/{FeatureGroupName}`, success 200, and declares `ValidationError` (HTTP 400, errorKind client) — `smithy_query(query="operation", operation="PutRecord")` on services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/smithy-model/com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime.json. The model constrains only the shapes, not the message text, so the message itself is recorded behavior only: against real Feature Store, a PutRecord whose `Record` names a feature that is not among the group's `FeatureDefinitions` is refused 400 `ValidationError` with

    Validation Error: Provided values for Feature(s) [<undeclared feature names>] which don't exist in FeatureGroup [<feature group name>].

Fixed text of that message: `Validation Error: Provided values for Feature(s) [`, `] which don't exist in FeatureGroup [`, `].` The VARIABLE parts are (a) the names of the posted features the group's schema does not declare, taken from the request's `Record` entries, and (b) the feature group's name, taken from the resolved `FeatureGroupName`. In the recorded run those happened to be `coupon_code` and `sim2real-behav-fsadd-46e862ba82cd`; those particular values are a single run's fill-in, not part of the requirement.

Emulator: the status (400) and the error code (`ValidationError`) are correct, but the message is

    Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [sim2real-behav-fsadd-46e862ba82cd].

i.e. the bracketed list of offending feature names is replaced by the constant phrase `contain invalid entries`. The emulator interpolates only the group name; it never names which features were rejected. The rest of the check's expectations hold — the refused write stores nothing, UpdateFeatureGroup's FeatureAdditions then makes the identical record acceptable, and the widened record reads back whole — so the ONLY divergence is this message text.

Why: a client that relies on AWS's wording cannot learn which features were undeclared. Ingestion pipelines parse this message to decide which columns to add via UpdateFeatureGroup (or which to drop from the payload) because the API returns no structured list of offending names; with the placeholder phrase that parse yields nothing and the client cannot repair the request, turning a self-describing 400 into an opaque one. Assertions on the exact AWS text also fail.

Fix: the message builder for this refusal — `undefined_features(group)` in the data plane's record-schema validation (state/record_schema.rs), reached from `undefined_feature_refusal` / `undefined_feature_refusal_declared` / `whole_record_refusal` — must take the posted-but-undeclared names and render them in the brackets, rather than taking only the group name. Its callers already have the posted `Record` and the declared-feature index, so the names are available at the point the refusal is built; the refusal is shared by every write of this data plane, so fixing it there fixes PutRecord, BatchWriteRecord entries and UpdateRecord together.

## Evidence
Failing check: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added (verdict: mismatch).

Expected (AWS), from the check:
  code    = "ValidationError"
  message = "Validation Error: Provided values for Feature(s) [coupon_code] which don't exist in FeatureGroup [<name>]."

Actual (emulator):
  code    = "ValidationError"
  message = "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [sim2real-behav-fsadd-46e862ba82cd]."

AssertionError raised at check_sagemaker_put_record_with_undeclared_feature_rejected_until_feature_added.py:136:
  AssertionError: PutRecord with an undefined feature was refused with ('ValidationError', "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [sim2real-behav-fsadd-46e862ba82cd].")

Source of the diverging text — services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/state/record_schema.rs:54-59:
    pub fn undefined_features(group: &str) -> String {
        format!(
            "Validation Error: Provided values for Feature(s) contain invalid entries which \
             don't exist in FeatureGroup [{group}]."
        )
    }
Its doc comment at record_schema.rs:48-53 states the omission as a deliberate choice ("The refusal names the FEATURE GROUP rather than the stray feature"), which is what diverges from AWS.

Callers that all inherit the wording: record_schema.rs:75-98 (undefined_feature_refusal / undefined_feature_refusal_declared), record_schema.rs:236-247 (whole_record_refusal), reached from src/state.rs:651-653 (prepare_record) and src/ops/put_record.rs:258-260.

Status and code are NOT part of the divergence: 400 / ValidationError already match (src/ops/put_record.rs:325-330, modelled ValidationError httpError 400).

## Steps to Reproduce
1. Against the emulator, CreateFeatureGroup (sagemaker control plane) with RecordIdentifierFeatureName=order_id, EventTimeFeatureName=written_at, FeatureDefinitions=[order_id:String, written_at:String, amount:Fractional], OnlineStoreConfig.EnableOnlineStore=true; wait for FeatureGroupStatus=Created.
2. PutRecord (sagemaker-featurestore-runtime) a record of exactly those three declared features and confirm GetRecord reads it back — the positive control passes.
3. PutRecord the same record plus one extra FeatureValue whose FeatureName is NOT in the group's FeatureDefinitions (e.g. coupon_code=SPRING).
4. Observe the refusal: HTTP 400, Error.Code=ValidationError (both correct), Error.Message = "Validation Error: Provided values for Feature(s) contain invalid entries which don't exist in FeatureGroup [<group>]."
5. AWS instead answers "Validation Error: Provided values for Feature(s) [coupon_code] which don't exist in FeatureGroup [<group>]." — the bracketed list of the undeclared names posted by the request, which the emulator never emits.
6. Re-replay with: sagemaker.put-record-with-undeclared-feature-rejected-until-feature-added
