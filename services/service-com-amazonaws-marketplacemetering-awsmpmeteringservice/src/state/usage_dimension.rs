// SPDX-License-Identifier: CC0-1.0

//! Whether the dimension a metering call reports is one the product was published with,
//! and what a call reporting any other dimension is told.
//!
//! One decision, reached from the same product lookup by both operations that refuse with
//! `InvalidUsageDimensionException` — `MeterUsage` and `BatchMeterUsage` — so it lives here
//! rather than in each of them: which dimensions a product may be metered on and the
//! sentence the refusal carries are single-homed exactly like the neighbouring
//! [`Product::entitlement_refusal`] and [`super::invalid_product_code_message`], and neither
//! the predicate nor the sentence can be changed in one handler alone.
//!
//! The dimensions are read off the published product ([`Product::dimensions`]), which is
//! what the seller's publication writes and the only record of what a product accepts.

use super::Product;
use crate::ops::types::InvalidUsageDimensionException;

impl Product {
    /// Whether this product was published with the dimension a call reports — "during the
    /// process of registering a product on AWS Marketplace, dimensions are specified"
    /// (`UsageRecord$Dimension`), so the published set is the whole of the predicate and a
    /// dimension is matched as the exact value the caller reported.
    #[must_use]
    pub fn meters_dimension(&self, dimension: &str) -> bool {
        self.dimensions.contains(dimension)
    }

    /// The refusal this product owes a call reporting a dimension it was not published
    /// with, and `None` for one it was: the one place the `InvalidUsageDimensionException`
    /// of this service is decided and worded.
    ///
    /// `InvalidUsageDimensionException` is "the usage dimension does not match one of the
    /// `UsageDimensions` associated with products", so the sentence names the two things
    /// that decided it: the dimension the call reported, and the product code the usage was
    /// reported for — whichever member identified that product and whichever operation
    /// asked.
    #[must_use]
    pub fn dimension_refusal(
        &self,
        dimension: &str,
        product_code: &str,
    ) -> Option<InvalidUsageDimensionException> {
        if self.meters_dimension(dimension) {
            return None;
        }
        Some(InvalidUsageDimensionException {
            message: Some(invalid_usage_dimension_message(dimension, product_code)),
        })
    }
}

