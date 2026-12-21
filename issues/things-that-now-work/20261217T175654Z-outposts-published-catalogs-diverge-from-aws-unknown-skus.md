Issue-Source: trace-sweep-divergence
Issue-Trace: outposts-catalog-get-catalog-item
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: outposts-catalog-get-catalog-item outposts-catalog-list-catalog-items outposts-catalog-list-orderable-instance-types
Issue-Shape-Id: com.amazonaws.outposts#OutpostsOlafService
Issue-Key: outposts|GetCatalogItem|2xx->4xx|$.CatalogItem
Issue-Key: outposts|GetCatalogItem|2xx->4xx|status
Issue-Key: outposts|GetCatalogItem|2xx->2xx|$.CatalogItem.PowerKva
Issue-Key: outposts|ListCatalogItems|2xx->2xx|$.CatalogItems[*]
Issue-Key: outposts|ListOrderableInstanceTypes|2xx->2xx|$.InstanceTypes[*]
Issue-Finder-Service: com.amazonaws.outposts#OutpostsOlafService
Issue-Trace-Services: com.amazonaws.outposts#OutpostsOlafService
Issue-Commit: 8120a2e716b66fd61e6490e3a358ce949b1b710c

# Outposts published catalogs diverge from AWS: unknown SKUs 404, wrong item set, ignored generation filter

