Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistry#AgentRegistry
Issue-Commit: 17a84906390594f7e96f127a55e0b404f0025cf9

# BatchGetDiscoverableRegistryRecord answers 200 with an artifact that carries no downloadUrl, a shape the operation's own doc excludes

_Filed: 2026-12-10T04:26:32Z_
_Operation: BatchGetDiscoverableRegistryRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `17a84906390594f7e96f127a55e0b404f0025cf9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A batch-get of a record that has a skill package returns `artifact` with `sha256` only: `downloadUrl` is hardcoded `None` in the one place the discovery surface builds that structure (`RegistryRecord::artifact`). The operation's modelled documentation states two things about this member, and the handler honours neither: the artifact it returns CONTAINS a download URL, and where a download URL cannot be produced the documented outcome is that the whole request fails. The emulator instead takes a third path the model's prose does not admit — a 200 answer whose `artifact` is present but carries no download location.

The crate's own comment admits the omission and justifies it by the emulator serving no location the archive's bytes can be fetched from. That is precisely the circumstance the operation doc legislates for ("If the registry can't create a download URL for a package, the whole request fails"), so the stated reason does not cover the behaviour: the model names what happens when no URL can be created, and it is not "return the artifact without one".

The existing test that pins the current answer pins it with that same capability-based reason, so it does not settle the contradiction either.

## Evidence

Model, `smithy_query(query="doc", shape="BatchGetDiscoverableRegistryRecord")`:
  "For each skill record that has a skill package, the operation also returns `artifact`. It contains a short-lived download URL and a SHA-256 checksum for the package of the record's latest approved revision. If the registry can't create a download URL for a package, the whole request fails."

Model, `RegistryRecordSummary$artifact` (`smithy_query(query="shape", shape="RegistryRecordSummary")`):
  "The skill package of the record's latest approved revision, as the package's SHA-256 checksum and a download URL that is valid for up to 5 minutes. Only `BatchGetDiscoverableRegistryRecord` returns this member…"

Handler, services/service-com-amazonaws-agentregistry-agentregistry/src/ops/batch_get_discoverable_registry_record.rs:201:
  "Some(record) => registry_records.push(record.batch_get_summary()),"

What that summary carries, services/service-com-amazonaws-agentregistry-agentregistry/src/state.rs:484-491:
  "pub fn artifact(&self) -> Option<RegistryRecordArtifactDownload> {
        self.artifact_sha256
            .as_ref()
            .map(|sha256| RegistryRecordArtifactDownload {
                sha256: Some(sha256.clone()),
                download_url: None,
            })"

The comment admitting the gap, services/service-com-amazonaws-agentregistry-agentregistry/src/state.rs:479-483:
  "`downloadUrl` is left absent: it is \"a presigned Amazon S3 URL that downloads the package\", and nothing in this emulator serves a location the archive's bytes can be fetched from, so a read claims no download it cannot honour."

Test coverage of the CURRENT answer (the behaviour pinned, and the reason given), services/service-com-amazonaws-agentregistry-agentregistry/tests/all/owner_store_is_the_discovery_surface.rs:1476-1486:
  "// \"Responses never include the package bytes\", and this emulator serves no
            // location the archive can be fetched from, so it claims no download URL.
            Some(_) => assert_eq!(
                (
                    artifact[\"downloadUrl\"].clone(),
                    artifact[\"content\"].clone(),
                ),
                (Value::Null, Value::Null),"

## Steps to Reproduce

1. Create a registry through the control plane and create a registry record with a skill package (`artifact` upload), then submit and approve it so the discovery surface serves it (as tests/all/owner_store_is_the_discovery_surface.rs does with `create_packaged_record`).
2. POST /discoverable-records-batch with `entries` = [{ registryId: <the registry>, recordIds: [<the record id>] }].
3. Read `registryRecords[0].artifact` in the 200 response: it carries `sha256` and no `downloadUrl`.
4. Compare with the operation's modelled doc, which states the returned artifact "contains a short-lived download URL and a SHA-256 checksum" and that "[i]f the registry can't create a download URL for a package, the whole request fails" — neither of the two documented outcomes is what the handler produced.
