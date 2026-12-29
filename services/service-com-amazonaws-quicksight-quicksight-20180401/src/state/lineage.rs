// SPDX-License-Identifier: CC0-1.0

//! Definition-backed analyses, version-one analysis templates and typed replacement data sets.
use super::{quicksight_arn, ComAmazonawsQuicksightQuicksight20180401State as Store};
use crate::ops::types::*;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_SAVED_ASSETS: usize = 1_000;
pub(crate) type AssetKey = (String, String, String);
type Schema = BTreeMap<String, String>;

#[derive(Debug, Clone)]
pub(crate) struct SourceAnalysis {
    pub view: Analysis,
    pub definition: AnalysisDefinition,
    schemas: BTreeMap<String, Schema>,
}

#[derive(Debug, Clone)]
pub(crate) struct SavedTemplate {
    pub view: Template,
    pub definition: TemplateVersionDefinition,
    schemas: BTreeMap<String, Schema>,
}

#[derive(Debug)]
pub(crate) enum LineageError {
    Missing,
    Invalid,
}

fn dataset(store: &Store, region: &str, account: &str, arn: &str) -> Result<Schema, LineageError> {
    let source = store
        .data_set_by_arn(account, arn)
        .filter(|record| super::data_set_arn(region, account, &record.data_set_id) == arn)
        .ok_or(LineageError::Missing)?;
    let mut schema = BTreeMap::new();
    for col in &source.output_columns {
        let name = col
            .name
            .as_ref()
            .filter(|s| !s.is_empty())
            .ok_or(LineageError::Invalid)?;
        let kind = col
            .r#type
            .as_ref()
            .filter(|s| !s.is_empty())
            .ok_or(LineageError::Invalid)?;
        if schema.insert(name.clone(), kind.clone()).is_some() {
            return Err(LineageError::Invalid);
        }
    }
    if schema.is_empty() {
        return Err(LineageError::Invalid);
    }
    Ok(schema)
}

impl SourceAnalysis {
    pub(crate) fn build(
        store: &Store,
        region: &str,
        account: &str,
        definition: AnalysisDefinition,
        mut view: Analysis,
    ) -> Result<Self, LineageError> {
        let mut schemas = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut arns = Vec::new();
        for entry in &definition.data_set_identifier_declarations {
            let arn = &entry.data_set_arn;
            let fields = dataset(store, region, account, arn)?;
            if entry.identifier.is_empty()
                || !names.insert(&entry.identifier)
                || schemas.insert(arn.clone(), fields).is_some()
            {
                return Err(LineageError::Invalid);
            }
            arns.push(arn.clone());
        }
        if arns.is_empty() {
            return Err(LineageError::Invalid);
        }
        view.data_set_arns = Some(arns);
        view.sheets = definition.sheets.as_ref().map(|sheets| {
            sheets
                .iter()
                .map(|s| Sheet {
                    sheet_id: Some(s.sheet_id.clone()),
                    name: s.name.clone(),
                    ..Default::default()
                })
                .collect()
        });
        Ok(Self {
            view,
            definition,
            schemas,
        })
    }
}

impl SavedTemplate {
    /// Freeze schemas at publication. A dashboard cannot obtain a different contract
    /// by changing the original data set after the template was created.
    pub(crate) fn publish(
        store: &Store,
        region: &str,
        account: &str,
        source: TemplateSourceAnalysis,
        mut view: Template,
        mut version: TemplateVersion,
    ) -> Result<Self, LineageError> {
        let prefix = quicksight_arn(region, account, "analysis/");
        let id = source
            .arn
            .strip_prefix(&prefix)
            .ok_or(LineageError::Missing)?;
        let master = store
            .analyses
            .get(&(region.into(), account.into(), id.into()))
            .filter(|row| row.view.arn.as_ref() == Some(&source.arn))
            .ok_or(LineageError::Missing)?;
        let mut schemas = BTreeMap::new();
        let mut datasets = BTreeSet::new();
        let mut configurations = Vec::new();
        for reference in source.data_set_references {
            let fields = master
                .schemas
                .get(&reference.data_set_arn)
                .ok_or(LineageError::Invalid)?;
            let slot = reference.data_set_placeholder;
            if slot.is_empty()
                || !datasets.insert(reference.data_set_arn)
                || schemas.insert(slot.clone(), fields.clone()).is_some()
            {
                return Err(LineageError::Invalid);
            }
            let columns = fields
                .iter()
                .map(|(name, kind)| ColumnSchema {
                    name: Some(name.clone()),
                    data_type: Some(kind.clone()),
                    ..Default::default()
                })
                .collect();
            configurations.push(DataSetConfiguration {
                placeholder: Some(slot),
                data_set_schema: Some(DataSetSchema {
                    column_schema_list: Some(columns),
                }),
                ..Default::default()
            });
        }
        if datasets.len() != master.schemas.len() {
            return Err(LineageError::Invalid);
        }
        version.source_entity_arn = Some(source.arn);
        version.data_set_configurations = Some(configurations.clone());
        version.theme_arn = master.view.theme_arn.clone();
        version.sheets = master.view.sheets.clone();
        view.version = Some(version);
        let def = &master.definition;
        let definition = TemplateVersionDefinition {
            data_set_configurations: configurations,
            sheets: def.sheets.clone(),
            tooltip_sheets: def.tooltip_sheets.clone(),
            calculated_fields: def.calculated_fields.clone(),
            parameter_declarations: def.parameter_declarations.clone(),
            filter_groups: def.filter_groups.clone(),
            column_configurations: def.column_configurations.clone(),
            analysis_defaults: def.analysis_defaults.clone(),
            options: def.options.clone(),
            query_execution_options: def.query_execution_options.clone(),
            static_files: def.static_files.clone(),
            ..Default::default()
        };
        Ok(Self {
            view,
            definition,
            schemas,
        })
    }

    pub(crate) fn validate(
        store: &Store,
        region: &str,
        account: &str,
        reference: &DashboardSourceTemplate,
    ) -> Result<(), LineageError> {
        let prefix = quicksight_arn(region, account, "template/");
        let id = reference
            .arn
            .strip_prefix(&prefix)
            .ok_or(LineageError::Missing)?;
        let template = store
            .templates
            .get(&(region.into(), account.into(), id.into()))
            .filter(|row| row.view.arn.as_ref() == Some(&reference.arn))
            .ok_or(LineageError::Missing)?;
        let mut seen = BTreeSet::new();
        for replacement in &reference.data_set_references {
            let slot = &replacement.data_set_placeholder;
            let expected = template.schemas.get(slot).ok_or(LineageError::Invalid)?;
            let observed = dataset(store, region, account, &replacement.data_set_arn)?;
            if !seen.insert(slot) || &observed != expected {
                return Err(LineageError::Invalid);
            }
        }
        if seen.len() != template.schemas.len() {
            return Err(LineageError::Invalid);
        }
        Ok(())
    }
}
