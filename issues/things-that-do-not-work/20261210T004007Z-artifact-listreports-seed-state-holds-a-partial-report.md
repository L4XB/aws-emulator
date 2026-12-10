Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-catalog-list-reports
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-ACMviMe3x6fbaA9b:3"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Cd8YrsCXl2dESBcz:2"].series
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].acceptanceType
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].description
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-Ci1od57vfDdFobb2:1"].series
Issue-Related: 20261208T093627Z-artifact-listreports-body-diverges-from-the-recorded-catalog.md
Issue-Related: 20261208T162740Z-artifact-listreports-catalog-body-absent-reportsummary-entries-plus.md
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: e0b39d421e2619d67aa533ff68afd48d43166d3e

# artifact ListReports seed state holds a partial report catalog and re-authored ReportSummary members (1 cause)

> _Note: this issue was identified against the code base at commit `e0b39d421e2619d67aa533ff68afd48d43166d3e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
Cause 1 of 1: artifact ListReports answers HTTP 200, but the `reports` list in the success body is neither a complete nor a member-accurate projection of the AWS Artifact report catalog. Whole ReportSummary entries that AWS returns are absent from the exhausted listing, and for the entries the emulator does serve, server-owned members (description, name, series, acceptanceType, periodStart, periodEnd) carry emulator-authored values instead of the catalog's values for that report id+version.

AWS: Smithy com.amazonaws.artifact#ListReports — http {method: GET, uri: /v1/report/list, code: 200}, readonly, input ListReportsRequest {maxResults @httpQuery maxResults @range 1..300, nextToken @httpQuery nextToken @length 1..2048}, output ListReportsResponse {reports: ReportsList<ReportSummary>, nextToken @length 1..2048}, paginated {items: reports, pageSize: maxResults, inputToken/outputToken: nextToken}; modeled errors AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, ValidationException 400 — none applies, the call legitimately succeeds with 200 and no error code. Smithy com.amazonaws.artifact#ReportSummary — id: ReportId @pattern ^report-[a-zA-Z0-9]{16}$; name/series/category/companyName/productName: ShortStringAttribute @length 1..256 @pattern ^[a-zA-Z0-9_\-\s]*$; description and arn: LongStringAttribute @length 1..2048 @pattern ^[^<>]*$; version: VersionAttribute @range min 1 (long); state: PublishedState enum {PUBLISHED, UNPUBLISHED}; acceptanceType: AcceptanceType enum {PASSTHROUGH, EXPLICIT}; periodStart/periodEnd: TimestampAttribute @timestampFormat date-time. The catalog's CONTENTS are recorded behavior only: the recorded 200 enumerates the published AWS Artifact reports, one ReportSummary per report id+version, and for a given report arn every member of that summary is a fixed, service-owned value. The requirement is general — AWS serves the WHOLE catalog across the paginated result (an arn present in the catalog appears once pagination is exhausted, rather than being silently dropped), and each summary's members are that id+version's catalog values. Because both sides answer 200 with no error, there is no status, error code or error message in divergence here; the requirement at issue is the success body.

Emulator: the same GET answers 200, and the replay reports two kinds of body divergence inside that one response. (a) Recorded ReportSummary entries are missing outright: $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"] and $.reports[arn="arn:aws:artifact:us-east-1::report/report-6V7DLoWXc5DU5VeM:2"] are reported as `missing (expected {...}, got None)`, and the cluster's divergence key names several hundred further arns in the same state (report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:11, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30, ...). No error and no further page is offered, so the listing is a silently truncated subset of the catalog. (b) For arns it does serve, members disagree: $.reports[arn="...report-CKWRe4CwVxUEA8yg:2"].description is value_mismatch — the emulator serves its own prose summary of the report rather than the catalog description for that report id+version; $.reports[arn="...report-073F0fUCdVVNKJrF:3"].periodStart and .periodEnd; $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].name and .periodStart; and the full member sets .acceptanceType/.description/.name/.periodStart/.series for report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2 and report-Ci1od57vfDdFobb2:1. No single run's literal string is the requirement; the per-report catalog value is, with name/series/category per ShortStringAttribute, description per LongStringAttribute, acceptanceType a modeled AcceptanceType value, and periodStart/periodEnd that report's coverage instants serialized per @timestampFormat date-time.

Why: a client that lists the Artifact catalog to locate a compliance report cannot find it and is told nothing is wrong — the response is a successful 200 with no nextToken left to follow, so the client concludes the report does not exist. Compliance tooling chains ListReports -> GetTermForReport -> GetReport keyed by the arn/id+version discovered in the listing, so every downstream call for an absent arn is unreachable. For entries that are served, a client that matches a report by name or description, filters on the coverage period (periodStart/periodEnd), or branches on acceptanceType (PASSTHROUGH vs EXPLICIT click-through term acceptance) selects the wrong report, rejects a valid one, or skips the term-acceptance step AWS requires; a client that caches these summaries persists a catalog that disagrees with AWS.

Fix: the artifact ListReports handler plus the report-catalog seed state it reads — the full set of ReportSummary records keyed by report id + version must be present and long results paged with nextToken instead of silently shortened — and the ReportSummary projection/serializer for description, name, series, acceptanceType and the date-time serialization of periodStart/periodEnd.

Already-filed issues the replay does NOT report as owning this cluster (the cluster's owned_by is empty and its stub_path is empty): open issues 20261208T162740Z-artifact-listreports-catalog-body-absent-reportsummary-entries-plus.md and 20261208T093627Z-artifact-listreports-body-diverges-from-the-recorded-catalog.md describe the same ListReports catalog-subset/member symptoms, as do the resolved 20261203T075711Z-artifact-listreports-response-diverges-from-the-recorded-report.md, 20261204T193925Z-artifact-listreports-omits-most-published-catalog-entries-and.md and 20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md. The sweep still reports this cluster as unowned and still mismatching on the current checkout, so it is filed here with its own verbatim replay binding; one catalog-seed + ReportSummary-projection fix should close all of them together.

Traces: artifact-catalog-list-reports#task#1 (verdict mismatch, expected_status 200, actual_status 200, divergence key service=artifact|ListReports|status=200->200).

## Evidence
Replay summary: trace_set_id=simparity-wire-aws-v1, emulator_up=true (/__admin/health answered 200 and the data listener accepts), bootstrap_signal=false, fixtures_replayed=11, steps_total=31, steps_passed=29, steps_mismatched=2, steps_blocked=0, steps_errored=0, score_pct=93.5, divergence_count=2.

Replay cluster (this issue): service=artifact, operation=ListReports, fixture_id=artifact-catalog-list-reports, step_key=task#1, verdict=mismatch, expected_status=200, actual_status=200, affected=["artifact-catalog-list-reports#task#1"], affected_count=1, stub_path="", owned_by=[] (confirmed empty — the cluster is unowned).

Expected (recorded AWS 200) vs actual (emulator 200), from the replay detail:
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2"].description: value_mismatch. Expected the catalog description for that report ('This document provides information to financial institutions that are located in Italy and seek to use AWS services. It provides various considerations related to the European Banking Authority's (EBA) Guidelines on outsourcing arrangements and the national discretion for its application to the Italian market according to Circular No. 285 issued by the Bank of Italy on December 17th, 2013 ("Circular 285"), as amended from time to time.'); got an emulator-authored paraphrase ('This document is a user guide for financial institutions supervised under the European Banking Authority guidelines on outsourcing arrangements and the Bank of Italy Circular 285/2013, mapping the requirements those texts place on an outsourcing institution to the AWS services, controls and contractual commitments that address them.'). The requirement is that description reproduce the catalog's description for that report id+version, not that it carry this one recording's bytes.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"]: missing — expected ReportSummary {acceptanceType: PASSTHROUGH, category: 'Alignment Documents', companyName: AWS, id: report-6tWXUYrEgWzLlxAR, name: 'HDS Certification in English', periodStart: <instant>, productName: AWS, series: Healthcare, state: PUBLISHED, version: 9, visibility: PUBLIC}; got None.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-6V7DLoWXc5DU5VeM:2"]: missing — expected ReportSummary {acceptanceType: EXPLICIT, category: 'Certifications and Attestations', companyName: AWS, description: the AWS European Sovereign Cloud SOC 2 Type 1 report description, ...}; got None.
- Several hundred further arns are listed as missing in the cluster's divergence key, e.g. report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:11, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30.
- Member-level mismatches on served reports, per the divergence key: report-073F0fUCdVVNKJrF:3 .periodStart/.periodEnd; report-0QjvdIs6Bsw4uPxb:2 .name/.periodStart; report-ACMviMe3x6fbaA9b:3, report-Cd8YrsCXl2dESBcz:2 and report-Ci1od57vfDdFobb2:1 each with .acceptanceType/.description/.name/.periodStart/.series.

Status/error envelope: expected 200, actual 200; no error code and no error message on either side — the divergence is entirely in the success body.

Model evidence (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): com.amazonaws.artifact#ListReports — http {GET, /v1/report/list, 200}, readonly, paginated {items: reports, pageSize: maxResults @range 1..300, inputToken/outputToken: nextToken @length 1..2048}, errors AccessDeniedException 403 / InternalServerException 500 / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ThrottlingException 429 / ValidationException 400. com.amazonaws.artifact#ReportSummary — id ReportId @pattern ^report-[a-zA-Z0-9]{16}$; name/series/category/companyName/productName ShortStringAttribute @length 1..256 @pattern ^[a-zA-Z0-9_\-\s]*$; description/arn LongStringAttribute @length 1..2048 @pattern ^[^<>]*$; version VersionAttribute @range min 1; state PublishedState enum {PUBLISHED, UNPUBLISHED}; acceptanceType AcceptanceType enum {PASSTHROUGH, EXPLICIT}; periodStart/periodEnd TimestampAttribute @timestampFormat date-time.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it.
2. Replay wire fixture artifact-catalog-list-reports, step task#1 (trace set simparity-wire-aws-v1).
3. The step issues GET /v1/report/list (artifact ListReports) and compares the 200 body against the recorded AWS response.
4. Equivalently by hand: `aws artifact list-reports --endpoint-url <emulator>`, following nextToken until the listing is exhausted, then diff the returned reports against the recorded catalog.
5. Observe (a) recorded arns such as arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9 and .../report-6V7DLoWXc5DU5VeM:2 never appear, even after pagination is exhausted, and (b) for arns that do appear — .../report-CKWRe4CwVxUEA8yg:2, .../report-073F0fUCdVVNKJrF:3, .../report-0QjvdIs6Bsw4uPxb:2, .../report-ACMviMe3x6fbaA9b:3, .../report-Cd8YrsCXl2dESBcz:2, .../report-Ci1od57vfDdFobb2:1 — the description, name, series, acceptanceType and periodStart/periodEnd members differ from the catalog values for that report id+version.
6. Both responses are HTTP 200 with no error code, so the divergence is in the success body only.
