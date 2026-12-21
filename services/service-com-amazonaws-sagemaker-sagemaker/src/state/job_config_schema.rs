// SPDX-License-Identifier: CC0-1.0

//! The JOB CONFIG SCHEMA slice of this service's state: the schemas a model-customization
//! job's `JobConfigDocument` has to conform to, the ones `DescribeJobSchemaVersion` reports
//! and `CreateJob` admits a document against, under the versions `ListJobSchemaVersions`
//! lists for a job category.
//!
//! `CreateJob`'s own doc: "Before creating a job, call `ListJobSchemaVersions` and
//! `DescribeJobSchemaVersion` to retrieve the configuration schema for your job category.
//! The `JobConfigDocument` must conform to the schema specified by
//! `JobConfigSchemaVersion`." So a schema is addressed by the PAIR a request carries — the
//! job category and the version within it, which is why both readers take `JobCategory` as a
//! required member — and it is stated once here: the listing publishes a category's
//! versions, the reader reports the schema of one pair and the create judges a document
//! against the schema of the pair its own request names, so no two of them can describe
//! different schemas.
//!
//! # What a schema requires
//!
//! A schema states the properties a conforming document carries, and whether it allows any
//! other. A non-conforming document is answered with the schema layer's own diagnostic, and
//! that diagnostic is the evidence for what a schema declares: its required properties, and
//! whether it allows others
//! (`object instance has properties which are not allowed by the schema`). Where no
//! recording evidences a category's schema, the catalogue claims only what every evidenced
//! schema shares ([`WORKLOAD_CORE_PROPERTIES`]) and allows the rest, so a document written
//! against that category's real schema is not refused for a property this emulator never saw
//! published. The INNER shape of a property is not evidenced by any recording and is
//! therefore not claimed: a document carrying the properties the schema names conforms.

/// One job configuration schema this service publishes: the version it is published under
/// and what a conforming `JobConfigDocument` carries.
#[derive(Clone, Copy, Debug)]
pub struct PublishedSchema {
    /// The `JobSchemaVersion` the schema is published under (`pattern ^\d+\.\d+\.\d+$`).
    pub version: &'static str,
    /// The properties a conforming document has to carry, in the order the schema layer's
    /// diagnostic lists them (a total order on the names, so one document is refused with
    /// one sentence however its own members happened to be ordered).
    pub required_properties: &'static [&'static str],
    /// Whether the schema allows a property it does not name. A closed schema is one a
    /// recording shows refusing an unknown property; an open one is a category whose
    /// published schema no recording covers.
    pub allows_other_properties: bool,
}

/// The properties a FINE-TUNING category's schema requires: the agent, the data in and out,
/// the model package the customization starts from and the training settings.
///
/// Read off the recorded schema diagnostic for such a category, which lists exactly these as
/// the document's required properties and allows no other.
const FINE_TUNING_PROPERTIES: [&str; 5] = [
    "AgentConfig",
    "InputDataConfig",
    "ModelPackageConfig",
    "OutputDataConfig",
    "TrainingConfig",
];

/// The properties a DATA QUALITY EVALUATION schema requires: the evaluation to run, and the
/// data it reads and writes.
///
/// Read off the recorded configuration document such a job is accepted with, which carries
/// exactly these.
const DATA_QUALITY_PROPERTIES: [&str; 3] = [
    "EvaluationConfig",
    "InputDataConfig",
    "OutputDataConfig",
];

/// The properties EVERY evidenced schema requires: a job reads input data and writes output
/// data whatever workload its category runs. The schema of a category no recording covers
/// requires these and allows whatever else that category's own schema declares, so such a
/// document is never refused for a property this emulator cannot have published.
const WORKLOAD_CORE_PROPERTIES: [&str; 2] = ["InputDataConfig", "OutputDataConfig"];

/// The schemas published for the fine-tuning categories, LATEST FIRST.
const FINE_TUNING_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "1.0.0",
    required_properties: &FINE_TUNING_PROPERTIES,
    allows_other_properties: false,
}];

/// The schemas published for `DataQualityEvaluation`, LATEST FIRST. Its published version is
/// the one a recorded `CreateJob` of that category is accepted under.
const DATA_QUALITY_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "3.0.0",
    required_properties: &DATA_QUALITY_PROPERTIES,
    allows_other_properties: true,
}];

/// The schemas published for a category whose own schema no recording covers, LATEST FIRST.
const WORKLOAD_CORE_SCHEMAS: [PublishedSchema; 1] = [PublishedSchema {
    version: "1.0.0",
    required_properties: &WORKLOAD_CORE_PROPERTIES,
    allows_other_properties: true,
}];

