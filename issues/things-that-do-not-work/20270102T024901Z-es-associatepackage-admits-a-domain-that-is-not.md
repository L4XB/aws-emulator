Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: es.associate-package-rejected-on-processing-domain-leaves-association-unset
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es.associate-package-rejected-on-processing-domain-leaves-association-unset|_error#15|AssertionError|raise AssertionError(f"expected the call to be rejected, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 2a691aaff8afa441aec5bdca5cbebc469b34be7c

# es AssociatePackage admits a domain that is not on the latest service software, returning 200 ASSOCIATING instead of the 400 ValidationException software-version refusal

> _Note: this issue was identified against the code base at commit `2a691aaff8afa441aec5bdca5cbebc469b34be7c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
Cause 1 of 1: AssociatePackage never evaluates the domain-level service-software precondition, so an association against a domain that is still Processing (freshly created, not yet on the latest service software) is ACCEPTED and the package is put into ASSOCIATING, where AWS refuses the call outright.

AWS: Smithy (services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json): AssociatePackage POST /2015-01-01/packages/associate/{PackageID}/{DomainName}, success code 200; input PackageID and DomainName are @httpLabel @required, DomainName @length min 3 max 28 and @pattern ^[a-z][a-z0-9\-]+$; modeled errors AccessDeniedException(403), BaseException(400, defaulted), ConflictException(409), InternalException(500), ResourceNotFoundException(409), ValidationException(400). The model does not itself state the software-version precondition; recorded behavior only for the precondition and its wording: a domain that is not on the latest service software is refused 400 ValidationException with the message "The domain is not on the latest software version. Upgrade the domain to start using this feature. " — that sentence is ENTIRELY FIXED TEXT, including its trailing space, and interpolates NO variable part at all (no domain name, no package id, no version). Because the call is refused, the association is never created on either side: ListPackagesForDomain(DomainName) returns an empty DomainPackageDetailsList and ListDomainsForPackage(PackageID) returns an empty DomainPackageDetailsList.

Emulator: the call succeeds with HTTP 200 and a DomainPackageDetails body carrying DomainPackageStatus 'ASSOCIATING', PackageType 'TXT-DICTIONARY', PackageVersion 'v1' and a ReferencePath for the newly created, still-Processing domain (the ids, names and timestamps in the replayed body are per-run values and are not part of the requirement). No refusal of any class is produced, and the association is recorded, so the two listing reads the check then takes are no longer empty.

Why: a client that provisions a domain and immediately attaches a dictionary package relies on this refusal as the signal to wait for / perform the service-software upgrade before attaching. Against the emulator the attach reports success, so the client proceeds believing the package is attached and later finds an association AWS would never have created; code that branches on ValidationException to enter its upgrade-and-retry path never runs, and the positive control (both listings empty after a rejected attach) is violated because the emulator has mutated state a refused call must leave untouched.

Fix: the AssociatePackage handler's precondition chain in the elasticsearchservice crate — resolve the domain, evaluate its service-software / domain-processing eligibility BEFORE creating any association record, and refuse with ValidationException at its modeled @httpError 400 carrying AWS's fixed sentence; the association record must only be written on the admitted path so a refused call leaves both ListPackagesForDomain and ListDomainsForPackage empty.

Note for the fixer, named but NOT covering: the open issue `20261230T193024Z-es-associatepackage-skips-the-domain-software-version-precondition.md` reads on the same missing precondition from the WIRE corpus, where the emulator answered a 404 'Domain not found: <name>' for a domain its lookup missed. This behavioral check exercises the other side of the same gap — an existing, resolvable, still-Processing domain — which the emulator ADMITS with 200 rather than refusing, and additionally asserts the no-state-change consequence on the two listing operations; the replay reports this check as unowned.

Traces: check es.associate-package-rejected-on-processing-domain-leaves-association-unset.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 10/11 passed, 1 mismatch, bootstrap_signal false.

[mismatch] es.associate-package-rejected-on-processing-domain-leaves-association-unset
check_es_associate_package_rejected_on_processing_domain_leaves_association_unset.py, line 68, in run:
  code, message = _error(lambda: es.associate_package(PackageID=pkg_id, DomainName=domain_name))
line 35, in _error:
  raise AssertionError(f"expected the call to be rejected, but it succeeded: {result!r}")
AssertionError: expected the call to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'DomainPackageDetails': {'PackageID': 'pkg-c30157ba323069ec7acb9ba385acaa0f47c585a1', 'PackageName': 'sim2realbehavpkgd4cf8915e606', 'PackageType': 'TXT-DICTIONARY', 'LastUpdated': datetime.datetime(2027, 1, 2, 2, 47, 42, 345000, tzinfo=tzlocal()), 'DomainName': 'sim2real-behav-es-7c3facdcf3', 'DomainPackageStatus': 'ASSOCIATING', 'PackageVersion': 'v1', 'ReferencePath': 'analyzers/pkg-c30157ba323069ec7acb9ba385acaa0f47c585a1'}}

Expected (AWS): HTTP 400, Error.Code 'ValidationException', Error.Message exactly "The domain is not on the latest software version. Upgrade the domain to start using this feature. " (fixed text, trailing space included, no interpolated values); afterwards ListPackagesForDomain(DomainName).DomainPackageDetailsList == [] and ListDomainsForPackage(PackageID).DomainPackageDetailsList == [].

Actual (emulator): HTTP 200 with DomainPackageDetails.DomainPackageStatus 'ASSOCIATING'; no error code, no error message; the association is persisted, so the two listing assertions that follow the refusal cannot hold either.

Per-run values in the body above (package id, package name, domain name, LastUpdated, ReferencePath) are generated per replay and are NOT requirements; the requirements are the 400 status, the ValidationException code, the fixed message sentence, and the absence of any association record after the refusal.

Model consulted: AssociatePackage, ListPackagesForDomain, ListDomainsForPackage in services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json (ValidationException bound to @httpError 400 on all three).

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1 (check es.associate-package-rejected-on-processing-domain-leaves-association-unset).
3. The check: create an S3 bucket and put a TXT dictionary object in it; CreatePackage(PackageName=<=28 chars, PackageType='TXT-DICTIONARY', PackageSource={S3BucketName,S3Key}) and keep its PackageID; CreateElasticsearchDomain(DomainName matching @length 3..28 / @pattern ^[a-z][a-z0-9\-]+$, ElasticsearchVersion='7.10', t3.small.elasticsearch x1, EBS gp2 10 GiB) — the domain is freshly created and therefore not on the latest service software.
4. Immediately call AssociatePackage(PackageID=<pkg>, DomainName=<domain>).
5. Observe the emulator answers HTTP 200 with DomainPackageDetails.DomainPackageStatus 'ASSOCIATING'. AWS refuses with HTTP 400 ValidationException and message "The domain is not on the latest software version. Upgrade the domain to start using this feature. " (trailing space included).
6. Then call ListPackagesForDomain(DomainName=<domain>) and ListDomainsForPackage(PackageID=<pkg>): both DomainPackageDetailsList values must be empty, because the refused call creates no association. The emulator reports the association on both sides.
7. The check re-replays green only when AssociatePackage evaluates the domain software-version/processing precondition before any state change, refuses with the modeled ValidationException at 400 carrying AWS's fixed sentence, and leaves both listings empty.
