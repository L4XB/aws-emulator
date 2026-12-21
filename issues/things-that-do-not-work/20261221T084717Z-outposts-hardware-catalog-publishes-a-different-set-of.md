Issue-Source: trace-sweep-divergence
Issue-Trace: outposts-catalog-get-catalog-item
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: outposts-catalog-get-catalog-item outposts-catalog-list-catalog-items
Issue-Shape-Id: com.amazonaws.outposts#OutpostsOlafService
Issue-Key: outposts|GetCatalogItem|2xx->4xx|$.CatalogItem
Issue-Key: outposts|GetCatalogItem|2xx->4xx|status
Issue-Key: outposts|GetCatalogItem|2xx->2xx|$.CatalogItem.PowerKva
Issue-Key: outposts|ListCatalogItems|2xx->2xx|$.CatalogItems[*]
Issue-Finder-Service: com.amazonaws.outposts#OutpostsOlafService
Issue-Trace-Services: com.amazonaws.outposts#OutpostsOlafService
Issue-Commit: eec6ab44b047a72d79dbe590549bf33d67891221

# outposts hardware catalog publishes a different set of configurations than AWS, so GetCatalogItem 404s on published SKUs

> _Note: this issue was identified against the code base at commit `eec6ab44b047a72d79dbe590549bf33d67891221`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCatalogItem

## Description
The Outposts hardware catalog the emulator publishes is its own invented table of configurations rather than the catalog AWS publishes, and the one configuration whose figures do line up is serialized with a different last decimal digit for PowerKva. Three distinct causes, all in the catalog reference data and its serialization. No open outposts issue covers the catalog (the open ones are UpdateOutpost validation, s3outposts ResourceNotFoundException wording, cloudformation AWS::Outposts::Site, and outposts UpdateSite tags).

Cause 1 of 3: GetCatalogItem answers 404 NotFoundException for SkuCodes AWS publishes.
AWS: Smithy GetCatalogItem — GET /catalog/item/{CatalogItemId}, success 200, output CatalogItem; CatalogItemId target SkuCode, length 1..10, pattern ^OR-[A-Z0-9]{7}$; modeled errors AccessDeniedException(403), InternalServerException(500), NotFoundException(404), ValidationException(400). The model declares no catalog contents, so which SKUs exist is recorded behavior only: the recording shows a GET of a published SkuCode answering 200 with the whole CatalogItem (e.g. CatalogItemId OR-OSG3N6V, ItemClass RACK, ItemStatus AVAILABLE, CurrentType AC, Dimensions OUTPOST_RACK, RackUnitHeight HEIGHT_42U, RackScalingType MULTI_RACK, EC2Capacities, PowerKva, WeightLbs, SupportedStorage, SupportedUplinkGbps, SupportedUplinkGiB). 404 is reserved for a SkuCode the catalog publishes nothing under.
Emulator: answers HTTP 404 NotFoundException with no CatalogItem at all for every SKU the recording resolves — nine consecutive steps of the fixture, each a well-formed SkuCode that passes the modeled pattern. The 404 body carries the emulator's identifier-not-found wording; the defect is the status, not the wording: these SKUs are published and must resolve 200.
Why: a client that reads a SKU out of the catalog (or holds one from an order, quote or installed Outpost) and reads the configuration back by it gets NotFoundException instead of the hardware description, so hardware selection, quoting and ordering flows cannot proceed against the emulator at all.
Fix: the service's catalog reference data — the CATALOG_ITEMS table and KNOWN_PUBLISHED_SKU_CODES it is checked against, read by GetCatalogItem's handler through state::catalog_item. The handler's 404 branch is correct; the table it reads does not publish the configurations AWS does.
Traces: outposts-catalog-get-catalog-item#task#4 (plus task#5..task#12, nine steps in the cluster).

Cause 2 of 3: ListCatalogItems reports a different catalog than AWS publishes.
AWS: Smithy ListCatalogItems — GET /catalog/items, success 200, output CatalogItems (CatalogItemListDefinition) + NextToken, paginated items=CatalogItems pageSize=MaxResults. Catalog contents are recorded behavior only: the recording returns a list of rack configurations whose CatalogItemIds and per-item figures (EC2Capacities family/size/quantity, PowerKva, WeightLbs, SupportedStorage, RackScalingType) are AWS's published catalog, at stable list positions.
Emulator: returns 200 with a catalog of its own: at index 1 the recording has OR-H2X6KJ3 (EC2Capacities c7i 48xlarge x5, PowerKva ~14.162, WeightLbs 1527, SupportedStorage [EBS]) while the emulator serves OR-G4Q39QN (m7i+r7i, PowerKva ~13.30, WeightLbs 1432); at index 3 the recording has OR-OSG3N6V while the emulator serves OR-HSZHMMF (r5 24xlarge x12, SupportedStorage [EBS, S3]); and so on for ~36 of the list's positions. SKUs the recording publishes (OR-OSG3N6V, OR-P4PM9LO, ...) appear nowhere in the emulator's list — which is the same root data defect that makes Cause 1's GetCatalogItem 404.
Why: the catalog is the list a client picks hardware from. A client that enumerates it sees configurations AWS does not offer, with power/weight/capacity figures that do not describe real hardware, and never sees the ones it can actually order; any assertion on a published SKU or on a configuration's figures fails.
Fix: the same catalog reference data (CATALOG_ITEMS rows: sku_code, power_kva, weight_lbs, capacities, supported_storage, rack_scaling_type) that ListCatalogItems pages through.
Traces: outposts-catalog-list-catalog-items#task#1.

