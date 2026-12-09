// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached by the `get_spend_summary` operation.
//!
//! HAND-AUTHORED, unlike a scaffolded service's `types/`: the op-stub generator
//! declined `GetSpendSummary` (`src/ops/SKIPPED_STUBS.md`) because the
//! operation's input is the Smithy `Unit` shape, which it does not type yet, so
//! neither this module nor the operation module was emitted.
//!
//! Every shape below except the input is declared from the model shape the
//! ordinary way. The INPUT is `smithy.api#Unit` — a structure with no members,
//! which is not a shape the model declares on its own — so its schema and its
//! two serde impls are written out by hand, exactly as the scaffold writes a
//! `Unit` OUTPUT.
#![allow(unused_imports)]

use super::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-startups-startups.json");

/// `GetSpendSummary`'s input: the Smithy `Unit` shape, so there is nothing on
/// the wire to read and nothing a caller can get wrong.
#[derive(Debug, Clone, Default)]
pub struct GetSpendSummaryInput;

impl GetSpendSummaryInput {
    /// The input shape's schema. The service speaks `rpcv2Cbor`, which carries
    /// the operation in the request URI rather than in an `@http` binding, so
    /// there is no method or URI to hang on the schema.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static("smithy.api#Unit", "smithy.api", "Unit"),
        ::aws_smithy_schema::ShapeType::Structure,
        &[],
    );
}

pub static GET_SPEND_SUMMARY_INPUT_SCHEMA: &::aws_smithy_schema::Schema =
    &GetSpendSummaryInput::SCHEMA;

impl ::aws_smithy_schema::serde::SerializableStruct for GetSpendSummaryInput {
    fn serialize_members(
        &self,
        _s: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for GetSpendSummaryInput {
    fn deserialize(
        __d: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        // The same walk the generated impl of a member-less input runs: read the
        // struct and ignore every member the protocol offers, because the shape
        // declares none.
        __d.read_struct(&Self::SCHEMA, &mut |_member, _d| Ok(()))?;
        Ok(Self)
    }
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#GetSpendSummaryOutput")]
#[derive(Debug, Clone)]
pub struct GetSpendSummaryOutput {
    pub currency_unit: String,
    pub as_of_date: String,
    pub credits: SpendSummaryCredits,
    pub cost: SpendSummaryCost,
    pub forecast: SpendSummaryForecast,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryCredits")]
#[derive(Debug, Clone)]
pub enum SpendSummaryCredits {
    Result(SpendSummaryCreditsResult),
    Error(SpendSummaryError),
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryCreditsResult")]
#[derive(Debug, Clone, Default)]
pub struct SpendSummaryCreditsResult {
    pub balance: String,
    pub estimated_exhaustion_date: Option<String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryCost")]
#[derive(Debug, Clone)]
pub enum SpendSummaryCost {
    Result(SpendSummaryCostResult),
    Error(SpendSummaryError),
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryCostResult")]
#[derive(Debug, Clone, Default)]
pub struct SpendSummaryCostResult {
    pub last_month: String,
    pub last_thirty_day_average: String,
    pub last_thirty_day_service_breakdown: ::std::collections::BTreeMap<String, String>,
    pub month_to_date: String,
    pub weekly_breakdown: Vec<SpendSummaryCostBreakdownEntry>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryCostBreakdownEntry")]
#[derive(Debug, Clone, Default)]
pub struct SpendSummaryCostBreakdownEntry {
    pub start: String,
    pub end: String,
    /// A `BTreeMap` rather than a `HashMap`: the entries are reported in one
    /// order, so two reads of an unchanged ledger answer with the same bytes.
    pub services: ::std::collections::BTreeMap<String, String>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryForecast")]
#[derive(Debug, Clone)]
pub enum SpendSummaryForecast {
    Result(SpendSummaryForecastResult),
    Error(SpendSummaryError),
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryForecastResult")]
#[derive(Debug, Clone, Default)]
pub struct SpendSummaryForecastResult {
    pub current_month: String,
    pub next_month: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#SpendSummaryError")]
#[derive(Debug, Clone, Default)]
pub struct SpendSummaryError {
    pub code: String,
    pub message: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#AccessDeniedException")]
#[derive(Debug, Clone, Default)]
pub struct AccessDeniedException {
    pub message: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: String,
    pub retry_after_seconds: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.startups#ThrottlingException")]
#[derive(Debug, Clone, Default)]
pub struct ThrottlingException {
    pub message: String,
    pub retry_after_seconds: Option<i32>,
}
