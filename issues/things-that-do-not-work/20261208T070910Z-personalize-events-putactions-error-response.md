Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: d674d53f7514a09407c5057492e6cd302bf9b150

# An in-use dataset of the WRONG type preempts the type-mismatch refusal, so a permanently unservable metadata put is answered 409 "is in use" instead of the 400 the crate says that fault always is

_Filed: 2026-12-08T07:09:10Z_
_Operation: PutActions | Class: error-response_

> _Note: this issue was identified against the code base at commit `d674d53f7514a09407c5057492e6cd302bf9b150`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::put_metadata_records` — the whole body of `PutActions`, `PutItems` and `PutUsers` — resolves the `datasetArn`, then checks `dataset.in_use` (409 `ResourceInUseException`), and only AFTER that compares the dataset's type against the records' type (400 `InvalidInputException`). So when the ARN resolves to a dataset of ANOTHER type that also carries the registry's `in_use` flag, the caller is told the dataset is temporarily busy instead of being told the ARN names a dataset this operation can never serve.

That contradicts the rule the state module states for exactly this case twice: an ARN resolving to a dataset of another type is stated to be an INPUT fault, `InvalidInputException` (400), with the message as the ONLY thing that differs from the unresolvable-ARN refusal "since the status and the error class are identical". With the current order the status (409), the error class (`ResourceInUseException`) and the message ("The dataset with the ARN … is in use.") are all different, so the discriminator the crate says a caller has is gone.

The practical consequence: a wrong-type `datasetArn` is a permanent fault of the request, while 409 `ResourceInUseException` tells the caller to retry — a retry that can never succeed, however long the flag stays set. The in-use branch is also the only one of the two faults that reveals the ARN back to the caller, which is the opposite of what the unresolvable-ARN refusal's doc (`INVALID_DATASET_ARN_MESSAGE`, state.rs:523-534) says this service's dataset refusals do.

All three metadata puts share the helper; `PutActions` is the first operation on the checklist whose handler calls it.

## Evidence

The rule the crate states (both sides are in this crate):
- services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:29-36 — "A metadata put asks two things of its `datasetArn` — does it resolve, and does it resolve to a dataset of the type this operation serves? — and each failure is an INPUT fault, `InvalidInputException` (400) and never a not-found. An ARN that resolves to no dataset is the field-level refusal of the member, [`INVALID_DATASET_ARN_MESSAGE`], for every put; an ARN that resolves to a dataset of ANOTHER type is a different fault, and the message — the only part of the two refusals that differs, since the status and the error class are identical — is the one the operation ingesting those records is worded with ([`MetadataKind::dataset_type_mismatch_message`])."
- src/state.rs:498-501 — "This fault is not the unresolvable-ARN fault: both are `InvalidInputException` (400), so the message is the only thing that tells a caller holding a usable ARN of the wrong kind apart from one holding an ARN this service cannot resolve at all."
- src/state.rs:582-584 — "The `datasetArn` must resolve, and it must resolve to a dataset of the TYPE these records are ([`MetadataKind::dataset_type`]) — two input faults, both `InvalidInputException` (400) and neither a not-found, and neither stores anything."

The code under those comments, which answers 409 for one of those two input faults:
- src/state.rs:610-624 —
```
    let dataset = state.dataset_mut(dataset_arn).ok_or_else(|| {
        MetadataPutError::InvalidInput(INVALID_DATASET_ARN_MESSAGE.to_string())
    })?;
    if dataset.in_use {
        return Err(MetadataPutError::InUse);
    }
    ...
    if dataset.dataset_type != Some(records_type) {
        return Err(MetadataPutError::InvalidInput(
            kind.dataset_type_mismatch_message(dataset_arn),
        ));
    }
```
  — the `in_use` return at :613-615 is reached before the type comparison at :620, so the wrong-type fault never gets to state itself.
- src/ops/put_actions.rs:199-206 — the handler renders that as `PutActionsErrorModeled::ResourceInUseException(ResourceInUseException { message: Some(format!("The dataset with the ARN {} is in use.", input.dataset_arn)) })`; src/ops/put_items.rs:198-205 and src/ops/put_users.rs:197-204 are identical.

Test coverage: the in-use path is pinned only for a dataset of the MATCHING type, so the mixed case is untested and a reordering changes no existing assertion — tests/all/ingestion.rs:746-780 `an_in_use_dataset_refuses_every_metadata_put` marks ITEMS/USERS/ACTIONS in use and posts each route against the dataset of its OWN type (`("/items", ITEMS_DATASET, …), ("/users", USERS_DATASET, …), ("/actions", ACTIONS_DATASET, …)`); `mark_dataset_in_use` is called nowhere else (tests/all/ingestion.rs:131, used only at :749). The type-mismatch tests (`a_metadata_put_serves_only_a_dataset_whose_type_matches_its_records`, ingestion.rs:2088; `the_actions_put_refuses_a_dataset_of_another_type_by_naming_it_and_the_type_it_needs`, ingestion.rs:2312) never mark a dataset in use.

## Steps to Reproduce

1. Mount the service on a shared engine and register an Items dataset the way the control-plane seam does: `state.register_dataset("arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS")`.
2. Mark it busy: `state.dataset_mut(ITEMS_DATASET).unwrap().in_use = true;` (the same seam tests/all/ingestion.rs:131 `mark_dataset_in_use` uses).
3. POST /actions with `{"datasetArn":"arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTIONS"... }` replaced by the ITEMS ARN: `{"datasetArn":"arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS","actions":[{"actionId":"action-1"}]}`.
4. Observe HTTP 409 `ResourceInUseException` with "The dataset with the ARN arn:…/ITEMS is in use." — a retryable, resource-busy answer.
5. Per src/state.rs:29-36 and :498-501 this failure (an ARN that resolves to a dataset of another type) is an input fault that is always `InvalidInputException` (400), differing from the unresolvable-ARN refusal only in its message — here `MetadataKind::Actions.dataset_type_mismatch_message(arn)` = "arn:…/ITEMS is not a valid ACTIONS dataset."
6. Repeat with POST /items and POST /users against an in-use ACTIONS dataset: same 409, where the crate's rule says 400 "Invalid datasetArn".
