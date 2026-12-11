// SPDX-License-Identifier: CC0-1.0

//! The breadth tier of the seeded catalog: the rows that make every `FulfillmentOptionType`
//! the model declares reachable from a product, fill the category taxonomy at each of its
//! levels, and carry every `PricingModelType` and `PricingUnitType`.
//!
//! One row is one single-product listing, written out here and turned into a listing, a
//! product, an offer, a set of offer terms and (for some rows) an offer set by
//! [`seed_breadth`] — the same path every other tier's records go through, so no tier's
//! records are shaped differently from another's.

#[allow(unused_imports)]
use super::*;

/// One use case a catalog record states: the value the catalog holds it under, the name it
/// is displayed by and the scenario it describes.
///
/// `UseCase` models all three as required members
/// (`smithy_query(query="shape",shape="UseCase")`), and the description is the record's own
/// prose about where its product applies — so a seeded tier states it beside the rest of the
/// row rather than having [`seed_rows`] compose one.
pub(crate) struct UseCaseSeed<'a> {
    pub value: &'a str,
    pub display_name: &'a str,
    pub description: &'a str,
}

/// One promotional image a catalog record carries: what the image shows, as the creator of
/// the product captions it.
///
/// `PromotionalMedia` is "[e]mbedded promotional media provided by the creator of the
/// product" and `PromotionalEmbeddedImage` carries a `title` and an optional `description`
/// (`smithy_query(query="shape",shape="PromotionalEmbeddedImage")`), so the caption is the
/// creator's own text about that image rather than another member of the record repeated
/// back.
pub(crate) struct PromotionalImageSeed<'a> {
    pub title: &'a str,
    pub description: &'a str,
}

/// One row of the catalog's breadth: a single-product listing whose listing, product,
/// offer, offer terms and (for every third row) offer set are all derived from this row.
///
/// Why the catalog holds more listings than the six written out above:
///
/// * `SearchListings` is `@paginated` with `maxResults` defaulting to **25** and returns
///   `nextToken` "[i]f nextToken is returned, there are more results available"
///   (`smithy_query(query="operation",operation="SearchListings")`), so a catalog of fewer
///   than 26 listings can never truncate a default-sized page and a paginating client would
///   never be handed the token that fetches a second page.
/// * `FulfillmentOption` is a union with one member per `FulfillmentOptionType`, so every
///   type the model declares has to be reachable from some product — otherwise a client
///   following one fulfillment path finds no product that takes it.
/// * The category taxonomy is a tree ([`CATEGORY_TAXONOMY`]), so listings have to sit at its
///   subcategories — at every level of them — for a `CATEGORY` facet value to have a
///   `parent` to report, and for a parent to have one of its own.
pub(super) struct BreadthRow {
    /// The slug every id of this row's records is built from.
    pub(super) slug: &'static str,
    pub(super) name: &'static str,
    pub(super) short_description: &'static str,
    /// The record's own detailed description, as `GetListingOutput$longDescription` ("A
    /// detailed description of what the listing offers, in paragraph format") carries it.
    pub(super) long_description: &'static str,
    /// The use cases the record states, which `GetListingOutput$useCases` carries, and NONE
    /// for a record that states no use case: the required list is then empty rather than
    /// carrying a scenario the record never stated.
    pub(super) use_cases: &'static [UseCaseSeed<'static>],
    /// The promotional images the record carries, each with the creator's own caption.
    pub(super) promotional_media: &'static [PromotionalImageSeed<'static>],
    /// The taxonomy categories the listing is classified under; each one's ancestors come
    /// with it through [`classified_under`]. A record may sit at more than one category
    /// (`CategoryList` holds up to 30), and then carries every one of their paths.
    pub(super) categories: &'static [&'static str],
    /// The `FulfillmentOptionType`s its single product is fulfilled through — the options
    /// the record itself offers, and what its `deployedOnAws` follows
    /// ([`Product::deployed_on_aws`]). A record that is delivered one way names one type; one
    /// a seller offers through two routes names both.
    pub(super) fulfillment: &'static [&'static str],
    /// The key features this record offers customers, which is what `highlights` ("A list of
    /// key features that the listing offers to customers") carries for both its listing and
    /// its product. Stated per record, because a feature is something the product DOES — not
    /// something derivable from how it is classified or delivered.
    pub(super) highlights: &'static [&'static str],
    /// The `PricingModelType` its offer is sold under, read off what the record is and how it
    /// is delivered rather than from the row's position in the model's enum.
    pub(super) pricing_model: &'static str,
    /// The `PricingUnitType` its offer's pricing is expressed in: the billing dimension its
    /// terms meter or size the entitlement by.
    pub(super) pricing_unit: &'static str,
}