/// The catalogue, keyed by `JobCategory`: which schemas this service publishes for each
/// category the model declares, LATEST FIRST — the order `ListJobSchemaVersions` walks them
/// in, so the first entry is the schema `DescribeJobSchemaVersion` answers a request that
/// names no version with.
///
/// Category source: `smithy_query(query="shape", shape="JobCategory")`.
const CATALOGUE: [(&str, &[PublishedSchema]); 7] = [
    ("AgentRFT", &FINE_TUNING_SCHEMAS),
    ("AgentRFTEvaluation", &FINE_TUNING_SCHEMAS),
    ("DataQualityEvaluation", &DATA_QUALITY_SCHEMAS),
    ("SyntheticDataGeneration", &WORKLOAD_CORE_SCHEMAS),
    ("GenAIEvaluation", &WORKLOAD_CORE_SCHEMAS),
    ("GapAnalysis", &WORKLOAD_CORE_SCHEMAS),
    ("DataTransformation", &WORKLOAD_CORE_SCHEMAS),
];

/// The schemas this service publishes for `job_category`, LATEST FIRST — the one catalogue
/// the listing, the reader and the create all resolve a version against, so none of them can
/// publish a version another does not.
///
/// Every category the model declares has an entry; a value outside the `JobCategory` enum
/// never reaches a handler (the boundary validator refuses it), and is answered with the
/// schema of a category no recording covers rather than with no catalogue at all.
#[must_use]
pub fn published_schemas(job_category: &str) -> &'static [PublishedSchema] {
    CATALOGUE
        .iter()
        .find(|(category, _)| *category == job_category)
        .map_or(&WORKLOAD_CORE_SCHEMAS, |(_, schemas)| *schemas)
}

/// The versions this service publishes for `job_category`, LATEST FIRST.
#[must_use]
pub fn published_versions(job_category: &str) -> Vec<&'static str> {
    published_schemas(job_category)
        .iter()
        .map(|schema| schema.version)
        .collect()
}

/// The LATEST version this service publishes for `job_category`: the first of its
/// catalogue, which is the version `DescribeJobSchemaVersion` answers a request naming none
/// with.
#[must_use]
pub fn latest_version(job_category: &str) -> &'static str {
    published_schemas(job_category)
        .first()
        .map_or(WORKLOAD_CORE_SCHEMAS[0].version, |schema| schema.version)
}

/// The schema this service publishes for the (`job_category`, `version`) PAIR, or `None`
/// where it publishes none — which names a schema the service does not hold, the fact every
/// job operation reports as `ResourceNotFound`.
#[must_use]
pub fn published_schema(job_category: &str, version: &str) -> Option<&'static PublishedSchema> {
    published_schemas(job_category)
        .iter()
        .find(|schema| schema.version == version)
}

/// Whether this service publishes a schema for the (`job_category`, `version`) pair.
#[must_use]
pub fn is_published(job_category: &str, version: &str) -> bool {
    published_schema(job_category, version).is_some()
}

/// How this service states that it publishes no schema under the version a request named:
/// the version AS THE CALLER SENT IT, then the job category the version was looked up
/// under.
///
/// A schema is addressed by BOTH halves — a job category and a version within it — so the
/// refusal names both: a caller probing several categories for one version tells from the
/// sentence alone which pair the service holds no schema for. Both values come from the
/// request, and the sentence carries nothing else.
#[must_use]
pub fn version_not_found(version: &str, job_category: &str) -> String {
    format!("Schema version {version} not found for job category {job_category}")
}

/// How many schema versions one page of `ListJobSchemaVersions` carries when the request
/// names no `MaxResults`: that member's own doc ("The maximum number of schema versions to
/// return in the response. The default value is 5.").
pub const DEFAULT_PAGE_SIZE: i32 = 5;

