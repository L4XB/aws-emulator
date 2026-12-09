Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-update-document-content-refusals
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-update-document-content-refusals ssm-change-calendar-default-closed-weekly-recurrence ssm-document-display-name-character-grammar ssm-update-document-default-version-schema-1-2-refusals
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|UpdateDocument|2xx->2xx|$.DocumentDescription.DocumentVersion
Issue-Key: ssm|UpdateDocument|2xx->2xx|$.DocumentDescription.LatestVersion
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.Description
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.DisplayName
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.DocumentVersion
Issue-Key: ssm|DescribeDocument|2xx->2xx|$.Document.LatestVersion
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[*]
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.NextToken
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[*].DocumentVersion
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[*].IsDefaultVersion
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM document versions and metadata diverge: refused updates still mint versions

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateDocument

## Description
Seven net-new causes in SSM document state: version numbers run ahead of AWS's because refused updates still create versions, the default-version flag lands on the wrong version, and two document metadata members are not persisted.

Cause 1 of 7: a successful UpdateDocument reports a version number inflated by the updates AWS refused.
AWS: Smithy: UpdateDocument returns DocumentDescription with DocumentVersion/LatestVersion. A version is minted only by an accepted update, so after one accepted update of a one-version document the response carries DocumentVersion '2' and LatestVersion '2'.
Emulator: DocumentVersion '4' and LatestVersion '4' - the two refused updates in the same fixture each consumed a version number.
Why: every client-visible version identifier is wrong, so document pinning (DocumentVersion: '2'), rollbacks and version listings all address the wrong body.
Fix: the UpdateDocument handler's version allocation (allocate a version only after content validation passes; see the validation bundle for the refusals it must perform first).
Traces: ssm-update-document-content-refusals#task#7

Cause 2 of 7: DescribeDocument reports the inflated version.
AWS: recorded DocumentVersion '2' and LatestVersion '2' for the same document.
Emulator: '4' and '4'.
Why: the read path confirms the state defect, so a client that resolves $LATEST gets a version AWS does not have.
Fix: document state (consequence of Cause 1; this is its read-path verification).
Traces: ssm-update-document-content-refusals#task#8

Cause 3 of 7: ListDocumentVersions lists versions AWS never created and paginates them.
AWS: recorded two entries - DocumentVersion '2' (IsDefaultVersion false) and '1' (IsDefaultVersion true) - and NO NextToken.
Emulator: entries for versions '4' and '3' (neither default) and NextToken '2', i.e. extra versions plus an unexpected continuation token.
Why: the version history is fabricated; a client walking it pages through bodies that never existed and never sees the default version.
Fix: document version state and the ListDocumentVersions pagination (no token when the page is complete).
Traces: ssm-update-document-content-refusals#task#10

Cause 4 of 7: a refused UpdateDocument on a schema-1.2 document still raises LatestVersion.
AWS: recorded DescribeDocument LatestVersion '1' - the update was refused, so no version was added.
Emulator: LatestVersion '2'.
Why: a document AWS leaves untouched is mutated by a request it rejected.
Fix: the UpdateDocument handler (refusals must be side-effect free).
Traces: ssm-update-document-default-version-schema-1-2-refusals#task#6

Cause 5 of 7: the default-version flag follows the fabricated version.
AWS: recorded a single DocumentVersions entry with DocumentVersion '1' and IsDefaultVersion true.
Emulator: DocumentVersions[0] is version '2' with IsDefaultVersion false, and an extra entry for version '1'.
Why: no version is reported as default, so $DEFAULT resolution and any client that selects the default version break.
Fix: document version state - the default marker must stay on the version the service actually serves.
Traces: ssm-update-document-default-version-schema-1-2-refusals#task#7

Cause 6 of 7: DescribeDocument omits the document Description.
AWS: recorded Document.Description 'weekly change window' - the description supplied at CreateDocument (for a Change Calendar document, from the document content/request).
Emulator: the Description member is absent.
Why: a client reading a document's metadata loses a field it wrote; UIs and inventories show an unnamed document.
Fix: CreateDocument/DescribeDocument state and serializer (persist and return Description).
Traces: ssm-change-calendar-default-closed-weekly-recurrence#task#2

Cause 7 of 7: DescribeDocument serves a stale DisplayName after an update.
AWS: recorded Document.DisplayName 'Ops_Team: nightly/report-v2.0' - the value set by the most recent accepted UpdateDocument.
Emulator: the DisplayName from an earlier update ('Rapport quotidien ete'), i.e. the accepted rename is not reflected.
Why: renames appear to succeed but are not observable, so clients see the wrong display name indefinitely.
Fix: the UpdateDocument handler's DisplayName write to document state (and the DescribeDocument read of it).
Traces: ssm-document-display-name-character-grammar#task#9

## Evidence
Replay of simparity-wire-aws-v1, expected -> actual:
1. UpdateDocument: DocumentVersion/LatestVersion '2'/'2' -> '4'/'4'.
2. DescribeDocument: '2'/'2' -> '4'/'4'.
3. ListDocumentVersions: entries ['2' (default false), '1' (default true)], no NextToken -> entries ['4','3'] plus NextToken '2'.
4. DescribeDocument: LatestVersion '1' -> '2'.
5. ListDocumentVersions: DocumentVersion '1' / IsDefaultVersion true, single entry -> DocumentVersion '2' / IsDefaultVersion false plus an extra entry for '1'.
6. DescribeDocument: Document.Description 'weekly change window' -> missing.
7. DescribeDocument: Document.DisplayName 'Ops_Team: nightly/report-v2.0' -> 'Rapport quotidien ete'.

## Steps to Reproduce
Replay the corpus and inspect ssm-update-document-content-refusals#task#7, #task#8 and #task#10, ssm-update-document-default-version-schema-1-2-refusals#task#6 and #task#7, ssm-change-calendar-default-closed-weekly-recurrence#task#2, ssm-document-display-name-character-grammar#task#9.
