// SPDX-License-Identifier: CC0-1.0

//! A bounded, literal dictionary model for custom entity lists. All documents
//! come from the local S3 service. Counts describe matched training data only.
//! No confidence, held-out accuracy or production ML behavior is synthesized.

use crate::ops::types::{
    EntityRecognizerInputDataConfig, EntityRecognizerMetadata,
    EntityRecognizerMetadataEntityTypesListItem,
};
use crate::state::{
    input_objects_within_bounds, parse_s3_uri, read_input_object, s3_client, MAX_TOTAL_INPUT_BYTES,
    MAX_TRAINING_DOCUMENTS,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_LABELS: usize = 50_000;
const MIN_MENTIONS: usize = 25;
const MAX_SPANS: usize = 500_000;
const MAX_TYPES: usize = 25;

/// Matched surface forms and their observed frequency. No input documents are retained.
#[derive(Debug)]
pub(crate) struct Lexicon {
    matcher: regex::Regex,
    forms: BTreeMap<String, BTreeMap<String, usize>>,
    documents: i32,
}

fn whole(text: &str, span: &regex::Match<'_>) -> bool {
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let value = span.as_str();
    !(value.starts_with(word) && text[..span.start()].ends_with(word)
        || value.ends_with(word) && text[span.end()..].starts_with(word))
}

impl Lexicon {
    /// Scan with the surface forms actually observed during fitting. Offsets
    /// count Unicode scalar values, using the same half-open convention as
    /// the pre-trained text path. Literal matches have no probability score.
    pub(crate) fn detect(&self, text: &str) -> Vec<crate::ops::types::Entity> {
        let mut results = Vec::new();
        let mut byte_offset = 0;
        let mut scalar_offset = 0;
        for span in self.matcher.find_iter(text) {
            if !whole(text, &span) {
                continue;
            }
            let value = span.as_str();
            let Some((kind, _)) = self
                .forms
                .iter()
                .find(|(_, words)| words.contains_key(value))
            else {
                continue;
            };
            scalar_offset += text[byte_offset..span.start()].chars().count();
            let begin = scalar_offset;
            scalar_offset += value.chars().count();
            byte_offset = span.end();
            results.push(crate::ops::types::Entity {
                text: Some(value.to_owned()),
                r#type: Some(kind.clone()),
                begin_offset: i32::try_from(begin).ok(),
                end_offset: i32::try_from(scalar_offset).ok(),
                ..Default::default()
            });
        }
        results
    }

    pub(super) fn size(&self) -> usize {
        self.forms.values().map(BTreeMap::len).sum()
    }

    pub(super) fn metadata(&self) -> EntityRecognizerMetadata {
        EntityRecognizerMetadata {
            number_of_trained_documents: Some(self.documents),
            entity_types: Some(
                self.forms
                    .iter()
                    .map(|(kind, forms)| {
                        let total: usize = forms.values().sum();
                        EntityRecognizerMetadataEntityTypesListItem {
                            r#type: Some(kind.clone()),
                            number_of_train_mentions: i32::try_from(total).ok(),
                            ..Default::default()
                        }
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }
}

/// Reject incomplete or ambiguous input before allocating any resource.
pub(crate) fn validate(cfg: &EntityRecognizerInputDataConfig) -> Result<(), &'static str> {
    let names = cfg
        .entity_types
        .iter()
        .map(|t| t.r#type.as_str())
        .collect::<BTreeSet<_>>();
    if names.is_empty()
        || names.len() > MAX_TYPES
        || names.len() != cfg.entity_types.len()
        || names.iter().any(|s| {
            s.is_empty()
                || s.contains(',')
                || s.contains(char::is_whitespace)
                || ["\\n", "\\t", "\\r"].iter().any(|p| s.contains(p))
        })
    {
        return Err("Supply between 1 and 25 unique entity types without whitespace or commas.");
    }
    if cfg.data_format.as_deref().unwrap_or("COMPREHEND_CSV") != "COMPREHEND_CSV"
        || cfg.augmented_manifests.is_some()
        || cfg.annotations.is_some()
    {
        return Err("This emulator supports only COMPREHEND_CSV training with an entity list.");
    }
    let docs = cfg.documents.as_ref().ok_or("Documents is required.")?;
    let list = cfg.entity_list.as_ref().ok_or("EntityList is required.")?;
    if docs.test_s3_uri.is_some() {
        return Err("This local entity-list model does not evaluate a separate test set.");
    }
    if parse_s3_uri(&docs.s3_uri).is_none() || parse_s3_uri(&list.s3_uri).is_none() {
        return Err("Specify S3 locations for Documents and EntityList.");
    }
    Ok(())
}

fn dictionary(csv: &str, types: &BTreeSet<&str>) -> Result<BTreeMap<String, String>, &'static str> {
    let mut reader = csv::Reader::from_reader(csv.as_bytes());
    let headers = reader
        .headers()
        .map_err(|_| "Unreadable entity list header.")?;
    let (text, kind) = match headers.iter().collect::<Vec<_>>().as_slice() {
        ["Text", "Type"] => (0, 1),
        ["Type", "Text"] => (1, 0),
        _ => return Err("The entity list must contain exactly the Text and Type columns."),
    };
    let mut labels = BTreeMap::new();
    for (n, record) in reader.records().enumerate() {
        if n >= MAX_LABELS {
            return Err("Entity list exceeds the local row limit.");
        }
        let row = record.map_err(|_| "Malformed entity list row.")?;
        let (value, label) = (&row[text], &row[kind]);
        if value.trim().is_empty() || label.trim().is_empty() {
            return Err("An entity-list field is blank.");
        }
        if !types.contains(label) {
            continue;
        }
        if let Some(old) = labels.insert(value.to_owned(), label.to_owned()) {
            if old != label {
                return Err("A surface form has conflicting entity types.");
            }
        }
    }
    if labels.is_empty() {
        return Err("No requested type occurs in the entity list.");
    }
    Ok(labels)
}

fn fit(
    cfg: &EntityRecognizerInputDataConfig,
    csv: &str,
    inputs: &[String],
) -> Result<Lexicon, &'static str> {
    let types = cfg
        .entity_types
        .iter()
        .map(|t| t.r#type.as_str())
        .collect::<BTreeSet<_>>();
    let labels = dictionary(csv, &types)?;
    // Longest literal wins at a common start. Escaping is mandatory for literal
    // punctuation. Count each span once, independently of repeated CSV rows.
    let mut patterns: Vec<_> = labels.keys().collect();
    patterns.sort_by_key(|s| std::cmp::Reverse(s.len()));
    let pattern = patterns
        .into_iter()
        .map(|s| regex::escape(s))
        .collect::<Vec<_>>()
        .join("|");
    let matcher = regex::RegexBuilder::new(&pattern)
        .size_limit(8 * 1024 * 1024)
        .build()
        .map_err(|_| "The vocabulary exceeds the local matcher limit.")?;
    let mut forms: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut spans = 0;
    let mut documents = 0;
    let mut visit = |doc: &str| -> Result<(), &'static str> {
        if doc.trim().is_empty() {
            return Ok(());
        }
        documents += 1;
        if documents > MAX_TRAINING_DOCUMENTS {
            return Err("Too many training documents.");
        }
        for found in matcher.find_iter(doc) {
            spans += 1;
            if spans > MAX_SPANS {
                return Err("Too many candidate spans in the training data.");
            }
            if !whole(doc, &found) {
                continue;
            }
            let value = found.as_str();
            let label = labels.get(value).ok_or("Unknown vocabulary entry.")?;
            *forms
                .entry(label.clone())
                .or_default()
                .entry(value.to_owned())
                .or_default() += 1;
        }
        Ok(())
    };
    let format = cfg
        .documents
        .as_ref()
        .and_then(|d| d.input_format.as_deref())
        .unwrap_or("ONE_DOC_PER_LINE");
    for input in inputs {
        match format {
            "ONE_DOC_PER_LINE" => {
                for line in input.lines() {
                    visit(line)?;
                }
            }
            "ONE_DOC_PER_FILE" => visit(input)?,
            _ => return Err("Unsupported document format."),
        }
    }
    if types
        .iter()
        .any(|name| forms.get(*name).map_or(0, |v| v.values().sum::<usize>()) < MIN_MENTIONS)
    {
        return Err("Each requested type needs at least 25 matches in the training corpus.");
    }
    Ok(Lexicon {
        matcher,
        forms,
        documents: i32::try_from(documents).map_err(|_| "Too many documents.")?,
    })
}

/// Fetch the named objects with the same in-process client and byte bounds
/// used by document classification. Exact keys take precedence over prefixes.
pub(super) async fn train(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    cfg: &EntityRecognizerInputDataConfig,
) -> Result<Lexicon, &'static str> {
    let docs = cfg.documents.as_ref().ok_or("No training documents.")?;
    let list = cfg.entity_list.as_ref().ok_or("No entity list.")?;
    let source = parse_s3_uri(&docs.s3_uri).ok_or("Invalid documents URI.")?;
    let target = parse_s3_uri(&list.s3_uri).ok_or("Invalid entity list URI.")?;
    let client = s3_client(ctx, region);
    let mut remaining = MAX_TOTAL_INPUT_BYTES;
    let csv = read_input_object(&client, &target, &target.key, &mut remaining)
        .await
        .map_err(|_| "Could not read the entity list as UTF-8 from local S3.")?;
    let keys = if !source.key.is_empty() && !source.key.ends_with('/') {
        vec![source.key.clone()]
    } else {
        input_objects_within_bounds(&client, &source, &docs.s3_uri)
            .await
            .map_err(|_| "Could not enumerate the training documents in local S3.")?
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    };
    let mut inputs = Vec::new();
    for key in keys {
        if source.bucket == target.bucket && key == target.key {
            return Err("The entity list overlaps the training documents.");
        }
        inputs.push(
            read_input_object(&client, &source, &key, &mut remaining)
                .await
                .map_err(|_| "Could not read UTF-8 training text from local S3.")?,
        );
    }
    fit(cfg, &csv, &inputs)
}