/// One page of `versions`, and the token that resumes after it — the service's one page walk
/// ([`super::name_page`]) over this listing's own documented default.
#[must_use]
pub fn version_page(
    versions: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<(Vec<String>, Option<String>)> {
    super::name_page(versions, max_results, next_token, DEFAULT_PAGE_SIZE)
}

/// The fixed text the refusal of a non-conforming document opens with, before the schema
/// layer's own findings.
const SCHEMA_VALIDATION_FAILED: &str = "Job config document failed schema validation: ";

/// How the schema layer separates the findings of one refusal.
const FINDING_SEPARATOR: &str = "; ";

/// How many properties the schema layer's unknown-property finding lists before it stops.
///
/// A configuration document is a caller-supplied value of up to `JobConfigDocument`'s
/// modelled 262144 bytes, so the properties it can carry are bounded only by its own size:
/// without this, one request could size the refusal it is answered with. The findings
/// themselves are read off the document's TOP LEVEL only — nothing here recurses into a
/// property's value, and the document is read by the maintained JSON parser, which bounds
/// its own nesting — so this is the only growth this check has.
const MAX_REPORTED_PROPERTIES: usize = 10;

impl PublishedSchema {
    /// The JSON Schema document `DescribeJobSchemaVersion` reports for this schema: the
    /// object of its required properties, every one of them required, allowing another
    /// property only where this schema does — which is what its refusal diagnostic says the
    /// schema declares.
    #[must_use]
    pub fn document(&self) -> String {
        let properties: Vec<String> = self
            .required_properties
            .iter()
            .map(|property| format!("\"{property}\":{{\"type\":\"object\"}}"))
            .collect();
        let required: Vec<String> = self
            .required_properties
            .iter()
            .map(|property| format!("\"{property}\""))
            .collect();
        format!(
            "{{\"$schema\":\"http://json-schema.org/draft-07/schema#\",\"type\":\"object\",\
             \"properties\":{{{}}},\"required\":[{}],\"additionalProperties\":{}}}",
            properties.join(","),
            required.join(","),
            self.allows_other_properties
        )
    }

    /// Why `document` does not conform to this schema, or `None` when it does.
    ///
    /// The sentence is the schema layer's: the fixed opening, then each finding in the
    /// order that layer reports them — the properties the schema does not allow, then the
    /// required properties the document is missing. A document that is not a JSON object
    /// carries none of the schema's properties at all, so that is the one finding reported
    /// for it.
    #[must_use]
    pub fn document_refusal(&self, document: &str) -> Option<String> {
        let findings = self.findings(document);
        (!findings.is_empty())
            .then(|| format!("{SCHEMA_VALIDATION_FAILED}{}", findings.join(FINDING_SEPARATOR)))
    }

    /// The schema layer's findings against `document`, in the order it reports them. Empty
    /// for a document that conforms.
    fn findings(&self, document: &str) -> Vec<String> {
        let Ok(value) = ::serde_json::from_str::<::serde_json::Value>(document) else {
            return vec![type_finding("string")];
        };
        let Some(members) = value.as_object() else {
            return vec![type_finding(primitive_type(&value))];
        };
        let mut findings = Vec::new();
        if !self.allows_other_properties {
            let unknown: Vec<&String> = members
                .keys()
                .filter(|name| !self.required_properties.contains(&name.as_str()))
                .take(MAX_REPORTED_PROPERTIES)
                .collect();
            if !unknown.is_empty() {
                findings.push(format!(
                    "object instance has properties which are not allowed by the schema: {}",
                    quoted_list(unknown.into_iter().map(String::as_str))
                ));
            }
        }
        let missing: Vec<&str> = self
            .required_properties
            .iter()
            .copied()
            .filter(|property| !members.contains_key(*property))
            .collect();
        if !missing.is_empty() {
            findings.push(format!(
                "object has missing required properties ({})",
                quoted_list(missing.into_iter())
            ));
        }
        findings
    }
}

/// The finding the schema layer reports for a document of the wrong type: the type it
/// found, against the one the schema allows.
fn type_finding(found: &str) -> String {
    format!(
        "instance type ({found}) does not match any allowed primitive type (allowed: {})",
        quoted_list(::std::iter::once("object"))
    )
}

/// The JSON primitive type `value` is, as the schema layer names one.
fn primitive_type(value: &::serde_json::Value) -> &'static str {
    match value {
        ::serde_json::Value::Null => "null",
        ::serde_json::Value::Bool(_) => "boolean",
        ::serde_json::Value::Number(number) if number.is_f64() => "number",
        ::serde_json::Value::Number(_) => "integer",
        ::serde_json::Value::String(_) => "string",
        ::serde_json::Value::Array(_) => "array",
        ::serde_json::Value::Object(_) => "object",
    }
}

/// A list of names as the schema layer renders one: each quoted, comma-separated, in
/// brackets.
fn quoted_list<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = names.map(|name| format!("\"{name}\"")).collect();
    format!("[{}]", quoted.join(","))
}

#[cfg(test)]
mod tests {
    use super::{
        is_published, latest_version, published_schema, published_schemas, published_versions,
        version_page, DEFAULT_PAGE_SIZE,
    };

