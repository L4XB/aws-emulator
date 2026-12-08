Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mgn__s3.exported-inventory-reimport-updates-application-in-place
Issue-Key: mgn__s3.exported-inventory-reimport-updates-application-in-place|run#27|KeyError|assert (row["mgn:app:id"], row["mgn:wave:id"], row["mgn:wave:name"]) == (
Issue-Commit: 14d1d9f515e794d08e961e894b700c4cebba0d79

# mgn StartExport's inventory sheet omits the identity columns (mgn:app:id, mgn:wave:id, mgn:account-id, mgn:region), so an exported row cannot be re-imported onto the same application

> _Note: this issue was identified against the code base at commit `14d1d9f515e794d08e961e894b700c4cebba0d79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExport

## Description
One net-new root cause, grounded in one failing check. It was not marked ALREADY FILED or OWNED by the replay report. Adjacent issues that do NOT carry this replay key, named only so a fixer can see the family: the fixed 20261127T193651Z-mgn-s3-2-net-new-causes-startimport-is.md (StartImport was a 501 stub) and the fixed 20261206T195435Z-mgn-s3-mgn-startexport-omits-s3bucketowner-from-the-exporttask-when.md (s3BucketOwner defaulting) — both of those now hold; the export TASK is accepted, settles SUCCEEDED and reports no errors, and the object is written. What diverges is the CONTENT of the written sheet.

Cause 1 of 1: the exported inventory sheet carries only the five descriptive columns and none of the identity columns AWS's import/export template publishes, so the row cannot be edited and re-imported onto the entity it was exported from. Failing check: mgn__s3.exported-inventory-reimport-updates-application-in-place.

AWS: recorded behavior only — Smithy com.amazonaws.mgn#StartExport (POST /StartExport, 202, output ExportTask; errors ServiceQuotaExceededException 402, UninitializedAccountException 400, ValidationException 400) models the task, not the CSV layout. The recording shows the delivered object is the Application Migration Service import/export template, whose header row carries, besides the descriptive columns, the IDENTITY columns of each exported entity: mgn:app:id (the applicationID CreateApplication minted), mgn:wave:id (the waveID of the wave the application is associated with), mgn:wave:name, plus mgn:account-id and mgn:region naming the account and Region the plan was exported from. Those identity columns are what make the export/import pair idempotent: StartImport of a row that carries mgn:app:id MODIFIES that application (ImportTaskSummary.applications createdCount 0, modifiedCount 1) and leaves it in its wave, instead of creating a second application with the same name. The column names are the template's fixed text; their values come from state (the minted ids, the caller's account, the request's Region).

Emulator: the sheet the export writes has exactly five columns — mgn:wave:name, mgn:wave:description, mgn:app:name, mgn:app:description, mgn:server:id (services/service-com-amazonaws-mgn-applicationmigrationservice/src/state/import_sheet.rs SHEET_COLUMNS and heading_of, rendered by src/state/export_sheet.rs::write_sheet). No id, account or Region column exists in the enum at all, so the exported row for the application is found by name but reading mgn:app:id raises KeyError and the check stops there. Everything downstream is therefore unreachable: a re-import of that row can only match by name, so the (createdCount, modifiedCount) == (0, 1) in-place-update contract, the preservation of the application's waveID and the "exactly one application still carries the name" invariant cannot hold.

Why: the export is AWS's supported way to take the migration plan out, edit it in a spreadsheet and put it back. Without the identity columns a client that round-trips its plan either duplicates every application and wave on re-import or has to re-key the rows by name by hand; wave membership is lost, and any tooling built on the published template (which reads mgn:app:id / mgn:wave:id) breaks against the emulator while working on AWS.

Fix: the mgn export/import sheet template — the SheetColumn set and heading_of/column_of in the service's state module, plus the row projection the export store hands to write_sheet (export_sheet_rows), must carry the identity columns (application id, wave id, account id, Region) and the importer must prefer the id columns over the name when placing a row, so a row exported with an id modifies that entity in place.

Traces: mgn__s3.exported-inventory-reimport-updates-application-in-place (replay report, service heading mgn__s3).

## Evidence
Failing check (verdict: error): mgn__s3.exported-inventory-reimport-updates-application-in-place
  File "run.py", line 461, in <lambda>
  File "check_mgn__s3_exported_inventory_reimport_updates_application_in_place.py", line 107, in run
  assert (row["mgn:app:id"], row["mgn:wave:id"], row["mgn:wave:name"]) == (
  KeyError: 'mgn:app:id'

The check got that far, so these all held: StartExport was accepted, exportTask.s3BucketOwner == the caller's account, the task settled SUCCEEDED, ListExportErrors was empty, the object export/plan.csv was readable, and exactly one CSV row had mgn:app:name == the created application's name. The KeyError is the header row having no mgn:app:id column.

Expected header columns (the published import/export template, per the recording): mgn:wave:id, mgn:wave:name, mgn:wave:description, mgn:app:id, mgn:app:name, mgn:app:description, mgn:account-id, mgn:region (plus the source-server columns).
Actual header columns written by the emulator (services/service-com-amazonaws-mgn-applicationmigrationservice/src/state/import_sheet.rs:63-91, rendered at src/state/export_sheet.rs:24-35): mgn:wave:name, mgn:wave:description, mgn:app:name, mgn:app:description, mgn:server:id — no id, account-id or region column exists.

Unreachable because of the above, and therefore unverified: StartImport of the edited row must settle SUCCEEDED with summary.applications (createdCount, modifiedCount) == (0, 1), ListImportErrors empty, ListApplications by id showing description "after" and waveID unchanged, and exactly one application carrying the exported name.

## Steps to Reproduce
Boot the emulator and replay mgn__s3.exported-inventory-reimport-updates-application-in-place from suite simparity-behavioral-aws-v1, or by hand:
1. s3:CreateBucket(<bucket>) in the Region under test.
2. mgn:CreateWave(name=<wave>) -> waveID; mgn:CreateApplication(name=<app>, description="before") -> applicationID; mgn:AssociateApplications(waveID, [applicationID]).
3. mgn:StartExport(s3Bucket=<bucket>, s3Key="export/plan.csv") and poll ListExports until the task is SUCCEEDED; ListExportErrors must be empty.
4. s3:GetObject(<bucket>, "export/plan.csv") and parse the CSV header. AWS: the header names mgn:app:id, mgn:wave:id, mgn:wave:name, mgn:account-id and mgn:region, and the application's row carries the minted applicationID, its waveID, the wave name, description "before", the caller's account id and the Region. Emulator: those columns are absent entirely (only the five name/description/server-id columns exist), so reading mgn:app:id fails.
5. Rewrite that row with mgn:app:description = "after", PutObject it as "import/plan.csv", and mgn:StartImport(s3BucketSource={s3Bucket,s3Key}). Poll ListImports to SUCCEEDED and expect summary.applications (createdCount, modifiedCount) == (0, 1), ListImportErrors empty, ListApplications(filters={applicationIDs:[applicationID]}) reporting description "after" with waveID unchanged, and only one application carrying the name.
