Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-domain-dictionary-associations
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-domain-dictionary-associations opensearch-peer-domains-connection-dry-run-and-package-listing
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|ListDomainsForPackage|2xx->2xx|$
Issue-Key: es|ListDomainsForPackage|2xx->2xx|$.DomainPackageDetailsList[*]
Issue-Key: es|ListDomainsForPackage|2xx->2xx|$.DomainPackageDetailsList[*].DomainPackageStatus
Issue-Key: es|AssociatePackage|2xx->2xx|$.DomainPackageDetails.LastUpdated
Issue-Key: es|AssociatePackage|2xx->2xx|$.DomainPackageDetails.ReferencePath
Issue-Key: es|AssociatePackage|4xx->2xx|$.message
Issue-Key: es|AssociatePackage|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: es|AssociatePackage|4xx->2xx|status
Issue-Key: es|AssociatePackages|2xx->4xx|$.DomainPackageDetailsList
Issue-Key: es|AssociatePackages|2xx->4xx|status
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: package association never reaches ACTIVE and duplicate-association conflicts are inverted

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
The domain/package association state machine diverges from AWS in four ways: it never leaves ASSOCIATING, it publishes ReferencePath before the association is active, it does not refuse a redundant association, and it refuses a batch association that AWS accepts. 4 causes.

Cause 1 of 4 — the association never becomes ACTIVE.
AWS: Smithy: DomainPackageStatus is an enum [ASSOCIATING, ASSOCIATION_FAILED, ACTIVE, DISSOCIATING, DISSOCIATION_FAILED]; AssociatePackage returns DomainPackageDetails in ASSOCIATING and the association converges to ACTIVE, after which ListDomainsForPackage reports a DomainPackageDetails row with DomainPackageStatus ACTIVE and ReferencePath set (per the member's own documentation, the relative path of the package on the cluster nodes).
Emulator: ListDomainsForPackage returns DomainPackageDetailsList: [] and never reports ACTIVE — the recorded poll was capped at 180 s after 19 attempts with the list still empty.
Why: the association is a prerequisite for using a dictionary/plugin package on a domain. A client that polls to ACTIVE before configuring an analyzer hangs forever and then times out; worse, the row disappears from the listing altogether, so the client concludes the association was never made.
Fix: the package-association state in the es crate's state module plus the ListDomainsForPackage projection — advance ASSOCIATING to ACTIVE and keep the row listed throughout.
Traces: opensearch-domain-dictionary-associations#task#14.

Cause 2 of 4 — ReferencePath is published while the association is still ASSOCIATING.
AWS: DomainPackageDetails.ReferencePath is null until the association is active; the recorded ASSOCIATING response carries ReferencePath null.
Emulator: returns ReferencePath "analyzers/<packageId>" in the ASSOCIATING response.
Why: a client that treats a non-null ReferencePath as "the package is usable at this path" wires the path into an index analyzer before the package is installed, and the index creation fails.
Fix: the AssociatePackage response serializer — gate ReferencePath on the ACTIVE status.
Traces: opensearch-domain-dictionary-associations#task#10 (cluster also covers opensearch-peer-domains-connection-dry-run-and-package-listing#task#20).

Cause 3 of 4 — re-associating an already associated package is accepted instead of refused.
AWS: Smithy: AssociatePackage declares ConflictException (httpError 409). Re-associating a package already in the requested state answers 409 with the message "Package is already in desired state" (fixed text, no variable part).
Emulator: answers 200 with a fresh DomainPackageDetails and no message or x-amzn-errortype.
Why: the idempotency contract is inverted — a client that relies on the 409 to detect "already done" instead re-enters its association workflow and double-counts the package.
Fix: the AssociatePackage handler — compare the requested association against current state and raise ConflictException when it already holds.
Traces: opensearch-domain-dictionary-associations#task#12.

Cause 4 of 4 — AssociatePackages (batch) refuses with 409 a batch AWS accepts.
AWS: AssociatePackages answers 200 with DomainPackageDetailsList carrying one DomainPackageDetails per requested package, in ASSOCIATING, with ReferencePath null.
Emulator: answers 409 with no DomainPackageDetailsList.
Why: the batch association path is unusable; a client cannot associate packages in bulk at all.
Fix: the AssociatePackages handler's conflict check — it is rejecting on state the single-package path (cause 3) fails to reject on, i.e. the two paths disagree about what counts as a conflict.
Traces: opensearch-domain-dictionary-associations#task#13.

## Evidence
Cause 1: expected ListDomainsForPackage DomainPackageDetailsList[0].DomainPackageStatus 'ACTIVE' with ReferencePath 'analyzers/<packageId>'; actual {'DomainPackageDetailsList': []} — poll 'not in [ACTIVE] after 19 attempt(s)', capped at 180 s.
Cause 2: $.DomainPackageDetails.ReferencePath type_mismatch (expected None, got 'analyzers/pkg-6171381c71434b9cabe2710a6a3efd9d').
Cause 3: expected status 409 with $.message 'Package is already in desired state' and an x-amzn-errortype header; actual status 200 with neither.
Cause 4: expected status 200 with DomainPackageDetailsList=[{DomainPackageStatus 'ASSOCIATING', ReferencePath None, ...}]; actual status 409 with DomainPackageDetailsList absent.

## Steps to Reproduce
Against a domain with a TXT-DICTIONARY package:
1. AssociatePackage(packageId, domainName) — inspect DomainPackageDetails.ReferencePath in the ASSOCIATING response (opensearch-domain-dictionary-associations#task#10).
2. AssociatePackage again with the same pair — expect 409 'Package is already in desired state' (#task#12).
3. AssociatePackages with the package list — expect 200 with DomainPackageDetailsList (#task#13).
4. Poll ListDomainsForPackage(packageId) for DomainPackageStatus ACTIVE (#task#14).