    /// Every member of the `JobCategory` enum.
    ///
    /// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
    const JOB_CATEGORIES: [&str; 7] = [
        "AgentRFT",
        "SyntheticDataGeneration",
        "DataQualityEvaluation",
        "AgentRFTEvaluation",
        "GenAIEvaluation",
        "GapAnalysis",
        "DataTransformation",
    ];

    /// A catalogue of `count` distinct `JobSchemaVersion`s, latest first, as the published
    /// one is ordered.
    fn catalogue(count: usize) -> Vec<String> {
        (0..count).map(|minor| format!("1.{minor}.0")).rev().collect()
    }

    /// RULE: one page carries at most the page size the request asked for (the documented
    /// default where it named none, the service ceiling where it asked for more), and the
    /// token resumes after the page — so walking from the first page reports every
    /// published version exactly once, in the catalogue's order.
    #[test]
    fn walking_the_token_reports_every_version_once_whatever_the_page_size() {
        // Rows differ along the number of versions published and the page size asked for:
        // absent (the documented default), each bound of `MaxResults`' modelled 1..100
        // range, and sizes either side of a catalogue's length.
        for count in [0_usize, 1, 2, 5, 6, 13] {
            let owned = catalogue(count);
            let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
            for max_results in [None, Some(1), Some(2), Some(5), Some(7), Some(100)] {
                let case = format!("count={count}/max_results={max_results:?}");
                let expected_page = usize::try_from(
                    max_results
                        .unwrap_or(DEFAULT_PAGE_SIZE)
                        .min(super::super::MAX_PAGE_SIZE),
                )
                .expect("a positive page size");

                let mut seen: Vec<String> = Vec::new();
                let mut token: Option<String> = None;
                let mut pages = 0_usize;
                loop {
                    let (page, next) =
                        version_page(&versions, max_results, token.as_deref()).unwrap_or_else(|| {
                            panic!("case {case:?}: expected page {pages} to resolve, got no page")
                        });
                    assert!(
                        page.len() <= expected_page,
                        "case {case:?}: expected at most {expected_page} per page, got \
                         {:?}",
                        page.len()
                    );
                    seen.extend(page.iter().cloned());
                    pages += 1;
                    assert!(
                        pages <= count + 1,
                        "case {case:?}: expected the walk to stop, got {pages} pages and \
                         {seen:?}"
                    );
                    match next {
                        None => break,
                        Some(next) => {
                            assert!(
                                seen.len() < count,
                                "case {case:?}: expected no token on the last page, got \
                                 {next:?} after {seen:?}"
                            );
                            token = Some(next);
                        }
                    }
                }
                assert_eq!(
                    seen, owned,
                    "case {case:?}: expected the catalogue in order, got {seen:?}"
                );
            }
        }
    }

    /// RULE: a token that names no boundary of the result set is unusable — one this
    /// service never minted and one minted for a version the catalogue no longer holds
    /// alike.
    #[test]
    fn a_token_naming_no_boundary_resolves_to_no_page() {
        let owned = catalogue(3);
        let versions: Vec<&str> = owned.iter().map(String::as_str).collect();
        // (case, the token offered)
        let rows = [
            ("not hex at all", "not-a-token".to_string()),
            ("empty", String::new()),
            (
                "a version the catalogue does not hold",
                super::super::encode_page_token("9.9.9"),
            ),
            (
                "hex of something that is no version",
                super::super::encode_page_token("AgentRFT"),
            ),
        ];
        for (case, token) in rows {
            let resolved = version_page(&versions, None, Some(&token));
            assert!(
                resolved.is_none(),
                "case {case:?}: expected an unusable token, got {resolved:?}"
            );
        }
        // The token the listing itself mints for a boundary the set holds resumes after it.
        let (page, next) = version_page(&versions, Some(1), None).expect("the first page resolves");
        let next = next.expect("a further page exists");
        let (second, _) =
            version_page(&versions, Some(1), Some(&next)).expect("the minted token resolves");
        assert_eq!(
            (page.as_slice(), second.as_slice()),
            (&owned[..1], &owned[1..2]),
            "case minted-token: expected the second page to follow the first, got \
             {page:?} then {second:?}"
        );
    }

