Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-catalog-list-reports
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-catalog-list-reports
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-073F0fUCdVVNKJrF:3"].periodEnd
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-073F0fUCdVVNKJrF:3"].periodStart
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-0QjvdIs6Bsw4uPxb:2"].name
Issue-Key: artifact|ListReports|2xx->2xx|$.reports[arn="arn:aws:artifact:us-east-1::report/report-0QjvdIs6Bsw4uPxb:2"].periodStart
Issue-Related: 20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md
Issue-Related: 20261208T052546Z-artifact-the-listreports-report-catalog-seed-is-incomplete.md
Issue-Commit: e9687976ea31bc9e49d3f092e5ab9d515535e57f

# artifact ListReports serves an incomplete report catalog and wrong per-report name/period members

> _Note: this issue was identified against the code base at commit `e9687976ea31bc9e49d3f092e5ab9d515535e57f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
Cause 1 of 1: artifact ListReports answers HTTP 200, but the ReportSummary list in the body is neither complete nor field-accurate with respect to the AWS Artifact report catalog: whole catalog entries are absent, and for several entries that ARE served the catalog-owned identity/period members disagree.

AWS: ListReports is GET /v1/report/list, success code 200 (Smithy: com.amazonaws.artifact#ListReports — http {method: GET, uri: /v1/report/list, code: 200}, readonly, paginated {items: reports, pageSize: maxResults @range 1..300, inputToken/outputToken: nextToken}; modeled errors AccessDeniedException 403, ValidationException 400, ResourceNotFoundException 404, ServiceQuotaExceededException 402, ThrottlingException 429, InternalServerException 500 — none applies, the call legitimately succeeds). Output is ListReportsResponse { reports: ReportsList<ReportSummary>, nextToken }. Each entry is com.amazonaws.artifact#ReportSummary with id (ReportId @pattern ^report-[a-zA-Z0-9]{16}$), arn (LongStringAttribute @length 1..2048 @pattern ^[^<>]*$), name / series / category / companyName / productName (ShortStringAttribute @length 1..256 @pattern ^[a-zA-Z0-9_\-\s]*$), description (LongStringAttribute @length 1..2048), version (VersionAttribute @range min 1), state (PublishedState enum), acceptanceType (AcceptanceType enum), and periodStart / periodEnd (TimestampAttribute, @timestampFormat date-time — an RFC3339 instant serialized as a JSON string). The catalog's CONTENTS are recorded behavior only: the recorded 200 enumerates the published AWS Artifact reports, one ReportSummary per report id+version, and for a given report arn every member of that summary is a fixed, catalog-owned value. AWS serves the WHOLE catalog across the paginated result — an arn that exists in the catalog appears in the exhausted listing, and its name/series/category/acceptanceType/description/periodStart/periodEnd are the catalog's values for that id+version.

Emulator: the same GET also returns 200 (expected_status 200, actual_status 200 — the envelope matches, the divergence is entirely in the success body), but the body diverges in two ways inside one response. (a) Entries are absent entirely: the replay reports `missing (expected {...}, got None)` for a large set of recorded arns — e.g. arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2, .../report-EoPCqoQjoEEMygkU:1, .../report-6tWXUYrEgWzLlxAR:9 — plus several hundred further arns enumerated in the cluster's divergence key (report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:11, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30, ...). The emulator therefore serves a strict subset of the catalog, with no error and no further page to fetch. (b) For reports it DOES serve, individual members disagree: $.reports[arn=".../report-073F0fUCdVVNKJrF:3"].periodStart and .periodEnd; $.reports[arn=".../report-0QjvdIs6Bsw4uPxb:2"].name and .periodStart; and .acceptanceType, .description, .name, .periodStart, .series for each of $.reports[arn=".../report-ACMviMe3x6fbaA9b:3"], $.reports[arn=".../report-Cd8YrsCXl2dESBcz:2"] and $.reports[arn=".../report-Ci1od57vfDdFobb2:1"]. The requirement is the general one: a report's name, series, category, acceptanceType and description must be the catalog values for that id+version, and periodStart/periodEnd must be that report's coverage-period instants serialized per @timestampFormat date-time. The recording shows millisecond-precision UTC strings of the form <date>T<time>.<millis>Z; the SHAPE and the per-report catalog values are the requirement — no single run's literal timestamp string, id or name is part of it.

Why: a client that lists the Artifact catalog to locate a compliance report cannot find it, and nothing in the response says so — the call is a successful 200 with no nextToken left to follow, so the client concludes the report does not exist. Compliance tooling drives ListReports -> GetTermForReport -> GetReport keyed by the arn (or id+version) it discovered from the listing, so every downstream call for a missing arn is unreachable. For the entries that ARE served, a client that matches on name/series or filters on the coverage period (periodStart/periodEnd) selects the wrong report or rejects a valid one, and a client that caches the summary persists a catalog that disagrees with AWS.

Fix: the artifact ListReports handler plus the report-catalog seed state it reads — the full set of ReportSummary records keyed by report id + version must be present, and a long result must be paged with nextToken rather than silently shortened — and the ReportSummary serializer for name/series/category/acceptanceType/description and for the date-time serialization of periodStart/periodEnd.

Already-open issues that the replay does NOT report as owning this cluster (owned_by is empty and stub_path is empty for it): 20261208T052546Z-artifact-the-listreports-report-catalog-seed-is-incomplete.md, 20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md and 20261207T120041Z-artifact-listreports-does-not-reproduce-the-recorded-report.md describe closely related ListReports catalog-subset / timestamp / member symptoms. None of them is reported by the sweep as carrying this cluster's replay key, so the divergence is filed here with its own binding; a fixer should close them together if one catalog-seed + serializer fix covers all of them.

Traces: artifact-catalog-list-reports#task#1 (verdict mismatch, expected_status 200, actual_status 200, divergence key service=artifact|ListReports|status=200->200).

## Evidence
Replay cluster: service=artifact, operation=ListReports, fixture_id=artifact-catalog-list-reports, step_key=task#1, verdict=mismatch, expected_status=200, actual_status=200, affected=[artifact-catalog-list-reports#task#1], affected_count=1, stub_path="", owned_by=[].

Expected (recorded AWS 200) vs actual (emulator 200), from the replay detail:
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2"]: missing — expected ReportSummary {acceptanceType: PASSTHROUGH, category: 'Alignment Documents', companyName: AWS, id: report-CKWRe4CwVxUEA8yg, name: 'AWS User Guide to the European Banking Authority Guidelines and Bank of Italy's Circular 285/2013', periodStart: 2023-06-01T00:00:00.000Z, productName: AWS, series: 'Laws and Regulations', state: PUBLISHED, version: 2, visibility: PUBLIC}; got None.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-EoPCqoQjoEEMygkU:1"]: missing — expected {acceptanceType: PASSTHROUGH, category: 'Certifications and Attestations', companyName: AWS, id: report-EoPCqoQjoEEMygkU, name: 'Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo', periodStart: 2024-11-01T00:00:00.000Z, productName: AWS, series: ACR, state: PUBLISHED, version: 1, visibility: PUBLIC}; got None.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"]: missing; got None. Several hundred further arns are listed as missing in the same cluster's divergence key (report-0nXRsThNM4eHtuyn:4, report-1KaYpOBS1YqdkgLq:2, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30, ...).
- Member-level mismatches on served reports (divergence key): $.reports[arn="...report-073F0fUCdVVNKJrF:3"].periodStart, .periodEnd; $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].name, .periodStart; $.reports[arn="...report-ACMviMe3x6fbaA9b:3"].acceptanceType, .description, .name, .periodStart, .series; $.reports[arn="...report-Cd8YrsCXl2dESBcz:2"].acceptanceType, .description, .name, .periodStart, .series; $.reports[arn="...report-Ci1od57vfDdFobb2:1"].acceptanceType, .description, .name, .periodStart, .series.

Status/error envelope: both sides are HTTP 200 with no error code and no error message, so there is no status or error-message divergence to quote — the defect is wholly in the 200 success body.

Model evidence: Smithy com.amazonaws.artifact#ListReports — http {method GET, uri /v1/report/list, code 200}, readonly, paginated {items reports, pageSize maxResults @range 1..300, inputToken/outputToken nextToken}; input maxResults/nextToken are httpQuery bindings. com.amazonaws.artifact#ReportSummary — name/series/category/companyName/productName: ShortStringAttribute @length 1..256 @pattern ^[a-zA-Z0-9_\-\s]*$; description: LongStringAttribute @length 1..2048; periodStart/periodEnd: TimestampAttribute @timestampFormat date-time; version: VersionAttribute @range min 1; id: ReportId @pattern ^report-[a-zA-Z0-9]{16}$; state: PublishedState enum; acceptanceType: AcceptanceType enum.

## Steps to Reproduce
1. Clone this checkout and boot the emulator built from it (replay reports emulator_up=true, /__admin/health 200).
2. Replay wire fixture artifact-catalog-list-reports, step task#1, from trace set simparity-wire-aws-v1.
3. The step issues GET /v1/report/list (artifact ListReports) and compares the 200 body against the recorded AWS response.
4. Equivalently by hand: `aws artifact list-reports --endpoint-url <emulator>`, following nextToken until the listing is exhausted, then diff the returned reports against the recorded catalog.
5. Observe (a) recorded arns such as arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2 and .../report-EoPCqoQjoEEMygkU:1 never appear even after pagination is exhausted, and (b) for arns that do appear — e.g. .../report-073F0fUCdVVNKJrF:3, .../report-0QjvdIs6Bsw4uPxb:2, .../report-ACMviMe3x6fbaA9b:3, .../report-Cd8YrsCXl2dESBcz:2, .../report-Ci1od57vfDdFobb2:1 — name, series, category, acceptanceType, description and periodStart/periodEnd differ from the catalog's values for that report id+version.