/// The catalog's breadth rows, one listing each.
///
/// The set spans every top-level category of [`CATEGORY_TAXONOMY`], categories at each of
/// its three levels, every `FulfillmentOptionType` the model declares, every
/// `PricingModelType` and `PricingUnitType` and — through the deployment each fulfillment
/// implies — all three `DeployedOnAwsStatus` values; the records themselves are this
/// emulator's own seed data.
pub(super) const BREADTH_ROWS: &[BreadthRow] = &[
    BreadthRow {
        slug: "aurora-linux-hardened",
        name: "Aurora Hardened Linux",
        short_description: "Hardened Linux images with CIS benchmark profiles applied.",
        long_description: "Every build applies the CIS Level 1 profile, enables the audit \
                           daemon and carries a signed attestation of the controls it \
                           remediated. Patches land monthly, and each release keeps its \
                           predecessor available for thirty days so a rollback needs no \
                           rebuild.",
        use_cases: &[UseCaseSeed {
            value: "regulated-workload-baseline",
            display_name: "Regulated workload baseline",
            description: "Start regulated workloads from a base whose controls are already \
                          remediated and attested.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Benchmark report",
            description: "The benchmark report a completed build publishes.",
        }],
        highlights: &[
            "CIS Level 1 and Level 2 benchmark profiles",
            "Unattended security patching on first boot",
            "FIPS-validated cryptographic modules",
        ],
        // An image the buyer runs: charged for the hosts it runs on.
        pricing_model: "USAGE",
        pricing_unit: "HOSTS",
        categories: &["operating-systems"],
        // Two routes this record offers: the image itself, and the Image Builder component
        // that bakes it into the buyer's own image.
        fulfillment: &["AMAZON_MACHINE_IMAGE", "EC2_IMAGE_BUILDER_COMPONENT"],
    },
    BreadthRow {
        slug: "borealis-market-data",
        name: "Borealis Market Data Feed",
        short_description: "End-of-day and intraday reference prices for listed equities.",
        long_description: "Prices are consolidated from twelve venues onto one symbology, \
                           adjusted for corporate actions and published with a per-symbol \
                           audit trail. Intraday snapshots arrive every fifteen minutes; the \
                           end-of-day file is final within ninety minutes of the closing \
                           auction.",
        use_cases: &[UseCaseSeed {
            value: "portfolio-valuation",
            display_name: "Portfolio valuation",
            description: "Value a book of listed equities each evening from one consolidated, \
                          adjusted price file.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Symbol coverage",
            description: "The venues and symbols one daily file covers.",
        }],
        highlights: &[
            "Corporate action adjusted price history",
            "Intraday snapshots every five minutes",
            "Cross-venue instrument identifiers",
        ],
        // A data subscription: the contract is sized by the data it covers.
        pricing_model: "CONTRACT",
        pricing_unit: "DATA",
        // Two leaves of one subtree: the listing carries both paths, so its categories run
        // three levels deep and name two sibling subcategories.
        categories: &["market-data", "reference-data"],
        fulfillment: &["DATA_EXCHANGE"],
    },
    BreadthRow {
        slug: "cirrus-waf",
        name: "Cirrus Web Application Firewall",
        short_description: "Managed web application firewall rules for edge and VPC traffic.",
        long_description: "The managed rule groups cover the OWASP top ten, credential \
                           stuffing and known bad bots, and the research team updates them \
                           without a redeploy. A rule can be run in count mode first, and \
                           every decision is sampled to the buyer's own log bucket.",
        use_cases: &[UseCaseSeed {
            value: "edge-protection",
            display_name: "Edge protection",
            description: "Put maintained rules in front of a public web tier without writing \
                          them.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Rule console",
            description: "A rule group running in count mode before it blocks anything.",
        }],
        highlights: &[
            "Managed rule groups updated daily",
            "Bot and credential-stuffing detection",
            "Per-rule request sampling and dashboards",
        ],
        // Inspection at the edge, charged for the traffic it inspects.
        pricing_model: "USAGE",
        pricing_unit: "BANDWIDTH",
        categories: &["security"],
        fulfillment: &["CLOUDFORMATION_TEMPLATE"],
    },
    BreadthRow {
        slug: "delta-vision-labeler",
        name: "Delta Vision Labeler",
        short_description: "Image classification models for industrial inspection.",
        long_description: "The model family is trained on sixty thousand annotated inspection \
                           frames and separates surface defects from benign variation at a \
                           published precision and recall per class. A calibration set ships \
                           with it, so drift can be measured against the baseline rather than \
                           guessed at.",
        // A record whose creator states NO use case, so this row's listing serves
        // `useCases` as the empty list: a use case is content the record states, and a
        // catalog whose every record stated one would never serve the required list's empty
        // form.
        use_cases: &[],
        promotional_media: &[PromotionalImageSeed {
            title: "Inspection review",
            description: "A reviewer confirming a flagged frame against its score.",
        }],
        highlights: &[
            "Defect classes trained on factory imagery",
            "Batch and real-time inference endpoints",
            "Confidence scores with bounding boxes",
        ],
        // Inference charged per request.
        pricing_model: "USAGE",
        pricing_unit: "REQUESTS",
        categories: &["computer-vision"],
        fulfillment: &["SAGEMAKER_MODEL"],
    },
    BreadthRow {
        slug: "equinox-fleet-telemetry",
        name: "Equinox Fleet Telemetry",
        short_description: "Telemetry ingestion and alerting for connected equipment.",
        long_description: "Equipment reports over MQTT or HTTPS, and every message is \
                           validated against its own fleet's schema before it is stored. \
                           Alert rules evaluate on a rolling window, and an engineer can \
                           replay thirty days of one unit's history to confirm a rule before \
                           it pages anyone.",
        use_cases: &[UseCaseSeed {
            value: "predictive-maintenance",
            display_name: "Predictive maintenance",
            description: "Raise a work order when one unit's readings drift away from its \
                          peers.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Fleet overview",
            description: "One fleet's units with the alerts raised against them.",
        }],
        highlights: &[
            "Device shadows with offline buffering",
            "Threshold and anomaly alert rules",
            "Fleet-wide firmware rollout tracking",
        ],
        // A subscription sized by the number of connected devices it covers.
        pricing_model: "CONTRACT",
        pricing_unit: "UNITS",
        categories: &["iot-analytics"],
        // A hosted service the buyer subscribes to, reachable through its own API as well.
        fulfillment: &["SAAS", "API"],
    },
    BreadthRow {
        slug: "aurora-object-vault",
        name: "Aurora Object Vault",
        short_description: "Immutable object storage with compliance retention.",
        long_description: "Objects are written once and sealed under a retention clock no \
                           operator can shorten, and a background scrubber reports every \
                           checksum mismatch it finds. Legal holds are independent of \
                           retention, so a hold outlives the clock it was placed against.",
        use_cases: &[UseCaseSeed {
            value: "regulatory-archive",
            display_name: "Regulatory archive",
            description: "Keep records for a statutory period with evidence that nothing was \
                          rewritten.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Retention view",
            description: "A sealed object with its retention clock and any hold on it.",
        }],
        highlights: &[
            "Write-once retention locks per bucket",
            "Server-side encryption with your own keys",
            "Legal hold and audit export",
        ],
        // Charged for the data it stores.
        pricing_model: "USAGE",
        pricing_unit: "DATA",
        categories: &["storage"],
        // A container image and the Helm chart that installs it.
        fulfillment: &["CONTAINER", "HELM"],
    },
    BreadthRow {
        slug: "borealis-health-atlas",
        name: "Borealis Health Atlas",
        short_description: "De-identified claims and prescription records for research.",
        long_description: "The cohort follows eighteen million de-identified lives with \
                           linked claims, prescriptions and outcomes, re-certified by an \
                           external statistician each quarter. Small cells are suppressed \
                           before publication, and every field carries its own provenance \
                           note.",
        use_cases: &[UseCaseSeed {
            value: "comparative-effectiveness",
            display_name: "Comparative effectiveness research",
            description: "Compare treatment pathways across a longitudinal, de-identified \
                          cohort.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Cohort explorer",
            description: "Cohort counts as they read after small-cell suppression.",
        }],
        highlights: &[
            "Longitudinal patient journeys over ten years",
            "HIPAA de-identification certified annually",
            "Claims joined to prescription fills",
        ],
        // A data subscription: the contract is sized by the data it covers.
        pricing_model: "CONTRACT",
        pricing_unit: "DATA",
        categories: &["healthcare-life-sciences-data"],
        fulfillment: &["DATA_EXCHANGE"],
    },
    BreadthRow {
        slug: "cirrus-secrets-broker",
        name: "Cirrus Secrets Broker",
        short_description: "Short-lived credential brokering for cluster workloads.",
        long_description: "A workload exchanges its own identity for a credential that \
                           expires in minutes, so nothing long-lived is mounted beside it. \
                           Every exchange is written to an append-only log with the identity \
                           that asked, what it asked for and the lifetime it was granted.",
        use_cases: &[UseCaseSeed {
            value: "secret-free-workloads",
            display_name: "Secret-free workloads",
            description: "Take long-lived credentials out of running workloads without \
                          changing their code.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Exchange log",
            description: "The exchanges recorded for one namespace over an hour.",
        }],
        highlights: &[
            "Credentials minted per workload identity",
            "Automatic rotation without redeploys",
            "Audit trail of every credential issued",
        ],
        // Charged for the hosts whose workloads it brokers for.
        pricing_model: "USAGE",
        pricing_unit: "HOSTS",
        categories: &["security"],
        fulfillment: &["HELM"],
    },
    BreadthRow {
        slug: "delta-speech-studio",
        name: "Delta Speech Studio",
        short_description: "Speech transcription and diarisation for contact centres.",
        long_description: "Transcription runs with speaker diarisation, a confidence figure \
                           per word and a redaction pass that masks spoken card and account \
                           numbers. A custom vocabulary can be supplied per queue, which \
                           raises accuracy on product names without retraining.",
        use_cases: &[UseCaseSeed {
            value: "quality-monitoring",
            display_name: "Contact centre quality monitoring",
            description: "Score a sample of each day's calls against a scripted quality \
                          rubric.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Transcript view",
            description: "A diarised transcript with its redactions in place.",
        }],
        highlights: &[
            "Speaker diarisation for multi-party calls",
            "Custom vocabulary per queue",
            "Word-level timestamps and confidence",
        ],
        // Training and inference charged per request.
        pricing_model: "USAGE",
        pricing_unit: "REQUESTS",
        categories: &["speech-recognition"],
        fulfillment: &["SAGEMAKER_ALGORITHM"],
    },
    BreadthRow {
        slug: "equinox-grid-forecast",
        name: "Equinox Grid Forecast",
        short_description: "Load and generation forecasting for energy networks.",
        long_description: "Forecasts are issued every half hour for horizons from one hour to \
                           ten days, with a probabilistic band beside each central estimate. \
                           Every issue is archived with the weather inputs it used, so a \
                           settlement dispute can be re-run against what was known at the \
                           time.",
        use_cases: &[UseCaseSeed {
            value: "day-ahead-bidding",
            display_name: "Day-ahead bidding",
            description: "Size a day-ahead position from a forecast whose uncertainty is \
                          published with it.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Forecast bands",
            description: "One issue's central estimate inside its uncertainty band.",
        }],
        highlights: &[
            "Day-ahead and intraday forecast horizons",
            "Weather-adjusted demand curves",
            "Backtesting against metered history",
        ],
        // An API charged per call.
        pricing_model: "USAGE",
        pricing_unit: "REQUESTS",
        categories: &["energy"],
        fulfillment: &["API"],
    },
    BreadthRow {
        slug: "aurora-build-cache",
        name: "Aurora Build Cache",
        short_description: "Distributed build caching for large monorepos.",
        long_description: "Compiler and test outputs are addressed by the hash of their \
                           inputs, so a second build of unchanged code fetches instead of \
                           compiling. The store is tenant-scoped, and a poisoned entry can be \
                           evicted by input hash without clearing everything else.",
        use_cases: &[UseCaseSeed {
            value: "monorepo-integration",
            display_name: "Monorepo continuous integration",
            description: "Cut the build time of a large monorepo by reusing unchanged \
                          outputs.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Hit report",
            description: "Which steps of a run were fetched rather than rebuilt.",
        }],
        highlights: &[
            "Content-addressed artefact reuse across branches",
            "Remote execution for cold caches",
            "Cache hit reporting per pipeline",
        ],
        // Free to install: the buyer pays nothing for the add-on itself.
        pricing_model: "FREE",
        pricing_unit: "UNITS",
        categories: &["application-development"],
        fulfillment: &["EKS_ADD_ON"],
    },
    BreadthRow {
        slug: "borealis-climate-grid",
        name: "Borealis Climate Grid",
        short_description: "Gridded climate observations and reanalysis series.",
        long_description: "Observations and reanalysis are regridded onto one nine-kilometre \
                           lattice, so a model reads them without resampling. The series runs \
                           from 1979 to the current month and is versioned: a correction is \
                           published as a new version rather than rewritten in place.",
        use_cases: &[UseCaseSeed {
            value: "physical-risk-scoring",
            display_name: "Physical risk scoring",
            description: "Score a portfolio of sites against one consistent gridded \
                          history.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Grid viewer",
            description: "One variable rendered on the published lattice.",
        }],
        highlights: &[
            "Half-degree global grids since 1950",
            "Reanalysis and observation series aligned",
            "Zarr and NetCDF distributions",
        ],
        // Published at no charge, in the data it distributes.
        pricing_model: "FREE",
        pricing_unit: "DATA",
        categories: &["environmental-data"],
        fulfillment: &["DATA_EXCHANGE"],
    },
    BreadthRow {
        slug: "cirrus-migration-studio",
        name: "Cirrus Migration Studio",
        short_description: "Assessment and replatforming services for legacy estates.",
        long_description: "A four-week assessment inventories the estate, ranks its \
                           applications by the effort each move takes and produces a wave plan \
                           with named owners. The delivery team then moves the first wave \
                           alongside the buyer's own engineers, who keep the runbooks that \
                           come out of it.",
        use_cases: &[UseCaseSeed {
            value: "datacentre-exit",
            display_name: "Datacentre exit",
            description: "Plan and run the first waves of a datacentre exit from an \
                          inventoried estate.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Wave plan",
            description: "An inventoried estate ranked into waves with named owners.",
        }],
        highlights: &[
            "Estate discovery and dependency mapping",
            "Wave plan with cutover runbooks",
            "Hypercare for the first month after cutover",
        ],
        // An engagement sold as a contract, in units of work.
        pricing_model: "CONTRACT",
        pricing_unit: "UNITS",
        categories: &["migration"],
        fulfillment: &["PROFESSIONAL_SERVICES"],
    },
    BreadthRow {
        slug: "delta-forms-reader",
        name: "Delta Forms Reader",
        short_description: "Document understanding for structured and semi-structured forms.",
        long_description: "The reader extracts key-value pairs, tables and checkboxes, and \
                           returns the page coordinates of every value so a reviewer can see \
                           where it came from. A field below a configurable confidence is \
                           routed to a human queue instead of being accepted.",
        use_cases: &[UseCaseSeed {
            value: "invoice-intake",
            display_name: "Invoice intake",
            description: "Turn scanned supplier invoices into reviewed, structured records.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Extraction review",
            description: "Extracted values highlighted on the page they came from.",
        }],
        highlights: &[
            "Table and key-value extraction from scans",
            "Handwriting recognition on form fields",
            "Confidence thresholds per extracted field",
        ],
        // Inference charged per request.
        pricing_model: "USAGE",
        pricing_unit: "REQUESTS",
        categories: &["natural-language-processing"],
        fulfillment: &["SAGEMAKER_MODEL"],
    },
    BreadthRow {
        slug: "equinox-retail-planner",
        name: "Equinox Retail Planner",
        short_description: "Assortment and replenishment planning for retailers.",
        long_description: "Planners build assortments by store cluster, and the replenishment \
                           engine proposes orders from the sell-through of comparable stores \
                           rather than from a chain-wide average. Each proposal shows the \
                           demand signal behind it, and a planner's override is kept with its \
                           reason.",
        use_cases: &[UseCaseSeed {
            value: "seasonal-assortment",
            display_name: "Seasonal assortment planning",
            description: "Plan a season per store cluster and replenish it from local \
                          sell-through.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Cluster plan",
            description: "One store cluster's plan beside the signal behind it.",
        }],
        highlights: &[
            "Store-level assortment recommendations",
            "Replenishment plans from live sell-through",
            "Promotion lift modelling",
        ],
        // Seller-hosted software licensed per planner using it.
        pricing_model: "CONTRACT",
        pricing_unit: "USERS",
        categories: &["retail"],
        fulfillment: &["SAAS"],
    },
    BreadthRow {
        slug: "aurora-golden-images",
        name: "Aurora Golden Images",
        short_description: "Image pipeline components for compliant base images.",
        long_description: "The components install the agent set, apply the hardening profile \
                           and run a verification step that fails the pipeline when a control \
                           is missing. Each component is versioned, so a pipeline pins the \
                           exact revision it was tested against.",
        use_cases: &[UseCaseSeed {
            value: "compliant-base-images",
            display_name: "Compliant base images",
            description: "Bake a compliant base in your own pipeline and prove the controls \
                          are present.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Pipeline run",
            description: "A run whose verification step passed every control.",
        }],
        highlights: &[
            "Hardening components for Image Builder recipes",
            "Compliance evidence written to the build log",
            "Versioned components pinned per recipe",
        ],
        // The buyer builds under licences it already owns.
        pricing_model: "BYOL",
        pricing_unit: "UNITS",
        categories: &["infrastructure-as-code"],
        fulfillment: &["EC2_IMAGE_BUILDER_COMPONENT"],
    },
    BreadthRow {
        slug: "borealis-spectrum-usage",
        name: "Borealis Spectrum Usage",
        short_description: "Mobile network coverage and spectrum usage records.",
        long_description: "Coverage and occupancy are published per cell and per band, \
                           aggregated from drive tests and crowd-sourced measurements with \
                           the sample count beside each figure. Deliveries are monthly, and \
                           the prior twelve months stay addressable for comparison.",
        use_cases: &[UseCaseSeed {
            value: "network-planning",
            display_name: "Network planning",
            description: "Compare measured coverage against plan before committing a build \
                          programme.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Coverage map",
            description: "Measured coverage for one band with its sample counts.",
        }],
        highlights: &[
            "Cell-level coverage polygons per operator",
            "Spectrum assignments with licence expiry",
            "Monthly refresh with change deltas",
        ],
        // A data subscription: the contract is sized by the data it covers.
        pricing_model: "CONTRACT",
        pricing_unit: "DATA",
        categories: &["telecommunications-data"],
        fulfillment: &["DATA_EXCHANGE"],
    },
    BreadthRow {
        slug: "cirrus-observability",
        name: "Cirrus Observability Stack",
        short_description: "Metrics, traces and log correlation for microservices.",
        long_description: "Metrics, traces and logs are correlated on one request identifier, \
                           so a latency spike opens onto the traces and log lines behind it. \
                           Retention is set per signal, and cardinality limits are enforced \
                           at ingest rather than discovered on an invoice.",
        use_cases: &[UseCaseSeed {
            value: "latency-investigation",
            display_name: "Latency investigation",
            description: "Follow a latency regression from a dashboard to the request that \
                          caused it.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Correlated view",
            description: "A spike opened onto the requests behind it.",
        }],
        highlights: &[
            "Trace-to-log correlation on one timeline",
            "Service level objective burn-rate alerts",
            "Cardinality guards on metric ingestion",
        ],
        // Charged for the hosts it observes.
        pricing_model: "USAGE",
        pricing_unit: "HOSTS",
        categories: &["monitoring"],
        fulfillment: &["HELM"],
    },
    BreadthRow {
        slug: "delta-crm-sync",
        name: "Delta CRM Sync",
        short_description: "Two-way synchronisation between CRM and billing systems.",
        long_description: "Records flow both ways on a field-level map, and a conflicting edit \
                           is resolved by a rule the administrator chooses rather than by \
                           whichever write arrived last. Each run keeps a result per record, \
                           and a failed record can be replayed on its own.",
        use_cases: &[UseCaseSeed {
            value: "quote-to-cash",
            display_name: "Quote to cash",
            description: "Keep accounts, opportunities and invoices consistent across two \
                          systems of record.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Field map",
            description: "The field map between two systems, with its conflict rules.",
        }],
        highlights: &[
            "Field-level mapping with conflict rules",
            "Replay of failed synchronisations",
            "Change history per synchronised record",
        ],
        // Seller-hosted software sold in capability tiers.
        pricing_model: "CONTRACT",
        pricing_unit: "TIERS",
        categories: &["crm"],
        fulfillment: &["SAAS"],
    },
    BreadthRow {
        slug: "equinox-hpc-solver",
        name: "Equinox HPC Solver",
        short_description: "Finite element solver for structural simulation.",
        long_description: "The solver spreads a model across nodes over the cluster's \
                           high-speed interconnect and checkpoints each load step, so a long \
                           run survives the loss of a node. Results are written in a \
                           documented format other post-processors already read.",
        use_cases: &[UseCaseSeed {
            value: "certification-runs",
            display_name: "Structural certification runs",
            description: "Run certification load cases overnight and restart one without \
                          losing finished steps.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Solver progress",
            description: "A multi-node run with the load steps it has finished.",
        }],
        highlights: &[
            "Implicit and explicit solvers in one image",
            "MPI scaling across cluster placement groups",
            "Checkpoint and restart of long runs",
        ],
        // Run under the licences the buyer already holds, per solver host.
        pricing_model: "BYOL",
        pricing_unit: "HOSTS",
        categories: &["high-performance-computing"],
        fulfillment: &["AMAZON_MACHINE_IMAGE"],
    },
    BreadthRow {
        slug: "aurora-training-labs",
        name: "Aurora Training Labs",
        short_description: "Instructor-led enablement for platform engineering teams.",
        long_description: "Each cohort of twelve engineers works through graded labs in a \
                           sandbox of its own, with an instructor present at every session and \
                           an assessment at the end. The labs stay open for four weeks \
                           afterwards, so a team can repeat the exercises unaided.",
        use_cases: &[UseCaseSeed {
            value: "team-enablement",
            display_name: "Platform team enablement",
            description: "Bring a team to a measured baseline before it takes a system on.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Lab workspace",
            description: "A graded lab as an engineer taking it sees it.",
        }],
        highlights: &[
            "Hands-on labs in a sandbox account",
            "Curriculum tailored to your platform",
            "Knowledge check and completion report",
        ],
        // An engagement sold as a contract, in units of delivered training.
        pricing_model: "CONTRACT",
        pricing_unit: "UNITS",
        categories: &["training"],
        fulfillment: &["PROFESSIONAL_SERVICES"],
    },
    BreadthRow {
        slug: "borealis-data-prep",
        name: "Borealis Data Prep Studio",
        short_description: "Profiling, cleansing and join authoring for analytics data sets.",
        long_description: "An analyst profiles a source, authors cleansing and join steps as a \
                           recipe, and publishes the recipe as a scheduled job once it has \
                           been reviewed. Each run records the rows it rejected and the rule \
                           that rejected them, so a report can show the quality of what it was \
                           built from.",
        use_cases: &[UseCaseSeed {
            value: "analytics-onboarding",
            display_name: "Analytics data onboarding",
            description: "Prepare a new source for analysis with a reviewed, repeatable \
                          recipe.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Recipe editor",
            description: "A recipe under review before it is scheduled.",
        }],
        highlights: &[
            "Column profiles with outlier detection",
            "Join authoring against sampled data",
            "Repeatable recipes promoted between environments",
        ],
        // Seller-hosted software charged for the analysts using it.
        pricing_model: "USAGE",
        pricing_unit: "USERS",
        // Both sibling leaves of Data Analytics, so the listing carries the taxonomy's
        // deepest path twice over: four categories across three levels.
        categories: &["data-integration", "data-preparation"],
        fulfillment: &["SAAS"],
    },
    BreadthRow {
        slug: "cirrus-query-lens",
        name: "Cirrus Query Lens",
        short_description: "Interactive dashboards over warehouse and lakehouse tables.",
        long_description: "Dashboards query the warehouse directly, and a result cache keyed by \
                           the query and the table version keeps a shared dashboard from \
                           re-scanning for every viewer. Row-level rules are evaluated in the \
                           query itself rather than in the browser.",
        use_cases: &[UseCaseSeed {
            value: "self-service-reporting",
            display_name: "Self-service reporting",
            description: "Give analysts dashboards over governed tables without copying \
                          data.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Dashboard view",
            description: "A shared dashboard answered from the result cache.",
        }],
        highlights: &[
            "Push-down queries to the warehouse",
            "Row-level access from your directory groups",
            "Scheduled dashboard snapshots by email",
        ],
        // Licensed per dashboard author and viewer.
        pricing_model: "CONTRACT",
        pricing_unit: "USERS",
        categories: &["data-visualization"],
        fulfillment: &["CONTAINER"],
    },
    BreadthRow {
        slug: "delta-bid-shaper",
        name: "Delta Bid Shaper",
        short_description: "Bid shaping and traffic filtering for real-time bidding links.",
        long_description: "The module scores each bid request against the buyer's own \
                           suppression lists and shapes the bid before it leaves the link, so \
                           a campaign stops paying for traffic it would have discarded after \
                           the auction. Every decision is counted against the rule that made \
                           it, and the counts are readable per link.",
        use_cases: &[UseCaseSeed {
            value: "bid-shaping",
            display_name: "Bid shaping",
            description: "Shape bids on the link rather than discarding won impressions \
                          afterwards.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Decision counters",
            description: "The decisions one link's rules made over an hour.",
        }],
        highlights: &[
            "Per-link suppression lists",
            "Decision counters per rule",
            "Shaping applied before the bid leaves the link",
        ],
        // A module charged for the bid requests it shapes.
        pricing_model: "USAGE",
        pricing_unit: "REQUESTS",
        categories: &["media-entertainment"],
        fulfillment: &["RTB_MODULE"],
    },
    BreadthRow {
        slug: "equinox-sidecar-proxy",
        name: "Equinox Sidecar Proxy",
        short_description: "A mesh sidecar proxy published as a public container image.",
        long_description: "The proxy terminates mutual TLS for a workload and exports the \
                           connection metrics the mesh control plane reads, without the \
                           workload holding a certificate of its own. Images are published \
                           for every supported architecture under one tag, so a cluster pulls \
                           the same tag wherever it runs.",
        use_cases: &[UseCaseSeed {
            value: "mesh-sidecar",
            display_name: "Service mesh sidecar",
            description: "Terminate mutual TLS beside a workload that holds no certificate.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Connection metrics",
            description: "The connections one sidecar terminated over a release.",
        }],
        highlights: &[
            "Mutual TLS termination beside the workload",
            "Multi-architecture images under one tag",
            "Connection metrics exported to the control plane",
        ],
        // Published at no charge: the image itself is free to pull.
        pricing_model: "FREE",
        pricing_unit: "UNITS",
        categories: &["application-development"],
        fulfillment: &["ECR_PUBLIC"],
    },
    BreadthRow {
        slug: "aurora-claims-signals",
        name: "Aurora Claims Signals",
        short_description: "Curated claims and procedure signals delivered as a service.",
        long_description: "The seller curates claims and procedure signals from its own \
                           panel, de-identifies them and delivers each agreed extract to the \
                           recipients the buyer names, on the cadence the agreement sets. \
                           Nothing is deployed: the buyer receives the data and keeps its own \
                           copy.",
        use_cases: &[UseCaseSeed {
            value: "cost-of-care-benchmarks",
            display_name: "Cost of care benchmarks",
            description: "Benchmark procedure costs against a curated national panel.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Panel coverage",
            description: "The panel the signals are curated from, by region.",
        }],
        highlights: &[
            "De-identified claims and procedure signals",
            "Delivery cadence set by the agreement",
            "Coverage stated per region",
        ],
        // A data subscription sized by the data it covers.
        pricing_model: "CONTRACT",
        pricing_unit: "DATA",
        categories: &["healthcare-life-sciences-data"],
        fulfillment: &["DATA_AS_A_SERVICE"],
    },
    BreadthRow {
        slug: "borealis-edge-inspect",
        name: "Borealis Edge Inspect",
        short_description: "Seller-hosted security service edge reached from your own VPC.",
        long_description: "Egress from the buyer's VPC is routed to the seller's inspection \
                           plane, which applies the buyer's policy and logs every verdict \
                           against the connection that caused it. The plane runs on the \
                           seller's side of the connection, so the buyer deploys nothing \
                           beyond the route.",
        use_cases: &[UseCaseSeed {
            value: "egress-inspection",
            display_name: "Egress inspection",
            description: "Inspect outbound traffic from a VPC without running the inspection \
                          plane yourself.",
        }],
        promotional_media: &[PromotionalImageSeed {
            title: "Verdict log",
            description: "The verdicts one policy produced over a day of egress.",
        }],
        highlights: &[
            "Policy applied on the seller's inspection plane",
            "Verdicts logged per connection",
            "No inspection host to run in your account",
        ],
        // Charged for the traffic it inspects, under a contract.
        pricing_model: "CONTRACT",
        pricing_unit: "BANDWIDTH",
        categories: &["telecommunications"],
        fulfillment: &["AWS_VPC_SSE_CONNECT"],
    },
];
