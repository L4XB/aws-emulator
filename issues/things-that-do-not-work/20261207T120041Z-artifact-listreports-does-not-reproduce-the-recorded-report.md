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
Issue-Commit: 7d0bcd7cf7ee2303368c9af040e3085e08061e98

# artifact ListReports does not reproduce the recorded report catalog: whole ReportSummary entries are absent and served entries disagree on name/periodStart/periodEnd

> _Note: this issue was identified against the code base at commit `7d0bcd7cf7ee2303368c9af040e3085e08061e98`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListReports

## Description
Cause 1 of 1: the artifact ListReports 200 body serves a report catalog that is neither complete nor field-accurate with respect to the recorded AWS catalog.

AWS: ListReports is GET /v1/report/list returning HTTP 200 with ListReportsResponse { reports: ReportsList<ReportSummary>, nextToken }, paginated (inputToken nextToken / outputToken nextToken / pageSize maxResults, items reports; maxResults @range 1-300) — Smithy: com.amazonaws.artifact#ListReports. Each ReportSummary carries id (@pattern ^report-[a-zA-Z0-9]{16}$), arn, name (ShortStringAttribute @length 1-256, @pattern ^[a-zA-Z0-9_\-\s]*$), version (@range min 1), state, category, series, companyName, productName, description, acceptanceType, and periodStart/periodEnd (TimestampAttribute with @timestampFormat date-time, i.e. an RFC3339/ISO-8601 instant serialized as a JSON string). The catalog contents themselves are recorded behavior only: the fixture's recorded 200 enumerates the published AWS Artifact reports, one ReportSummary per report id+version, and for a given report arn every modeled member of that summary is a fixed, server-owned value (name, series, category, companyName, productName, description, acceptanceType, state, version, periodStart, periodEnd). AWS serves the WHOLE catalog across the paginated result; a report arn that exists in the catalog appears in it.

Emulator: replaying the same GET against the emulator also answers 200, but the reports list diverges from the recording in two ways at once, in one response:
  (a) Entries are absent entirely. For many recorded arns the comparison reports `missing (expected {...}, got None)` — e.g. $.reports[arn="arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2"], $.reports[arn="arn:aws:artifact:us-east-1::report/report-EoPCqoQjoEEMygkU:1"], $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"], and several hundred further arns enumerated in the divergence key (report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2 ... report-vStMy6lNd...). The emulator therefore serves a strict subset of the catalog.
  (b) For reports it DOES serve, individual ReportSummary members disagree: $.reports[arn="...report-073F0fUCdVVNKJrF:3"].periodStart and .periodEnd, $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].periodStart, and $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].name. So the report-identity fields the emulator does emit are not the recorded, server-owned values for that arn: a report's name must be the catalog's name for that report id/version, and periodStart/periodEnd must be that report's recorded coverage-period instants serialized as date-time strings (the recording's instants are millisecond-precision UTC strings such as "2023-06-01T00:00:00.000Z" — the timestamp SHAPE, not any one recording's value, is the requirement).

Why: a client that lists the Artifact catalog to find a report cannot find it. Compliance tooling drives ListReports -> GetTermForReport -> GetReport by the arn/id+version it discovered; when the arn is not in the list the whole flow is unreachable for that report, and nothing about the response says so (the call is a successful 200, not an error, so the client concludes the report does not exist). For the entries that are served, a client that keys off name or filters/report-selects on the coverage period (periodStart/periodEnd) picks the wrong report or rejects a valid one, and a client that caches the summary writes a catalog that disagrees with AWS.

Fix: the artifact ListReports handler and the report-catalog seed state it reads (the full set of ReportSummary records keyed by report id + version must be present, and paginated with nextToken rather than silently shortened), plus the ReportSummary serializer for name and for the date-time serialization of periodStart/periodEnd.

