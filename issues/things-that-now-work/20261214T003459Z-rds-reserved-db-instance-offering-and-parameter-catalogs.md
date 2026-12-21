Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-reserved-db-instances-offerings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-reserved-db-instances-offerings rds-engine-default-parameters-filtered-pages-by-marker rds-reset-db-parameter-group-by-name-then-deleted-group-not-found
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Marker
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.Description
Issue-Related: 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: c0386d625f40f04d286ba5ee312c889689880a89

# rds: reserved-DB-instance offering and parameter catalogs are emulator-minted, and the engine-defaults page marker is dropped

## Resolution

Cause 4 is FIXED. A published parameter's `Description` is the ENGINE's own published
documentation of the setting, carried verbatim — for the packet-size setting that is the guidance
the engine distributes with it, three sentences on sizing a packet, not a one-line summary of what
the variable is. The MySQL-compatible vocabulary now carries that text, so every door that reports
a published record (`DescribeDBParameters`, `DescribeEngineDefaultParameters` and the cluster-level
readers of the same table) reports it. The replay key
`rds|DescribeDBParameters|…|Parameters.Parameter.Description` replays clean and that whole fixture
now passes.

Cause 3's `EngineDefaults.Marker` is FIXED, and by the catalogue rather than by the paginator: the
paginator already handed a token back exactly while rows remained, and the filtered page was short
because the published list carried the six character-set settings of the MySQL-compatible
vocabulary and NONE of the three collation settings that pair with them. A character set is stored
as one thing and ordered and compared by a collation OF that set, so a list that publishes a
character-set setting publishes the collation setting beside it; the three are now published
(`collation_connection`, `collation_database`, `collation_server`), each with the engine's own
collation table as the values it admits — the same published table the character-set settings
carry, one level down — the page fills, and the report hands back the same continuation token
the recording carries. Two rows of that page still differ
from the recording in a column the replay withholds; that is the `…EngineDefaults.Parameters.
Parameter[*]` key, which this issue does not carry and which the open issues
20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md (its causes 2, 3 and 8)
and 20261216T232132Z-rds-read-only-reference-catalogs-serve-emulator-authored.md own.

Causes 1 and 2 are DECLINED, on the grounds the same key was declined on before
(20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md,
20261205T211429Z-rds-3-net-new-catalog-and-parameter-read.md): the model fixes the SHAPE of
`ReservedDBInstancesOffering`'s members and states no values; AWS's reserved-instance price list is
published outside this API and moves by Region and by date, and each recorded
`ReservedDBInstancesOfferingId` is a service-minted UUID no rule produces, so the only way to carry
the recorded ids and prices is to write one run's values into the handler. The catalogue is instead
held to being reference data derived once, with stable ids that resolve back to their own row, over
both published terms (`31536000` and `94608000`) crossed with all three `OfferingType` values and
both deployment shapes, with the `Duration` filter selecting on the row's own term — so cause 2's
"publishes no 3-year term" reading is a positional artifact of the recorded order; the term is
published and the filter selects it.