> _Note: this issue was identified against the code base at commit `8120a2e716b66fd61e6490e3a358ce949b1b710c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCatalogItem

## Description
Four separate causes, all in the two REFERENCE catalogs this service publishes (the hardware/SKU catalog read by GetCatalogItem and ListCatalogItems, and the orderable-instance-type catalog read by ListOrderableInstanceTypes). A fixer must close ALL FOUR before submitting.

Cause 1 of 4: GetCatalogItem answers 404 NotFoundException for catalog item ids AWS publishes.
AWS: Smithy GetCatalogItem — GET /catalog/item/{CatalogItemId}, CatalogItemId target SkuCode (@length 1..10, @pattern ^OR-[A-Z0-9]{7}$), success 200 with CatalogItem; NotFoundException (HTTP 404, "The specified request is not valid.") is for an id the catalog does not publish. The catalog's contents are not in the model ("recorded behavior only"): the recording shows AWS answering 200 for well-formed SKU codes such as OR-O5R8AD6, returning a CatalogItem whose ItemClass is RACK, ItemStatus AVAILABLE, RackScalingType MULTI_RACK, RackUnitHeight HEIGHT_42U, CurrentType AC, Dimensions OUTPOST_RACK, SupportedStorage [EBS], SupportedUplinkGbps/SupportedUplinkGiB [10,40,100], and EC2Capacities naming a single current-generation family (e.g. Family c8i, MaxSize 96xlarge).
Emulator: for ten consecutive reads of published SKU codes it answers HTTP 404 NotFoundException with no CatalogItem at all (expected 200 + $.CatalogItem, got 404 + $.CatalogItem missing). The ids are refused because the emulator's own published SKU table simply has no row for them.
Why: a client that reads an item id out of the catalog (or holds one from a quote or an order) and reads the hardware back by it is told the SKU does not exist, so quoting and ordering that configuration cannot proceed at all — the 404 is indistinguishable from a genuinely retired SKU.
Fix: the published hardware catalog this service seeds its store from (the CATALOG_ITEMS reference table feeding catalog_item_catalog) must publish the configurations AWS publishes, under the SkuCodes AWS publishes them under; GetCatalogItem's handler then resolves them without change.
Traces: outposts-catalog-get-catalog-item#task#3 (and task#4..task#12, ten reads in the same cluster).

Cause 2 of 4: CatalogItem.PowerKva is serialized with a decimal expansion one ulp off the published value.
AWS: Smithy CatalogItem$PowerKva targets CatalogItemPowerKva, type float (single precision) — "Information about the power draw of an item." The recording serializes the published single-precision figure as 14.161999702453612.
Emulator: serializes 14.161999702453613 for the same item (same catalog row, PowerKva stored as f32). The emulator widens the single-precision value to double and emits the double's shortest decimal form, which is one unit in the last place away from what AWS emits for the modelled float.
Why: a client that compares, hashes or re-submits the published power draw (a quote or an order echoing the item's figures) sees a value that is not byte-identical to AWS's, so equality checks and recorded-response comparisons fail even though the hardware is the same. The affected member is a published catalog figure, not a per-run value.
Fix: the float serializer / the type the catalog holds PowerKva in — a member modelled `float` must be emitted at single precision, not re-rendered from a widened double.
Traces: outposts-catalog-get-catalog-item#task#2.

Cause 3 of 4: ListCatalogItems publishes a different set of hardware configurations from the one AWS publishes.
AWS: Smithy ListCatalogItems — GET /catalog/items, 200 with CatalogItems (paginated, items=CatalogItems). Contents are "recorded behavior only": the recording's catalog is 37 entries in ascending CatalogItemId order, each a RACK configuration carrying EC2Capacities for a SINGLE current-generation family (OR-H2X6KJ3 -> c7i/48xlarge x5, OR-O5R8AD6 -> c8i/96xlarge x3, OR-OSG3N6V, ...).
Emulator: the answer diverges from index 1 onward — at $.CatalogItems[1] it serves OR-G4Q39QN (EC2Capacities m7i/48xlarge x2 PLUS r7i/48xlarge x5), shifting OR-H2X6KJ3 to index 2 and omitting OR-O5R8AD6 and every later recorded id, so the whole list is a different catalog: extra configurations AWS does not publish, missing ones it does, and multi-family capacity rows the recording never shows.
Why: the catalog is what a client picks hardware from. A client enumerating it gets SKUs AWS would reject and never sees the ones AWS offers, so any flow that lists-then-orders picks an item id the real service does not know; page boundaries and NextToken positions shift with the contents too.
Fix: the same published hardware catalog reference table as Cause 1 (one row per configuration AWS offers, with its published SkuCode and its own single-family EC2Capacities); ListCatalogItems' handler and paging rule need no change.
Traces: outposts-catalog-list-catalog-items#task#1.

Cause 4 of 4: ListOrderableInstanceTypes serves first-generation instance types for a second-generation read.
AWS: Smithy ListOrderableInstanceTypes — GET /instanceTypes, input OutpostGenerationFilter targets OutpostGeneration (GENERATION_1 | GENERATION_2), documented as "Filters the results by Outpost generation. Specify GENERATION_1 for first-generation rack deployments or GENERATION_2 for second-generation rack deployments." The recorded 200 response contains ONLY GENERATION_2 entries — c7i.48xlarge (192 vCPU, 393216 MiB, "50 Gigabit"), c8i.96xlarge (384 vCPU, 786432 MiB, "100 Gigabit"), r7i.48xlarge, r8i.96xlarge — each with FormFactorConfigs [{RACK, GENERATION_2}].
Emulator: the same read comes back with GENERATION_1 entries the recording does not contain — c5.24xlarge, c5d.24xlarge, i3en.24xlarge, m5.24xlarge, m5d.24xlarge, r5.24xlarge, each FormFactorConfigs [{RACK, GENERATION_1}] — occupying the positions the GENERATION_2 entries hold, i.e. the generation narrowing did not take effect for this request. Hypothesis: the handler's narrowing itself is written correctly (it filters on is_orderable_in for the filter value), so the OutpostGenerationFilter httpQuery value is most likely not being bound into the input and the whole catalog is served instead.
Why: a client asking which instance types a second-generation rack can be ordered with is handed first-generation types; it will size and submit an order for capacity that generation cannot carry, and the paged positions it resumes from are positions of a different list.
Fix: the ListOrderableInstanceTypes input binding for the OutpostGenerationFilter query parameter (and, if it does arrive, the narrowing applied in that operation's handler before paging).
Traces: outposts-catalog-list-orderable-instance-types#task#1.

Not covered by any open issue: the only open outposts issue touching a reply body is "outposts UpdateSite answers a Site whose Tags map has lost the site's tags" (20261206T063239Z), which owns a different step (outposts-site-lifecycle#task#4) and says nothing about either catalog.

## Evidence
Replay of trace set simparity-wire-aws-v1 (18 fixtures, 126 steps, 112 passed, 14 mismatched):

Cause 1 — fixture outposts-catalog-get-catalog-item, step task#3 (cluster of 10: task#3..task#12), GetCatalogItem:
  expected status 200, actual 404
  detail: "status: expected 200, got 404; $.CatalogItem: missing (expected {'CatalogItemId': 'OR-O5R8AD6', 'CurrentType': 'AC', 'Dimensions': 'OUTPOST_RACK', 'EC2Capacities': [{'Family': 'c8i', 'MaxSize': '96xlarge', 'Quantity': '3'}], 'ItemClass': 'RACK', 'ItemStatus': 'AVAILABLE', 'PowerKva': 13.15999984741211, 'RackScalingType': 'MULTI_RACK', 'RackUnitHeight': 'HEIGHT_42U', 'SupportedStorage': ['EBS'], 'SupportedUplinkGbps': [10, 40, 100], 'SupportedUplinkGiB': [10, 40, 100], 'WeightLbs': 1382}, got None)"

Cause 2 — fixture outposts-catalog-get-catalog-item, step task#2, GetCatalogItem:
  expected status 200, actual 200
  detail: "$.CatalogItem.PowerKva: value_mismatch (expected 14.161999702453612, got 14.161999702453613)"

Cause 3 — fixture outposts-catalog-list-catalog-items, step task#1, ListCatalogItems:
  expected status 200, actual 200; 37 positions diverge ($.CatalogItems[0]..[36])
  detail: "$.CatalogItems[1]: missing (expected {'CatalogItemId': 'OR-H2X6KJ3', ... 'EC2Capacities': [{'Family': 'c7i', 'MaxSize': '48xlarge', 'Quantity': '5'}] ...}, got {'CatalogItemId': 'OR-G4Q39QN', 'EC2Capacities': [{'Family': 'm7i', 'MaxSize': '48xlarge', 'Quantity': '2'}, {'Family': 'r7i', 'MaxSize': '48xlarge', 'Quantity': '5'}], ...}); $.CatalogItems[2]: missing (expected OR-O5R8AD6, got OR-H2X6KJ3)"

Cause 4 — fixture outposts-catalog-list-orderable-instance-types, step task#1, ListOrderableInstanceTypes:
  expected status 200, actual 200
  detail: "$.InstanceTypes[0]: extra (expected {'InstanceType': 'c7i.48xlarge', 'VCPUs': 192, 'MemoryInMib': 393216, 'NetworkPerformance': '50 Gigabit', 'FormFactorConfigs': [{'FormFactor': 'RACK', 'OutpostGeneration': 'GENERATION_2'}]}, got {'InstanceType': 'c5.24xlarge', 'VCPUs': 96, 'MemoryInMib': 196608, 'NetworkPerformance': '25 Gigabit', 'FormFactorConfigs': [{'FormFactor': 'RACK', 'OutpostGeneration': 'GENERATION_1'}]}); $.InstanceTypes[1]: expected c8i.96xlarge, got c5d.24xlarge; $.InstanceTypes[4]: expected r7i.48xlarge, got i3en.24xlarge; $.InstanceTypes[5]: expected r8i.96xlarge, got m5.24xlarge; $.InstanceTypes[6],[9],[10]: extra (m5d.24xlarge, r5.24xlarge, ...)"

Supporting code read in the checkout: services/service-com-amazonaws-outposts-outpostsolafservice/src/state/catalog.rs — KNOWN_PUBLISHED_SKU_CODES (lines 729-735) lists only five published codes and CATALOG_ITEMS (from line 779) is the service's own invented row set; CatalogConfiguration::power_kva is f32 (line 658); services/service-com-amazonaws-outposts-outpostsolafservice/src/ops/list_orderable_instance_types.rs lines 186-200 apply the generation narrowing from input.outpost_generation_filter.

## Resolution

Cause 4 — FIXED, and the diagnosis in this report is not what it turned out to be: the
generation filter does bind and does narrow (the crate's own suite drives
`?OutpostGenerationFilter=GENERATION_1|GENERATION_2` over the wire and passes), and the
recorded request carries no filter at all — the emulator answered the whole catalog
because the catalog itself published too much. `ListOrderableInstanceTypes` lists "the
instance types that can be ordered for an Outpost", so an entry belongs to it because
capacity can be ordered in it NOW, not because some Outpost runs it: the orderable
catalog is the whole host of each rack family of the generation still being ordered, and
the hosts of a superseded generation stay in this service's instance-type
specifications, where every report about hardware already installed is answered from.
The replayed read now passes.

Cause 1 — FIXED for the configuration this report documents: the catalog publishes
OR-O5R8AD6 (RACK/AVAILABLE/AC/OUTPOST_RACK/HEIGHT_42U/MULTI_RACK, EBS, uplinks
[10,40,100], 13.16 kVA, 1382 lb, three whole c8i hosts), and `GetCatalogItem` resolves
it without any handler change. The replayed read of it (task#3) passes.

Cause 2 — DECLINED. `CatalogItem$PowerKva` targets `CatalogItemPowerKva`, a `float`, so
the figure a read carries is a single-precision value: the two adjacent single-precision
values around the figure in question widen to 14.161998748779297 and
14.161999702453613, and the figure this report expects lies strictly between the second
and the double below it — no value a `float` can hold renders as it. The serialization
itself is faithful, which the newly published configuration proves: its 13.16 kVA
reaches the wire as the recorded decimal exactly, and that read now passes.

Causes 1 and 3 — declined residue: the published SkuCode of the catalog's remaining
configurations is an opaque identity no rule produces and no source in the checkout
names. This report identifies two of the 37 entries (one already published, one added
here) and one further code with none of its figures; the rest keep this service's own
configurations, so a replay of `ListCatalogItems` and of the nine other single reads
still reports them as divergent. They cannot be derived, only guessed, and a figure
guessed under a code AWS publishes would be worse than no row at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: GET /catalog/item/OR-O5R8AD6 (any CatalogItemId the recorded catalog publishes but the emulator's table omits) -> emulator answers 404 NotFoundException; AWS answers 200 with the CatalogItem. Fixture outposts-catalog-get-catalog-item, step task#3 (same for task#4..task#12).
3. Cause 2: GET /catalog/item/OR-H2X6KJ3 -> compare $.CatalogItem.PowerKva; emulator emits 14.161999702453613, AWS emits 14.161999702453612 for the same modelled `float`. Fixture outposts-catalog-get-catalog-item, step task#2.
4. Cause 3: GET /catalog/items -> compare $.CatalogItems element by element against the recording; divergence starts at index 1 (extra OR-G4Q39QN, missing OR-O5R8AD6 and later ids). Fixture outposts-catalog-list-catalog-items, step task#1.
5. Cause 4: GET /instanceTypes with the recorded request's OutpostGenerationFilter=GENERATION_2 -> emulator returns GENERATION_1 whole-host types (c5.24xlarge, c5d.24xlarge, i3en.24xlarge, m5.24xlarge, m5d.24xlarge, r5.24xlarge); the recording returns only GENERATION_2 types (c7i.48xlarge, c8i.96xlarge, m7i.48xlarge, m8i.96xlarge, r7i.48xlarge, r8i.96xlarge). Fixture outposts-catalog-list-orderable-instance-types, step task#1.
