Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-catalog-list-document-versions
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-catalog-list-document-versions
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-RunPatchBaseline"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-InstallWindowsUpdates"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-ApplyAnsiblePlaybooks"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-StartEC2Instance"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-UpdateLinuxAmi"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-PatchInstanceWithRollback"].CreatedDate
Issue-Key: ssm|ListDocumentVersions|2xx->2xx|$.DocumentVersions[Name="AWS-RunInspecChecks"].CreatedDate
Issue-Commit: bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445

# SSM managed documents all report one placeholder CreatedDate in ListDocumentVersions

> _Note: this issue was identified against the code base at commit `bded7c6a3c1575fa4ffa2c2a45a6aecfea1e7445`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDocumentVersions

## Description
One root cause observed on seven document-version clusters: every AWS-managed (AWS-*) document version is served with the same hard-coded CreatedDate instead of a per-document publication timestamp.

AWS: recorded behavior only - ListDocumentVersions for an AWS-managed document returns a CreatedDate that is that document version's own publication time, so different managed documents have different CreatedDate values (the recording shows a distinct value per document; the exact instant is environment-specific and is NOT the requirement).
Emulator: every AWS-managed document version reports the same constant epoch 1451606400 (2016-01-01T00:00:00Z); one document (AWS-ApplyAnsiblePlaybooks) reports a second shared constant. The requirement that diverges is the per-document distinctness and plausibility of CreatedDate, not any particular value.
Why: a client that sorts or filters managed documents by creation date, or caches on it, sees one indistinguishable timestamp for the whole catalog; a date in 2016 for documents published later is also implausible for any freshness check.
Fix: the seeded managed-document catalog (state) - carry a per-document/per-version CreatedDate rather than a single placeholder constant, and serve it from ListDocumentVersions.

Cause 1 of 7: AWS-RunPatchBaseline - ssm-catalog-list-document-versions#task#5.
Cause 2 of 7: AWS-InstallWindowsUpdates - ssm-catalog-list-document-versions#task#6.
Cause 3 of 7: AWS-ApplyAnsiblePlaybooks - ssm-catalog-list-document-versions#task#9.
Cause 4 of 7: AWS-StartEC2Instance - ssm-catalog-list-document-versions#task#12.
Cause 5 of 7: AWS-UpdateLinuxAmi - ssm-catalog-list-document-versions#task#15.
Cause 6 of 7: AWS-PatchInstanceWithRollback - ssm-catalog-list-document-versions#task#19.
Cause 7 of 7: AWS-RunInspecChecks - ssm-catalog-list-document-versions#task#20.
Each of the seven is a separate replay cluster and each must be re-replayed after the catalog carries per-document dates.

## Evidence
Replay of simparity-wire-aws-v1, all at a matching 200: $.DocumentVersions[Name="AWS-RunPatchBaseline"].CreatedDate expected 1786631569.844, got 1451606400; AWS-InstallWindowsUpdates expected 1781017685.843, got 1451606400; AWS-ApplyAnsiblePlaybooks expected 1758834443.39, got 1568312907.315; AWS-StartEC2Instance expected 1782421644.712, got 1451606400; AWS-UpdateLinuxAmi expected 1775747623.945, got 1451606400; AWS-PatchInstanceWithRollback expected 1761232679.723, got 1451606400; AWS-RunInspecChecks expected 1758834488.387, got 1451606400. The recorded instants differ per document; the emulator's are one shared constant.

## Steps to Reproduce
Replay the corpus and inspect ssm-catalog-list-document-versions at steps task#5, task#6, task#9, task#12, task#15, task#19 and task#20: each ListDocumentVersions call on a different AWS-managed document returns the same CreatedDate.