/// What a caller reporting usage on a dimension the named product was not published with is
/// told.
///
/// The one wording for the whole service, so the two operations that report usage on a
/// dimension cannot word their `InvalidUsageDimensionException` differently: the dimension
/// the call reported, the product it does not belong to, and the verdict.
#[must_use]
pub fn invalid_usage_dimension_message(dimension: &str, product_code: &str) -> String {
    format!(
        "The usage dimension {dimension} does not match one of the UsageDimensions associated with product {product_code}"
    )
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::{invalid_usage_dimension_message, Product};
    use crate::state::ComAmazonawsMarketplacemeteringAwsmpmeteringserviceState as MeteringState;

    /// The product every row below meters against.
    const PRODUCT: &str = "7xkh1qv0ab2cd3ef4gh5ij6kl";

    /// The dimensions the seller published that product with — more than one, so the
    /// decision is a membership test over the published set rather than a single value.
    const PUBLISHED: [&str; 2] = ["Users", "Hosts"];

    /// The account the caller's credentials belong to: the buyer every row meters for.
    fn caller_account() -> String {
        ::engine::emulator_account_id().to_string()
    }

    /// One dimension a call may report, and whether the product was published with it.
    struct Row {
        case: &'static str,
        dimension: String,
        published: bool,
    }

    /// The dimensions both operations are driven with. The rows differ along what the
    /// decision generalises over: whether the published set holds the reported value, and
    /// the FORM of a value it does not hold — another published dimension, a dimension of
    /// some other product, a published dimension in another case, one with trailing
    /// whitespace, a prefix of a published one, and a value at `UsageRecord$Dimension`'s
    /// `@length` maximum of 255
    /// (`smithy_query(query="shape", shape="UsageRecord")`, member `Dimension`).
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "the first dimension the product was published with",
                dimension: PUBLISHED[0].to_string(),
                published: true,
            },
            Row {
                case: "another dimension the same product was published with",
                dimension: PUBLISHED[1].to_string(),
                published: true,
            },
            Row {
                case: "a dimension no seller published for this product",
                dimension: "Bandwidth/GB".to_string(),
                published: false,
            },
            Row {
                case: "a published dimension in another case",
                dimension: PUBLISHED[0].to_lowercase(),
                published: false,
            },
            Row {
                case: "a published dimension with trailing whitespace",
                dimension: format!("{} ", PUBLISHED[0]),
                published: false,
            },
            Row {
                case: "a prefix of a published dimension",
                dimension: PUBLISHED[0][..3].to_string(),
                published: false,
            },
            Row {
                case: "a dimension at the modelled maximum length",
                dimension: "d".repeat(255),
                published: false,
            },
        ]
    }

    /// A router serving this one service over an engine holding the published product.
    fn seeded() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        {
            let state = engine.state::<MeteringState>();
            let mut state = state.lock();
            state.products.insert(
                PRODUCT.to_string(),
                Product {
                    dimensions: PUBLISHED.iter().map(|d| (*d).to_string()).collect(),
                    entitled_customers: [caller_account()].into_iter().collect(),
                    public_key_versions: BTreeMap::new(),
                },
            );
        }

        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire, signed as software running on a supported compute
    /// platform (the metering operations are served only to such a caller).
    async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20250818/us-east-1/aws-marketplace/aws4_request, \
                 SignedHeaders=host;x-amz-date;x-amz-target, Signature=0000",
            )
            .header("host", "metering.marketplace.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSMPMeteringService.{operation}"))
            .header(
                "x-amz-security-token",
                "IQoJb3JpZ2luX2VjEXAMPLEPLATFORMROLESESSION",
            )
            .body(Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation} answered a body that is not JSON ({e}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// The error code of a refusal, as the awsJson error channel spells it.
    fn error_code(body: &Value) -> &str {
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }

    /// The sentence a refusal carries.
    fn error_message(body: &Value) -> &str {
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// Both operations that report usage on a dimension reach the SAME decision: each
    /// meters a dimension the product was published with, and refuses every other one with
    /// the same error and the same sentence.
    #[tokio::test]
    async fn both_metering_operations_refuse_an_unpublished_dimension_alike() {
        let router = seeded();
        // Two distinct instants inside both operations' reported-usage windows, so the
        // ledger one operation writes is no previously metered record of the other.
        let now = crate::state::now_epoch_secs();
        let metered_at = now - 60;
        let batched_at = now - 120;

        for row in rows() {
            let case = row.case;
            let dimension = row.dimension.as_str();
            let requests: [(&str, Value); 2] = [
                (
                    "MeterUsage",
                    json!({
                        "ProductCode": PRODUCT,
                        "UsageDimension": dimension,
                        "UsageQuantity": 3,
                        "Timestamp": metered_at,
                    }),
                ),
                (
                    "BatchMeterUsage",
                    json!({
                        "ProductCode": PRODUCT,
                        "UsageRecords": [{
                            "Timestamp": batched_at,
                            "CustomerAWSAccountId": caller_account(),
                            "Dimension": dimension,
                            "Quantity": 5,
                        }],
                    }),
                ),
            ];

            for (operation, body) in &requests {
                let (status, answered) = call(&router, operation, body).await;
                if row.published {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected {operation} to meter a published dimension, got {status}: {answered}"
                    );
                    continue;
                }
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 from {operation}, got {status}: {answered}"
                );
                assert!(
                    error_code(&answered).contains("InvalidUsageDimensionException"),
                    "case {case:?}: expected InvalidUsageDimensionException from {operation}, got {}",
                    error_code(&answered)
                );
                let expected = invalid_usage_dimension_message(dimension, PRODUCT);
                assert_eq!(
                    error_message(&answered),
                    expected,
                    "case {case:?}: expected {operation} to refuse with {expected:?}, got {:?}",
                    error_message(&answered)
                );
            }
        }
    }

    /// The accessor behind those refusals, read directly: the published set is the whole of
    /// the predicate, and every other value carries the service's one sentence.
    #[test]
    fn a_product_meters_only_the_dimensions_it_was_published_with() {
        let product = Product {
            dimensions: PUBLISHED.iter().map(|d| (*d).to_string()).collect(),
            entitled_customers: BTreeSet::new(),
            public_key_versions: BTreeMap::new(),
        };

        for row in rows() {
            let case = row.case;
            let dimension = row.dimension.as_str();
            assert_eq!(
                product.meters_dimension(dimension),
                row.published,
                "case {case:?}: expected meters_dimension == {}, got {}",
                row.published,
                product.meters_dimension(dimension)
            );
            let refusal = product.dimension_refusal(dimension, PRODUCT);
            assert_eq!(
                refusal.is_none(),
                row.published,
                "case {case:?}: a refusal is owed exactly to a dimension the product was not published with, got {refusal:?}"
            );
            if let Some(refusal) = refusal {
                let expected = invalid_usage_dimension_message(dimension, PRODUCT);
                assert_eq!(
                    refusal.message.as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the refusal to carry {expected:?}, got {refusal:?}"
                );
            }
        }

        // A product published with no dimensions at all meters nothing: the empty set is a
        // membership test like any other.
        let unpublished = Product::default();
        for row in rows() {
            let case = row.case;
            let dimension = row.dimension.as_str();
            assert!(
                unpublished.dimension_refusal(dimension, PRODUCT).is_some(),
                "case {case:?}: expected a product published with no dimensions to refuse {dimension:?}"
            );
        }
    }
}
