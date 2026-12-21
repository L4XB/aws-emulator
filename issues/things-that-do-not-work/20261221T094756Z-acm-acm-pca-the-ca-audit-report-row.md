Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm
Issue-Key: acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm|run#37|AssertionError|assert "requestedByServicePrincipal" not in original_row, (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 7ea3b00dab285ac3e1459646dbc0eb7b8a90d86d

# acm__acm-pca: the CA audit-report row for an ACM certificate's FIRST issuance names requestedByServicePrincipal acm.amazonaws.com, which AWS states only for the renewal reissuance

> _Note: this issue was identified against the code base at commit `7ea3b00dab285ac3e1459646dbc0eb7b8a90d86d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthorityAuditReport

## Description
Cause 1 of 1: requester attribution is over-applied - every certificate ACM obtains through a private CA is attributed to acm.amazonaws.com, where AWS attributes only the reissuance ACM performs on renewal.

Related open issue: 20261216T212303Z-acm-acm-pca-acm-requested-renewals-carry-no.md. Its cause 1 was the opposite half of this contract (the RENEWAL row carried no requestedByServicePrincipal); that half now passes - the renewal row reads acm.amazonaws.com and its certificateArn is under <caArn>/certificate/. This is the net-new, separate half the same check now fails on, and that open issue does not cover it.

AWS:      Recorded behavior only (documented at privateca/latest/userguide/PcaAuditReport.html; the audit report body is not in the Smithy model - CreateCertificateAuthorityAuditReport models only AuditReportId and S3Key). After ACM RequestCertificate against a private CA reaches ISSUED, ExportCertificate, RenewalEligibility ELIGIBLE and RenewCertificate with RenewalSummary.RenewalStatus SUCCESS, the JSON audit report rows read: the row for the REISSUED serial carries requestedByServicePrincipal = "acm.amazonaws.com"; the row for the FIRST issuance of that same certificate carries NO requestedByServicePrincipal key at all; and the CA's own self-signed certificate row carries none either. The key's presence is what distinguishes the issuance a service asked the CA for on renewal from the issuances it did not.

Emulator: the row for the first issuance's serial also carries requestedByServicePrincipal = "acm.amazonaws.com". The row projection states the column for any certificate whose record holds a requester, and the ACM issuance path records acm.amazonaws.com for the original RequestCertificate issuance as well as the renewal reissuance (ManagedIssuanceRequest.requested_by_service_principal, services/service-com-amazonaws-acmpca-acmprivateca/src/state/managed_issuance.rs lines 113-124; consumed by the row projection in src/state/audit_reports.rs lines 176-180 and 248-255).

Why:      The audit report is the record of who asked the CA to use its private key. A client auditing which certificates ACM reissued on the account's behalf - the whole point of the column - cannot tell a renewal reissuance from the original issuance, because every ACM-held private certificate looks service-requested. Any reconciliation that counts ACM-attributed rows over-counts by one row per certificate.

Fix:      The requester attribution the ACM private-certificate issuance path supplies to the CA (the requested_by_service_principal it passes on issuance), so the service principal is recorded only for the reissuance ACM performs on RenewCertificate and not for the issuance that serves the caller's own RequestCertificate. The acm-pca audit-report row projection already states the column only when the record holds one, so no change is needed there.

Traces:   acm__acm-pca.acm-renewal-listed-in-ca-audit-report-as-requested-by-acm.

## Evidence
Expected (recorded): the audit-report row whose serial is the FIRST issuance's serial contains no 'requestedByServicePrincipal' key, while the row for the renewed serial has requestedByServicePrincipal == 'acm.amazonaws.com'.
Actual: AssertionError: the first issuance row names a requester: 'acm.amazonaws.com' (raised by `assert "requestedByServicePrincipal" not in original_row`). The renewal row and the CA's own row assertions before it now pass, so the only divergence is the extra attribution on the original issuance row.

## Steps to Reproduce
1. Create and activate a self-signed ROOT private CA; CreatePermission for acm.amazonaws.com with the renewal actions.
2. acm RequestCertificate(DomainName=<d>, ValidationMethod=DNS, CertificateAuthorityArn=<ca arn>); wait for Status ISSUED and note Serial.
3. acm ExportCertificate, wait for RenewalEligibility ELIGIBLE, acm RenewCertificate, wait for RenewalSummary.RenewalStatus SUCCESS and note the new Serial.
4. CreateCertificateAuthorityAuditReport(CertificateAuthorityArn=<ca arn>, S3BucketName=<granted bucket>, AuditReportResponseFormat='JSON'); wait for SUCCESS and GetObject the S3Key.
5. Index the rows by serial: the renewed serial's row correctly carries requestedByServicePrincipal 'acm.amazonaws.com'; the original serial's row carries it too, where AWS omits the key.
Replay: the check id in trace_ids.
