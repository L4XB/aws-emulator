Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-application-collection-migration-run
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-application-collection-migration-run opensearch-describe-packages-filter-value-pattern-rejected
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetMigration|2xx->2xx|$.createdAt
Issue-Key: opensearch|GetMigration|2xx->2xx|$.updatedAt
Issue-Key: opensearch|ListMigrations|2xx->2xx|$.migrations[*].createdAt
Issue-Key: opensearch|ListMigrations|2xx->2xx|$.migrations[*].updatedAt
Issue-Key: opensearch|CreatePackage|2xx->2xx|$.PackageDetails.CreatedAt
Issue-Key: opensearch|CreatePackage|2xx->2xx|$.PackageDetails.LastUpdatedAt
Issue-Key: opensearch|CreatePackage|2xx->2xx|$.PackageDetails.PackageID
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*].CreatedAt
Issue-Key: opensearch|DescribePackages|2xx->2xx|$.PackageDetailsList[*].LastUpdatedAt
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# opensearch: epoch-second timestamps carry host-clock microsecond precision and CreatePackage mints a short PackageID

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMigration

## Description
Four opensearch reads serialize epoch-second timestamps at the raw host clock's sub-millisecond precision, and the package create path additionally mints an id of the wrong width. 4 causes.

AWS (timestamps, common to all four): Smithy: these members target the service's timestamp shapes (CreatedAt, LastUpdated and the migration createdAt/updatedAt) and are serialized by the restJson epochSeconds rule. The recorded responses carry epoch seconds at millisecond granularity — the published catalog rows replayed in this same corpus serialize as 1745506273.179 and 1753272650.518, three decimal places. The requirement is the granularity; a particular instant from one run is never part of the contract.
Emulator (common): serializes the host clock verbatim, producing six- and seven-digit fractional parts.
Why (common): a client that round-trips the value through a millisecond-precision time type (JVM Instant/Date, JavaScript Date, most SQL TIMESTAMP columns) truncates or rounds it, so what it writes back no longer equals what it read, and change detection keyed on a last-updated timestamp fires spuriously.
Fix (common): the timestamp serializer the opensearch crate's response encoders share — format epoch-second timestamps at millisecond granularity at the serialization boundary.

Cause 1 of 4 — GetMigration.createdAt and .updatedAt. Traces: opensearch-application-collection-migration-run#task#9.
Cause 2 of 4 — ListMigrations.migrations[].createdAt and .updatedAt. Traces: opensearch-application-collection-migration-run#task#10.
Cause 3 of 4 — CreatePackage.PackageDetails.CreatedAt and .LastUpdatedAt, and the minted PackageID.
AWS: Smithy: PackageID carries @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; AWS mints "pkg-" followed by a 40-character lowercase hex digest — the published rows replayed in this corpus look like pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673 (recorded behavior for the digest width; the pattern does not bound it).
Emulator: mints "pkg-" followed by 32 hex characters (a dash-stripped UUID), e.g. pkg-aa08d78870cc4ddc952d9d0f8726137d.
Why: a client or store that validates/holds the id at the published width rejects or truncates it, and an id minted here is not interchangeable with the published catalog ids the same API returns.
Fix: the package-id minting in the CreatePackage handler/state — emit a 40-hex-character digest after the pkg- prefix — plus the shared timestamp serializer.
Traces: opensearch-describe-packages-filter-value-pattern-rejected#setup#3.
Cause 4 of 4 — DescribePackages.PackageDetailsList[].CreatedAt and .LastUpdatedAt. Traces: opensearch-describe-packages-filter-value-pattern-rejected#task#4.

## Evidence
Cause 1: $.createdAt got 1796817526.1439395, $.updatedAt got 1796817527.1439395 (expected epoch seconds at millisecond granularity).
Cause 2: $.migrations[0].createdAt got 1796817526.1439395, .updatedAt got 1796817527.1439395.
Cause 3: $.PackageDetails.CreatedAt and .LastUpdatedAt got 1796816906.2332258; $.PackageDetails.PackageID got 'pkg-aa08d78870cc4ddc952d9d0f8726137d' (pkg- + 32 hex) where the published shape is pkg- + 40 lowercase hex, as in pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673.
Cause 4: $.PackageDetailsList[0].CreatedAt got 1796816906.2332258, .LastUpdatedAt got 1796816906.7332258.
For contrast, the published catalog rows replayed in the same corpus carry millisecond granularity: 1745506273.179 / 1753272650.518.

## Steps to Reproduce
1. GetMigration for a running migration; inspect the fractional digits of createdAt/updatedAt (opensearch-application-collection-migration-run#task#9).
2. ListMigrations; same members under migrations[] (#task#10).
3. CreatePackage; inspect PackageDetails.CreatedAt/.LastUpdatedAt and the hex width of PackageDetails.PackageID (opensearch-describe-packages-filter-value-pattern-rejected#setup#3).
4. DescribePackages; same timestamps under PackageDetailsList[] (#task#4).