Cause 3 of 3: CatalogItem.PowerKva serializes to a different decimal than AWS emits.
AWS: Smithy CatalogItem$PowerKva targets CatalogItemPowerKva, type float (single precision) — "Information about the power draw of an item". The recorded wire value for the configuration is 14.161999702453612.
Emulator: for the one configuration whose other members all match, GetCatalogItem answers 200 but serializes PowerKva as 14.161999702453613 — the value differs in the last decimal digit, i.e. the float is widened and printed to a different decimal than the wire form AWS emits for the same single-precision value. Hypothesis: the emulator holds power_kva as f32 and the JSON serializer prints the shortest round-trip decimal of the widened f64, whereas the recorded form is the decimal AWS emits for that float.
Why: a client comparing PowerKva for equality, or hashing/serializing the response body, sees a different number than AWS returns for the same catalog item; byte-exact response comparison and any fixed-point consumer of the power draw diverge.
Fix: the float member serializer for the AWS-JSON/REST-JSON response path (how a modeled `float` member is rendered to a JSON number), not the catalog row itself.
Traces: outposts-catalog-get-catalog-item#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (score 90.5%, 12 of 126 steps mismatched).

Cause 1 — fixture outposts-catalog-get-catalog-item, step task#4 (cluster of 9: task#4..task#12):
  expected status 200, actual status 404
  detail: "status: expected 200, got 404; $.CatalogItem: missing (expected {'CatalogItemId': 'OR-OSG3N6V', 'CurrentType': 'AC', 'Dimensions': 'OUTPOST_RACK', 'EC2Capacities': [{'Family': 'm7i', 'MaxSize': '48xlarge', 'Quantity': '5'}], 'ItemClass': 'RACK', 'ItemStatus': 'AVAILABLE', 'PowerKva': 14.378000259399414, 'RackScalingType': 'MULTI_RACK', 'RackUnitHeight': 'HEIGHT_42U', 'SupportedStorage': ['EBS'], 'SupportedUplinkGbps': [10, 40, 100], 'SupportedUplinkGiB': [10, 40, 100], 'WeightLbs': 1527}, got None)"
  divergence_key: service=outposts|GetCatalogItem|status=200->404|keys=$.CatalogItem,status

Cause 2 — fixture outposts-catalog-list-catalog-items, step task#1:
  expected status 200, actual 200, but ~36 list positions diverge
  detail: "$.CatalogItems[1]: missing (expected {'CatalogItemId': 'OR-H2X6KJ3', ... 'EC2Capacities': [{'Family': 'c7i', 'MaxSize': '48xlarge', 'Quantity': '5'}], 'PowerKva': 14.161999702453612, 'WeightLbs': 1527, 'SupportedStorage': ['EBS'] ...}, got {'CatalogItemId': 'OR-G4Q39QN', 'EC2Capacities': [{'Family': 'm7i', 'MaxSize': '48xlarge', 'Quantity': '2'}, {'Family': 'r7i', 'MaxSize': '48xlarge', 'Quantity': '5'}], 'PowerKva': 13.300000190734863, 'WeightLbs': 1432 ...}); $.CatalogItems[3]: missing (expected OR-OSG3N6V, got OR-HSZHMMF ...); $.CatalogItems[4]: missing (expected OR-P4PM9LO ...)"
  divergence_key covers $.CatalogItems[0] through $.CatalogItems[36]

Cause 3 — fixture outposts-catalog-get-catalog-item, step task#2:
  expected status 200, actual status 200
  detail: "$.CatalogItem.PowerKva: value_mismatch (expected 14.161999702453612, got 14.161999702453613)"
  divergence_key: service=outposts|GetCatalogItem|status=200->200|keys=$.CatalogItem.PowerKva

Emulator source backing the diagnosis: services/service-com-amazonaws-outposts-outpostsolafservice/src/state/catalog.rs (KNOWN_PUBLISHED_SKU_CODES at line 756, CATALOG_ITEMS at line 806, CatalogConfiguration::power_kva declared f32 at line 683, with the row comment at lines 785-805 stating the rows are "this service's own published catalog"); services/service-com-amazonaws-outposts-outpostsolafservice/src/ops/get_catalog_item.rs lines 157-169 (404 NotFoundException when state::catalog_item finds no row).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture outposts-catalog-get-catalog-item step task#4 — GET /catalog/item/OR-OSG3N6V (a SkuCode matching ^OR-[A-Z0-9]{7}$ that the recorded catalog publishes). Expected: 200 with the full CatalogItem. Actual: 404 NotFoundException, no CatalogItem. Steps task#5..task#12 repeat this for the other published SKUs.
3. Cause 2: replay fixture outposts-catalog-list-catalog-items step task#1 — GET /catalog/items. Compare CatalogItems element by element against the recording: the CatalogItemIds and their figures diverge from index 0 onward, and the recorded SKUs (e.g. OR-OSG3N6V, OR-P4PM9LO) are absent.
4. Cause 3: replay fixture outposts-catalog-get-catalog-item step task#2 — GET /catalog/item for the one configuration whose members otherwise match, and compare $.CatalogItem.PowerKva byte for byte: 14.161999702453613 is served where 14.161999702453612 is recorded.