> _Note: this issue was identified against the code base at commit `c0386d625f40f04d286ba5ee312c889689880a89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeReservedDBInstancesOfferings

## Description
Four net-new causes on one service (rds), all on read-only catalog/parameter read paths: the rows the emulator serves are generated per run instead of being AWS's published catalog, and one paginated read drops its page token. Open issues 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored.md, 20261212T191206Z-rds-parameter-and-option-group-queries-drop-the.md and 20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md describe the same family of fault for OTHER operations/keys (and the second one even names the fixture of Cause 3 in its front matter), but the replay reports NO owner for any of the four replay keys below, so none of them is carried by an existing issue and each is filed here.

Cause 1 of 4: DescribeReservedDBInstancesOfferings serves a reserved-offering catalog it mints itself, so every offering id and price differs from the published one.
AWS: Smithy: DescribeReservedDBInstancesOfferings returns ReservedDBInstancesOfferings, each ReservedDBInstancesOffering{ReservedDBInstancesOfferingId 'The offering identifier', DBInstanceClass, Duration 'The duration of the offering in seconds', FixedPrice 'The fixed price charged for this offering', UsagePrice 'The hourly price charged for this offering', CurrencyCode, ProductDescription 'The database engine used by the offering', OfferingType, MultiAZ, RecurringCharges}. The catalog's membership, ordering and per-row prices are AWS-published data (recorded behavior only for the exact rows): for the recorded aurora-mysql/db.r5.large read, position 0 is a 'Partial Upfront' 31536000-second offering whose FixedPrice and hourly RecurringCharge are the published price pair for that term, and position 1 is the 'All Upfront' offering of the same term with its own fixed price and a 0.0 recurring charge. Each offering id is a STABLE catalog identifier (a UUID AWS publishes for that offering), not a per-response value.
Emulator: for the same request it returns offerings whose ReservedDBInstancesOfferingId is a freshly derived/hashed value (e.g. of the form '4a9ff21e-6a6d-5554-40ad-0d675d13bcba' where the catalog publishes '059c43ef-0c5d-4d1c-b35b-818cc1639929') and whose FixedPrice and RecurringChargeAmount are computed rather than looked up — the Partial Upfront row's fixed price comes back roughly 60% of the published one and its hourly recurring charge likewise. All 24 element positions of the response ([0]..[23]) are reported as not matching the recorded elements.
Why: a client that reads an offering id from this list and then calls PurchaseReservedDBInstancesOffering with it, or that quotes reserved-instance cost to a user, works from identifiers that exist in no catalog and from prices the service does not charge; the id is also unstable across runs, so nothing can be cached or asserted on.
Fix: the DescribeReservedDBInstancesOfferings handler's offering catalog — serve AWS's published offering rows (stable ids, fixed/usage prices, recurring charges, terms) for the requested engine/class/offering-type filters instead of synthesising rows and prices.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (4 steps: task#1, task#2, task#6, task#7).

Cause 2 of 4: the same operation publishes no 3-year (94608000-second) term, so a Duration-filtered read returns 1-year rows in its place.
AWS: as Cause 1; Duration is 'The duration of the offering in seconds', and AWS's catalog contains both the 31536000-second (1-year) and 94608000-second (3-year) terms for a class/engine. The recorded mariadb/db.r5.large read's position 1 is an 'All Upfront' offering with Duration 94608000 and the 3-year fixed price.
Emulator: position 1 is an 'All Upfront' offering with Duration 31536000 and a computed fixed price — the 3-year term is absent from the generated catalog entirely, and all 12 element positions ([0]..[11]) of this response diverge.
Why: a client that enumerates terms to choose between 1-year and 3-year reservations never sees the 3-year option, and one that filters on Duration=94608000 gets rows whose Duration contradicts its own filter.
Fix: same component as Cause 1 — the offering catalog must carry every term AWS publishes and the Duration filter must select on the row's real term.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (3 steps: task#3, task#4, task#5).

Cause 3 of 4: DescribeEngineDefaultParameters returns no EngineDefaults.Marker, so a paging client stops after the first page.
AWS: Smithy: DescribeEngineDefaultParameters is @paginated with inputToken Marker, outputToken EngineDefaults.Marker, items EngineDefaults.Parameters, pageSize MaxRecords; EngineDefaults.Marker is 'An optional pagination token provided by a previous EngineDefaults request. If this parameter is specified, the response includes only records beyond the marker, up to the value specified by MaxRecords'. The recorded first page of this filtered, MaxRecords-limited request carries a Marker naming where the next page resumes (this run's value is the base64 token 'dG1wX3RhYmxlX3NpemU='; the requirement is that a Marker member is present whenever parameters remain, not that literal string).
Emulator: the response carries NO EngineDefaults.Marker member at all, and the page's Parameter rows at positions 3 and 17-19 also differ from the engine's own rows (position 3 is the recording's collation parameter whose AllowedValues enumerate the engine's collation names big5_chinese_ci..utf8mb4_0900_ai_ci..).
Why: an SDK paginator or a hand-written marker loop terminates after one page and silently sees only part of the engine defaults, so a client diffing a parameter group against the engine defaults concludes the remaining parameters do not exist.
Fix: the DescribeEngineDefaultParameters handler's pagination — emit EngineDefaults.Marker whenever parameters remain after MaxRecords and the request's Filters are applied, and serve the engine's own parameter rows for the page.
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#1.

Cause 4 of 4: DescribeDBParameters serves an emulator-authored one-line paraphrase as a parameter's Description.
AWS: Smithy: Parameter.Description 'Provides a description of the parameter'; the text is the engine's own published documentation for that parameter. For the packet-size parameter read back in this fixture the recorded Description is the engine's three-sentence text 'This value by default is small, to catch large (possibly incorrect) packets. Must be increased if using large BLOB columns or long strings. As big as largest BLOB.' — the whole string is fixed text with no part interpolated from the request or from state.
Emulator: answers 200 with Description 'The maximum size of one packet or any generated/intermediate string', a paraphrase of its own authorship.
Why: a client that renders parameter documentation to a user, or that pins the catalog text in a golden comparison, shows prose AWS never published for that parameter.
Fix: the DB-parameter catalog backing DescribeDBParameters — carry each parameter's documented Description verbatim instead of generating a summary line.
Traces: rds-reset-db-parameter-group-by-name-then-deleted-group-not-found#task#3.

## Evidence
Cause 1 — rds-catalog-describe-reserved-db-instances-offerings#task#1, DescribeReservedDBInstancesOfferings 200->200 (cluster of 4 steps: task#1, task#2, task#6, task#7): ReservedDBInstancesOffering[0] expected {'ReservedDBInstancesOfferingId': '059c43ef-0c5d-4d1c-b35b-818cc1639929', 'DBInstanceClass': 'db.r5.large', 'Duration': '31536000', 'FixedPrice': '707.0', 'UsagePrice': '0.0', 'CurrencyCode': 'USD', 'ProductDescription': 'aurora-mysql', 'OfferingType': 'Partial Upfront', 'MultiAZ': 'false', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.081', 'RecurringChargeFrequency': 'Hourly'}}}, got {'ReservedDBInstancesOfferingId': '4a9ff21e-6a6d-5554-40ad-0d675d13bcba', ... 'FixedPrice': '423.84', ... 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.04838', 'RecurringChargeFrequency': 'Hourly'}}}; [1] expected {'OfferingType': 'All Upfront', 'FixedPrice': '1385.0', 'ReservedDBInstancesOfferingId': '2f2dc729-cdb0-4071-9edf-f9931fbc4803'}, got {'FixedPrice': '812.37', 'ReservedDBInstancesOfferingId': 'ecca10e5-d7ba-5d39-f6c7-e19a00be96b9'}. Divergence key lists element positions [0]..[23] — the entire list.

Cause 2 — rds-catalog-describe-reserved-db-instances-offerings#task#3, DescribeReservedDBInstancesOfferings 200->200 (cluster of 3 steps: task#3, task#4, task#5): ReservedDBInstancesOffering[0] expected {'ProductDescription': 'mariadb', 'OfferingType': 'Partial Upfront', 'Duration': '31536000', 'FixedPrice': '578.0', 'RecurringChargeAmount': '0.066', 'ReservedDBInstancesOfferingId': '217f6eda-ba90-4826-85bd-ac31c5453a4f'}, got {'FixedPrice': '353.2', 'RecurringChargeAmount': '0.04032', 'ReservedDBInstancesOfferingId': '60b385a5-c42e-e4e0-650d-03fac63ee1b9'}; [1] expected {'Duration': '94608000', 'OfferingType': 'All Upfront', 'FixedPrice': '2287.0'}, got {'Duration': '31536000', 'FixedPrice': '676.97'} — the 3-year term is not served at all. Divergence key lists positions [0]..[11].

Cause 3 — rds-engine-default-parameters-filtered-pages-by-marker#task#1, DescribeEngineDefaultParameters 200->200: $.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Marker missing (expected 'dG1wX3RhYmxlX3NpemU=', got None); EngineDefaults.Parameters.Parameter[3] missing (expected the collation parameter with AllowedValues 'big5_chinese_ci,big5_bin,...,utf8mb4_0900_ai_ci,...'), and [17], [18], [19] likewise diverge.

Cause 4 — rds-reset-db-parameter-group-by-name-then-deleted-group-not-found#task#3, DescribeDBParameters 200->200: $.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.Description value_mismatch — expected 'This value by default is small, to catch large (possibly incorrect) packets. Must be increased if using large BLOB columns or long strings. As big as largest BLOB.', got 'The maximum size of one packet or any generated/intermediate string'.

All four clusters are reported by replay_wire_corpus with stub_path empty and owned_by empty (no existing issue carries these replay keys).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay rds-catalog-describe-reserved-db-instances-offerings#task#1 (also task#2, task#6, task#7) and compare the ReservedDBInstancesOfferings list element by element with the recording — check that each ReservedDBInstancesOfferingId is the published catalog id (and is stable across two runs) and that FixedPrice/UsagePrice/RecurringCharges match the published prices.
3. Cause 2: replay rds-catalog-describe-reserved-db-instances-offerings#task#3 (also task#4, task#5) and check that offerings with Duration 94608000 (3-year) are present and that each returned row's Duration matches the request's Duration filter.
4. Cause 3: replay rds-engine-default-parameters-filtered-pages-by-marker#task#1 and check that the first page carries EngineDefaults.Marker (parameters remain) and that the page's Parameter rows are the engine's own, including the collation parameter at position 3.
5. Cause 4: replay rds-reset-db-parameter-group-by-name-then-deleted-group-not-found#task#3 and compare the returned Parameter.Description against the engine's documented text.
All four must be re-replayed before the issue is closed.