Related, NOT covering this: open issue 20261130T193055Z-artifact-listreports-serves-a-subset-of-the-report.md describes a similar ListReports subset/timestamp fault, but the replay reports this cluster with an EMPTY owned_by and its divergence key names report arns (report-073F0fUCdVVNKJrF:3, report-0QjvdIs6Bsw4uPxb:2) that are not among that issue's recorded keys, so this cluster is filed here with its own replay binding. Open issue 20261204T182508Z (no EXPLICIT-acceptance report in the catalog) is a different, narrower symptom of the same catalog seed.

Traces: artifact-catalog-list-reports#task#1 (fixture artifact-catalog-list-reports, step task#1); replay verdict mismatch, expected status 200, actual status 200, divergence key service=artifact|ListReports|status=200->200.

## Evidence
Fixture artifact-catalog-list-reports, step task#1, operation ListReports (GET /v1/report/list), verdict=mismatch, expected_status=200, actual_status=200, affected_count=1.

Expected (recorded AWS 200) vs actual (emulator 200), as reported by the replay:
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2"]: missing — expected the ReportSummary {acceptanceType: PASSTHROUGH, arn: arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2, category: 'Alignment Documents', companyName: AWS, id: report-CKWRe4CwVxUEA8yg, name: 'AWS User Guide to the European Banking Authority Guidelines and Bank of Italy's Circular 285/2013', periodStart: 2023-06-01T00:00:00.000Z, productName: AWS, series: 'Laws and Regulations', state: PUBLISHED, version: 2, visibility: PUBLIC}; got None.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-EoPCqoQjoEEMygkU:1"]: missing — expected the ACR/VPAT summary {acceptanceType: PASSTHROUGH, category: 'Certifications and Attestations', companyName: AWS, id: report-EoPCqoQjoEEMygkU, name: 'Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo', periodStart: 2024-11-01T00:00:00.000Z, series: ACR, state: PUBLISHED, version: 1, visibility: PUBLIC}; got None.
- $.reports[arn="arn:aws:artifact:us-east-1::report/report-6tWXUYrEgWzLlxAR:9"]: missing; got None.
- Several hundred further arns are reported missing in the same cluster's divergence key, e.g. report-0nXRsThNM4eHtuyn:4, report-0rFcyFMKMKeV4r7E:1, report-0tuV14iFC4pwSHN8:1, report-1KaYpOBS1YqdkgLq:2, report-2qxiJVQcB8Y6i4h4:11, report-LIE0oFai46aosWjf:58, report-fKrDN0SZZokcr6rx:29, report-pMuIoxgVQUTXLcGa:30.
- Member-level mismatches on reports that ARE served: $.reports[arn="...report-073F0fUCdVVNKJrF:3"].periodEnd, $.reports[arn="...report-073F0fUCdVVNKJrF:3"].periodStart, $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].periodStart, $.reports[arn="...report-0QjvdIs6Bsw4uPxb:2"].name.

Model evidence: Smithy com.amazonaws.artifact#ListReports — http GET /v1/report/list, code 200, paginated{items: reports, pageSize: maxResults(@range 1..300), inputToken/outputToken nextToken}; ReportSummary.name -> ShortStringAttribute @length 1..256 @pattern ^[a-zA-Z0-9_\-\s]*$; ReportSummary.periodStart / periodEnd -> TimestampAttribute with @timestampFormat date-time; ReportSummary.version -> VersionAttribute @range min 1.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay wire fixture artifact-catalog-list-reports, step task#1 (trace set simparity-wire-aws-v1).
2. The step issues GET /v1/report/list (artifact ListReports) and compares the 200 body against the recording.
3. Equivalently by hand: `aws artifact list-reports --endpoint-url <emulator>` (paginating to exhaustion with nextToken) and compare the returned reports against the recorded catalog.
4. Observe (a) recorded arns such as arn:aws:artifact:us-east-1::report/report-CKWRe4CwVxUEA8yg:2 and .../report-EoPCqoQjoEEMygkU:1 are absent from the emulator's reports list even after exhausting pagination, and (b) for arns that are present, e.g. .../report-073F0fUCdVVNKJrF:3 and .../report-0QjvdIs6Bsw4uPxb:2, the name and periodStart/periodEnd members differ from the recorded ReportSummary for that arn.
