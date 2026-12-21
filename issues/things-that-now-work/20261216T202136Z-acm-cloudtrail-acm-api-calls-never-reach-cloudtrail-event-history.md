Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudtrail.import-certificate-event-withholds-the-private-key acm__cloudtrail.get-certificate-event-names-the-requested-certificate-arn acm__cloudtrail.get-certificate-of-a-deleted-certificate-rejected-and-trail-records-no-body acm__cloudtrail.export-certificate-of-an-imported-certificate-rejected-and-trail-hides-passphrase
Issue-Key: acm__cloudtrail.import-certificate-event-withholds-the-private-key|_await_import#12|AssertionError|raise AssertionError(f"no ImportCertificate record for the new ARN within {budget:.0f}s")
Issue-Key: acm__cloudtrail.get-certificate-event-names-the-requested-certificate-arn|_await_events#12|AssertionError|raise AssertionError(
Issue-Key: acm__cloudtrail.get-certificate-of-a-deleted-certificate-rejected-and-trail-records-no-body|_until_both#18|AssertionError|raise AssertionError(
Issue-Key: acm__cloudtrail.export-certificate-of-an-imported-certificate-rejected-and-trail-hides-passphrase|_first_export_record#16|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# ACM API calls never reach CloudTrail event history

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: no ACM management event (served or refused) is ever recorded in CloudTrail event history, so LookupEvents returns nothing for ImportCertificate, GetCertificate or ExportCertificate.

AWS: ACM is a CloudTrail-supported service; every ACM control-plane call is written to event history within a few minutes and is retrievable with LookupEvents by ResourceName/EventName, carrying eventSource acm.amazonaws.com, the certificate ARN in requestParameters/resources, errorCode on refused calls, and with the secret material (the private key of ImportCertificate, the passphrase of ExportCertificate, the certificate body of GetCertificate) withheld from the record. Smithy: cloudtrail LookupEvents returns Events for the last 90 days; the model does not state which sources are recorded, so the recorded behavior of the four checks is the reference.

Emulator: event history holds no ACM record at all. Every one of the four checks polls LookupEvents for up to 30s and finds zero records (0 served and 0 refused GetCertificate records; no ImportCertificate record for the new ARN; the refused ExportCertificate is absent). The underlying ACM calls themselves succeed/refuse as expected — only the audit record is missing.

Why: a client cannot audit certificate handling. Any workflow that proves "the private key never appears in the audit log", or that reacts to a certificate event, gets an empty event history and either hangs on a poll or concludes nothing happened.

Fix: the CloudTrail event-history recorder/state — ACM operations must emit management events into the same store LookupEvents reads, with eventSource acm.amazonaws.com, the certificate ARN, the error fields of refused calls and the sensitive members withheld.

Traces: the four acm__cloudtrail checks listed in trace_ids. Similar open issues name other sources (20261029T173328Z-cloudtrail-records-and-delivers-no-audit-record-for.md, 20261031T171713Z-cloudtrail-audit-records-are-attributed-to-the-ambient.md) but neither covers ACM.

## Evidence
Expected: a LookupEvents poll finds one ImportCertificate record for the new ARN, one served and one refused GetCertificate record, and the refused ExportCertificate record.
Actual: AssertionError "no ImportCertificate record for the new ARN within 30s"; "after 30s event history held 0 served and 0 refused GetCertificate record(s) for the certificate, expected one of each"; "no GetCertificate record naming the certificate reached CloudTrail event history within 30s"; "the refused ExportCertificate was not in CloudTrail event history after 30s".

## Steps to Reproduce
1. Import a certificate with acm ImportCertificate, then call GetCertificate on it and ExportCertificate (refused for an imported certificate).
2. Poll cloudtrail LookupEvents with LookupAttributes EventName=ImportCertificate/GetCertificate/ExportCertificate (or ResourceName=<certificate ARN>).
3. Observe that no record ever appears.
