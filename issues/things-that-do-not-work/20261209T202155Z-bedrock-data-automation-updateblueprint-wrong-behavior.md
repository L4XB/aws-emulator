Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# UpdateBlueprint keeps the stored encryptionConfiguration when the request omits it, where the crate's other update handlers clear an omitted member

_Filed: 2026-12-09T20:21:55Z_
_Operation: UpdateBlueprint | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three update operations of this crate are `@idempotent` PUTs over their resource, and each carries an optional member the request may omit. `UpdateDataAutomationProject` and `UpdateDataAutomationLibrary` read that as "the request carries the configuration the resource is to HAVE", so an omitted member is CLEARED — including `encryptionConfiguration`, where an update that names none drops the project's `kmsKeyId`/`kmsEncryptionContext`. `UpdateBlueprint` reads the same question the opposite way for the SAME member: `if let Some(config) = input.encryption_configuration` leaves whatever the create (or an earlier update) stored in place, so a caller can never drop a blueprint's KMS binding through the API, while it can drop a project's.

One crate therefore answers "what does an omitted optional member of an @idempotent PUT mean?" two different ways for one identically modelled member (`EncryptionConfiguration`, optional on both requests), and each handler states its own rule in a comment — so the two can only drift further.

## Evidence

Blueprint update KEEPS an omitted `encryptionConfiguration` — `src/ops/update_blueprint.rs:168-180`:
```
        // `schema` is @required, so it always replaces the stored one; every other
        // member replaces only what the request names. `creationTime` never moves.
...
        if let Some(config) = input.encryption_configuration {
            record.kms_key_id = Some(config.kms_key_id);
            record.kms_encryption_context = config.kms_encryption_context;
        }
```
Project update CLEARS it — `src/ops/update_data_automation_project.rs:197-212`:
```
        // This is an `@idempotent` PUT over the project's configuration, with
        // `standardOutputConfiguration` modelled `@required`: the request carries the
        // configuration the project is to HAVE, so every configuration member takes
        // exactly the value the request carries and one the request omits is cleared.
...
        let (kms_key_id, kms_encryption_context) = match input.encryption_configuration {
            Some(config) => (Some(config.kms_key_id), config.kms_encryption_context),
            None => (None, None),
        };
        record.kms_key_id = kms_key_id;
```
Library update states the same clearing rule for its own optional member — `src/ops/update_data_automation_library.rs:195-203`:
```
        // This is an `@idempotent` PUT over the library's description, the one member
        // of the library this request carries: the description takes exactly the value
        // the request carries, and a request that omits it clears the description.
...
        record.library_description = input.library_description;
```
The member is modelled the same on both requests: `OPERATIONS.md:115` (`UpdateBlueprint` … `encryptionConfiguration` (EncryptionConfiguration)) and `OPERATIONS.md:219` (`UpdateDataAutomationProject` … `encryptionConfiguration` (EncryptionConfiguration)) — optional in both.
Test coverage: the project rule is pinned by `tests/all/data_automation_project_update.rs:413-423` ("kmsKeyId must follow the update's encryptionConfiguration"); no blueprint test sends `encryptionConfiguration` to `UpdateBlueprint` at all (`grep encryptionConfiguration tests/all/blueprint_*.rs` matches only the optimization suite), so nothing pins the retaining branch.

## Steps to Reproduce

1. `PUT /blueprints/` with `blueprintName`, `type`, `schema` and `encryptionConfiguration={"kmsKeyId":"arn:aws:kms:us-east-1:000000000000:key/abcd-1234"}` — note the `kmsKeyId` the create reports.
2. `PUT /blueprints/{blueprintArn}/` with only `schema` (no `encryptionConfiguration`).
3. `POST /blueprints/{blueprintArn}/` — `kmsKeyId` is still the created one: the blueprint's KMS binding cannot be dropped.
4. Do the same for a project: `PUT /data-automation-projects/` with `encryptionConfiguration`, then `PUT /data-automation-projects/{projectArn}/` with only `standardOutputConfiguration`, then read it back — `kmsKeyId` is gone. One crate, one member, two rules.