    /// RULE: every modelled job category has a catalogue of its own, led by the version the
    /// reader answers a request naming none with, and a pair the catalogue does not hold
    /// resolves to no schema.
    #[test]
    fn every_category_publishes_a_catalogue_led_by_its_latest_version() {
        for category in JOB_CATEGORIES {
            let published = published_versions(category);
            assert!(
                !published.is_empty(),
                "case {category:?}: expected a published catalogue, got {published:?}"
            );
            assert_eq!(
                published.first().copied(),
                Some(latest_version(category)),
                "case {category:?}: expected the latest version first, got {published:?}"
            );
            for version in &published {
                assert!(
                    is_published(category, version),
                    "case {category:?}: expected {version:?} to be published, got {published:?}"
                );
            }
            assert!(
                !is_published(category, "9.9.9"),
                "case {category:?}: expected an unpublished version to resolve to no schema, \
                 got {published:?}"
            );
        }
    }

    /// RULE: the schema a pair resolves to is the one a document is judged against — every
    /// property it names is in the document it publishes, a document carrying exactly those
    /// properties conforms, and a property it does not name is refused only where that
    /// schema allows no other.
    #[test]
    fn the_published_schema_is_the_one_a_document_is_judged_against() {
        for category in JOB_CATEGORIES {
            for version in published_versions(category) {
                let case = format!("{category}/{version}");
                let schema =
                    published_schema(category, version).expect("a published version resolves");
                let document = schema.document();
                let parsed: ::serde_json::Value = ::serde_json::from_str(&document)
                    .unwrap_or_else(|error| panic!("case {case:?}: schema must be JSON: {error}"));
                for property in schema.required_properties {
                    assert!(
                        parsed["properties"].get(*property).is_some(),
                        "case {case:?}: expected the published schema to declare \
                         {property:?}, got {document}"
                    );
                }

                // A document of exactly the required properties conforms.
                let conforming = document_of(schema.required_properties);
                let refusal = schema.document_refusal(&conforming);
                assert!(
                    refusal.is_none(),
                    "case {case:?}: expected a document of every required property to \
                     conform, got {refusal:?}"
                );

                // One further property is refused exactly where the schema allows no other.
                let extended: Vec<&str> = schema
                    .required_properties
                    .iter()
                    .copied()
                    .chain(::std::iter::once("SomeOtherConfig"))
                    .collect();
                let refusal = schema.document_refusal(&document_of(&extended));
                assert_eq!(
                    refusal.is_none(),
                    schema.allows_other_properties,
                    "case {case:?}: expected a further property to be allowed=\
                     {}, got {refusal:?}",
                    schema.allows_other_properties
                );
            }
        }
    }

    /// RULE: the schema is selected by the PAIR, so a document conforming to one category's
    /// schema is judged against THAT schema and is refused under a category whose schema
    /// requires a property the document does not carry.
    #[test]
    fn a_document_is_judged_against_its_own_categorys_schema() {
        // Rows are every ordered pair of categories' latest schemas: the document is built
        // from the first's required set and judged against the second's schema.
        for written_for in JOB_CATEGORIES {
            let document = document_of(
                published_schema(written_for, latest_version(written_for))
                    .expect("the latest version resolves")
                    .required_properties,
            );
            for judged_by in JOB_CATEGORIES {
                let case = format!("written for {written_for}, judged by {judged_by}");
                let schema = published_schema(judged_by, latest_version(judged_by))
                    .expect("the latest version resolves");
                let refusal = schema.document_refusal(&document);
                if judged_by == written_for {
                    assert!(
                        refusal.is_none(),
                        "case {case:?}: expected the category's own document to conform, got \
                         {refusal:?}"
                    );
                    continue;
                }
                let missing_a_required_property = schema
                    .required_properties
                    .iter()
                    .any(|property| !document.contains(property));
                assert_eq!(
                    refusal.is_some(),
                    missing_a_required_property,
                    "case {case:?}: expected refused={missing_a_required_property}, got \
                     {refusal:?}"
                );
            }
        }
    }

    /// A configuration document carrying exactly `properties`, each as an empty object.
    fn document_of(properties: &[&str]) -> String {
        let members: Vec<String> = properties
            .iter()
            .map(|property| format!("\"{property}\":{{}}"))
            .collect();
        format!("{{{}}}", members.join(","))
    }

    /// RULE: a category the catalogue does not name is still answered with a catalogue
    /// rather than with none — the boundary validator refuses such a value before a handler
    /// sees it, so no caller reaches this.
    #[test]
    fn an_unmodelled_category_still_resolves_to_a_catalogue() {
        let schemas = published_schemas("AgentRFTTraining");
        assert!(
            !schemas.is_empty(),
            "expected an unmodelled category to resolve to a catalogue, got {schemas:?}"
        );
    }
}
