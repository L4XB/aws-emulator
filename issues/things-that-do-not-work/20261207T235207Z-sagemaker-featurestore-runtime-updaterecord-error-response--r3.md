Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Commit: 5b74f6d418f73f0cabb652f23e0e8b45a975cee6

# UpdateRecord's TtlDuration/EventTime refusal states a rule the handler explicitly does not apply (a feature group's default TTL)

_Filed: 2026-12-07T23:52:07Z_
_Operation: UpdateRecord | Class: error-response_

> _Note: this issue was identified against the code base at commit `5b74f6d418f73f0cabb652f23e0e8b45a975cee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `ValidationError` message `UpdateRecord` sends for a `TtlDuration` with no `EventTime` tells the client that an `EventTime` is also required "when the feature group has a default TTL configured". The handler does not implement that rule and its own module header denies it: the refusal fires only when THIS REQUEST states a `TtlDuration`, and a request that states none is served whatever default TTL its feature group carries (the crate's own test asserts 200 for exactly that case).

So a client that omits `EventTime` on a group with `OnlineStoreConfig.TtlDuration` is told, by the one response it can read, that it must restate an `EventTime` — a requirement neither this service nor the model has. The group-default clause is residue from the branch removed when the earlier UpdateRecord validation issue (20261112T112414Z) was fixed: the branch went, the sentence advertising it stayed.

The defect is confined to the text of the modelled `ValidationError$Message`; the status, the error shape and the stored record are all correct. Fixing it means dropping the group-default clause from `EVENT_TIME_REQUIRED_FOR_TTL` (and the string + its justification comment in `refusal_message_wording.rs`, which pin the stale clause), so the message states only the rule the handler enforces and the model documents.

## Evidence

The rule the handler's own header states — services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/update_record.rs:28-30:
```
//! `ValidationError` (400). A request that states no `TtlDuration` needs no `EventTime`,
//! whatever TTL the record or its feature group already stands under, because the expiry
//! is then re-derived from the event time the record keeps.
```

The code implementing exactly that, with no group-default branch — src/ops/update_record.rs:372-374:
```
        if input.ttl_duration.is_some() && posted_event_time.is_none() {
            return Err(validation(EVENT_TIME_REQUIRED_FOR_TTL));
        }
```

The message that refusal nevertheless sends — src/ops/update_record.rs:598-600:
```
const EVENT_TIME_REQUIRED_FOR_TTL: &str =
    "Validation Error: EventTime is required when TtlDuration is specified or when the feature \
     group has a default TTL configured. Include the EventTime feature in the Features list.";
```

The model conditions this error on the REQUEST alone (`smithy_query(query="doc", shape="UpdateRecord")`): "If you specify a <code>TtlDuration</code>, you must also provide an <code>EventTime</code> in the request. Otherwise, the operation returns a <code>ValidationError</code>." and "If you omit <code>EventTime</code>, the service keeps the record's existing <code>EventTime</code> and applies the update." — nothing makes a group-level default TTL a trigger.

Test coverage, which pins the stale clause and the behaviour that denies it in ONE test — tests/all/refusal_message_wording.rs:607-613 (the expected string and its justification):
```
    // The rule's fixed text, as the service words this error class: it names the two
    // members the rule is about, the way a TTL can also be in force without the request
    // naming one, and the feature a request carries an event time in — and nothing of this
    // request or this feature group.
    let expected = "Validation Error: EventTime is required when TtlDuration is specified or when \
                    the feature group has a default TTL configured. Include the EventTime feature \
                    in the Features list.";
```
and tests/all/refusal_message_wording.rs:660-669, the row proving the clause describes no rule this service has:
```
        // The feature group's DEFAULT TTL is not a request-stated `TtlDuration`: an update
        // that states none keeps the record's own event time, from which the expiry is
        // re-derived, so it applies.
        (
            "a default TTL on the feature group, no EventTime",
            Some(3_600.0),
            None,
            false,
            200,
        ),
```

## Steps to Reproduce

1. Through the SageMaker control plane, CreateFeatureGroup `customers` with RecordIdentifierFeatureName=customer_id, EventTimeFeatureName=event_time, OnlineStoreConfig.EnableOnlineStore=true and OnlineStoreConfig.TtlDuration={Unit:"Hours",Value:1}.
2. PUT /FeatureGroup/customers with Record=[{FeatureName:customer_id,ValueAsString:"C1"},{FeatureName:event_time,ValueAsString:"2026-06-01T00:00:00Z"},{FeatureName:city,ValueAsString:"Seattle"}] — 200.
3. POST /FeatureGroup/customers/Record with {"RecordIdentifierValueAsString":"C1","Features":[{"FeatureName":"city","ValueAsString":"Boston"}],"TtlDuration":{"Unit":"Days","Value":1}} (a TtlDuration, no event-time feature).
4. Observe 400 ValidationError whose Message reads "Validation Error: EventTime is required when TtlDuration is specified or when the feature group has a default TTL configured. Include the EventTime feature in the Features list." (src/ops/update_record.rs:598-600).
5. Now POST the same update WITHOUT the TtlDuration member and still without an event-time feature: the call answers 200 and the merge is applied (tests/all/refusal_message_wording.rs:663-669), even though the group's default TTL is configured — so the clause "or when the feature group has a default TTL configured" in the message above states a requirement this service never enforces and src/ops/update_record.rs:28-30 explicitly denies.
