// SPDX-License-Identifier: CC0-1.0

//! `DeleteProductSharingPolicy` reaches exactly ONE sub-resource: the sharing policy of
//! the product its URI names.
//!
//! The rule under test: a delete of a sub-resource removes that sub-resource of the
//! resource the URI addresses and nothing else — every other product's policy is still
//! the one its put stored, and the addressed product's own record (its name, its tags,
//! its `updatedAt` and the pages hanging under it) is exactly what it was before.
//!
//! The rows span the position and the count the delete happens at, since a store holding
//! one shared product and a store holding several are the same rule: the policy deleted
//! is the first, a middle one and the last of the shared products, with the rest of the
//! store checked after each.

use serde_json::{json, Value};

use crate::product_harness::{Answer, Emulator};

/// The `ResourceNotFoundException` message for a product that carries no policy, the
/// answer a read must give once the delete has run.
const SHARING_POLICY_NOT_FOUND: &str = "Sharing policy does not exist";

/// One shared product the store holds: its id, the page under it, the policy document it
/// carries and the policy's own tags.
struct Shared {
    product_id: String,
    page_id: String,
    document: String,
    policy_tags: Value,
    display_name: String,
    updated_at: f64,
}

/// A resource policy naming `principal`, so every product's stored document differs in
/// its bytes and a delete reaching the wrong one cannot go unnoticed.
fn document_for(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": principal},
            "Action": "apiportal:GetProduct",
        }],
    })
    .to_string()
}

/// Create `count` products, give each one page and one sharing policy of its own, and
/// answer what each was given.
async fn shared_products(emulator: &Emulator, count: usize) -> Vec<Shared> {
    let mut products = Vec::new();
    for index in 0..count {
        let display_name = format!("product {index}");
        let created = emulator
            .create_product(&json!({
                "displayName": display_name,
                "tags": {"team": format!("team-{index}")},
            }))
            .await;
        assert_eq!(
            created.status, 201,
            "case {display_name:?}: CreateProduct must answer 201, got {} with {:?}",
            created.status, created.body
        );
        let product_id = created.string("productId").to_string();
        let (page_id, _) = emulator.page_with_title(&product_id, "Overview").await;

        let document = document_for(&format!("arn:aws:iam::11112222{index:04}:root"));
        let policy_tags = json!({ "tier": format!("tier-{index}") });
        let put = emulator
            .put_product_sharing_policy(
                &product_id,
                &json!({"policyDocument": document, "tags": policy_tags}),
            )
            .await;
        assert_eq!(
            put.status, 200,
            "case {display_name:?}: the fixture policy must be stored, got {} with {:?}",
            put.status, put.body
        );

        let product = emulator.get_product(&product_id).await;
        assert_eq!(
            product.status, 200,
            "case {display_name:?}: GetProduct must answer 200, got {} with {:?}",
            product.status, product.body
        );
        products.push(Shared {
            product_id,
            page_id,
            document,
            policy_tags,
            display_name,
            updated_at: product.updated_at(),
        });
    }
    products
}

/// Assert that `product` still carries the policy its put stored, naming the case.
fn assert_policy_intact(case: &str, product: &Shared, answer: &Answer) {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the policy of {:?} must still be readable, got {} with {:?}",
        product.product_id, answer.status, answer.body
    );
    assert_eq!(
        answer.string("policyDocument"),
        product.document,
        "case {case:?}: the policy of {:?} must still be the stored document, got {:?}",
        product.product_id,
        answer.body
    );
    assert_eq!(
        answer.body["tags"], product.policy_tags,
        "case {case:?}: the policy of {:?} must still carry its own tags, got {:?}",
        product.product_id, answer.body
    );
}

/// Deleting one product's sharing policy leaves every other product's policy, and the
/// addressed product's own record, exactly as they were.
#[tokio::test]
async fn deleting_one_policy_touches_no_other_product_and_no_other_sub_resource() {
    // Three shared products, so "the first", "a middle one" and "the last" are each a
    // row and each leaves neighbours on both sides of the store to check.
    let rows: Vec<(&str, usize)> = vec![
        ("the first shared product", 0),
        ("a middle shared product", 1),
        ("the last shared product", 2),
    ];

    for (case, target) in rows {
        let emulator = Emulator::new();
        let products = shared_products(&emulator, 3).await;
        let subject = &products[target];

        let deleted = emulator
            .delete_product_sharing_policy(&subject.product_id)
            .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteProductSharingPolicy must answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );

        // The addressed sub-resource is gone...
        let gone = emulator.get_product_sharing_policy(&subject.product_id).await;
        assert_eq!(
            (gone.status, gone.error_code(), gone.message()),
            (404, "ResourceNotFoundException", SHARING_POLICY_NOT_FOUND),
            "case {case:?}: the deleted policy must be refused as missing, got {} with {:?}",
            gone.status,
            gone.body
        );

        // ...and nothing else is: every other product still reports its own document and
        // its own policy tags.
        for (index, other) in products.iter().enumerate() {
            if index == target {
                continue;
            }
            let answer = emulator.get_product_sharing_policy(&other.product_id).await;
            assert_policy_intact(case, other, &answer);
        }

        // The product the policy hung under is untouched: same name, same tags, same
        // `updatedAt`, since removing a sub-resource is not an update of its owner.
        let product = emulator.get_product(&subject.product_id).await;
        assert_eq!(
            (
                product.status,
                product.string("displayName"),
                &product.body["tags"],
                product.updated_at(),
            ),
            (
                200,
                subject.display_name.as_str(),
                &json!({"team": format!("team-{target}")}),
                subject.updated_at,
            ),
            "case {case:?}: the owning product must be untouched, got {} with {:?}",
            product.status,
            product.body
        );

        // The page hanging under the same product is a different sub-resource, so the
        // delete must not have reached it either.
        let page = emulator
            .get_product_page(&subject.product_id, &subject.page_id)
            .await;
        assert_eq!(
            (page.status, page.string("productPageId")),
            (200, subject.page_id.as_str()),
            "case {case:?}: the product's page must survive the policy delete, got {} with {:?}",
            page.status,
            page.body
        );
    }
}
