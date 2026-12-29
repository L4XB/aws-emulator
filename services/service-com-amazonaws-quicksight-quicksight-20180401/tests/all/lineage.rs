// SPDX-License-Identifier: CC0-1.0

//! A dashboard created from a saved template must satisfy the published schema.
use super::data_source_data_set_lifecycle::Harness;
use serde_json::{json, Value};

const ACCOUNT: &str = "000000000000";

async fn publish(api: &Harness, path: &str, body: Value, status: u16) -> Value {
    let (observed, reply) = api.call("POST", path, Some(body)).await;
    assert_eq!(observed, status, "{path}: {reply}");
    reply
}

async fn data(api: &Harness, account: &str, id: &str, columns: Value) -> String {
    let source = publish(
        api,
        &format!("/accounts/{account}/data-sources"),
        json!({"DataSourceId":format!("source-{id}"),"Name":"Athena fixture","Type":"ATHENA"}),
        202,
    )
    .await;
    let dataset = publish(
        api,
        &format!("/accounts/{account}/data-sets"),
        json!({"DataSetId":id,"Name":id,"ImportMode":"DIRECT_QUERY","PhysicalTableMap":{"sales":{
            "RelationalTable":{"DataSourceArn":source["Arn"],"Schema":"public","Name":"orders",
                               "InputColumns":columns}}}}),
        200,
    )
    .await;
    dataset["Arn"].as_str().unwrap().to_string()
}

fn source(analysis: &Value, dataset: &str) -> Value {
    json!({"Name":"Saved orders","VersionDescription":"Initial release",
        "SourceEntity":{"SourceAnalysis":{"Arn":analysis["Arn"],
           "DataSetReferences":[{"DataSetPlaceholder":"orders","DataSetArn":dataset}]}}})
}

pub(super) async fn monthly(api: &Harness, account: &str) -> Value {
    let arn = data(
        api,
        account,
        "orders",
        json!([{"Name":"order_id","Type":"INTEGER"},{"Name":"amount","Type":"DECIMAL"}]),
    )
    .await;
    let analysis = publish(
        api,
        &format!("/accounts/{account}/analyses/orders-master"),
        json!({
        "Name":"Order analysis","Definition":{
        "DataSetIdentifierDeclarations":[{"Identifier":"Master","DataSetArn":arn}],
        "Sheets":[{"SheetId":"overview","Name":"Summary"}]}}),
        200,
    )
    .await;
    publish(
        api,
        &format!("/accounts/{account}/templates/monthly"),
        source(&analysis, &arn),
        200,
    )
    .await
}

#[tokio::test]
async fn dashboard_replacement_uses_the_stored_template_and_typed_columns() {
    let api = Harness::new();
    let template = monthly(&api, ACCOUNT).await;
    let base = format!("/accounts/{ACCOUNT}");
    let path = format!("{base}/templates/monthly");
    let (code, version) = api.call("GET", &path, None).await;
    assert_eq!(code, 200);
    assert_eq!(version["Template"]["Arn"], template["Arn"]);
    assert_eq!(
        version["Template"]["Version"]["Description"],
        "Initial release"
    );
    assert_eq!(version["Template"]["Version"]["VersionNumber"], 1);
    let (code, master) = api
        .call("GET", &format!("{base}/analyses/orders-master"), None)
        .await;
    assert_eq!(code, 200);
    assert_eq!(
        master["Analysis"]["Arn"],
        version["Template"]["Version"]["SourceEntityArn"]
    );
    let (code, definition) = api.call("GET", &format!("{path}/definition"), None).await;
    assert_eq!(code, 200, "{definition}");
    let configuration = &definition["Definition"]["DataSetConfigurations"][0];
    assert_eq!(configuration["Placeholder"], "orders");
    assert_eq!(
        configuration["DataSetSchema"]["ColumnSchemaList"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        api.call("GET", &format!("{path}?version-number=2"), None)
            .await
            .0,
        404
    );
    assert_eq!(
        api.call("GET", "/accounts/999999999999/templates/monthly", None)
            .await
            .0,
        404
    );
    assert_eq!(
        api.call_in_region("us-east-1", "GET", &path, None).await.0,
        404
    );
    let valid = data(
        &api,
        ACCOUNT,
        "compatible",
        json!([{"Name":"amount","Type":"DECIMAL"},{"Name":"order_id","Type":"INTEGER"}]),
    )
    .await;
    let missing = data(
        &api,
        ACCOUNT,
        "missing",
        json!([{"Name":"order_id","Type":"INTEGER"}]),
    )
    .await;
    let wrong = data(
        &api,
        ACCOUNT,
        "wrong",
        json!([{"Name":"order_id","Type":"INTEGER"},{"Name":"amount","Type":"STRING"}]),
    )
    .await;
    let origin = template["Arn"].as_str().unwrap();
    let absent = origin.replace("monthly", "absent");
    for (id, asset, slot, dataset, status) in [
        ("absent", absent.as_str(), "orders", &valid, 404),
        ("case", origin, "Orders", &valid, 400),
        ("dropped", origin, "orders", &missing, 400),
        ("type", origin, "orders", &wrong, 400),
        ("accepted", origin, "orders", &valid, 200),
    ] {
        let path = format!("{base}/dashboards/{id}");
        let payload = json!({"Name":"Sales","SourceEntity":{"SourceTemplate":{"Arn":asset,
            "DataSetReferences":[{"DataSetPlaceholder":slot,"DataSetArn":dataset}]}}});
        publish(&api, &path, payload, status).await;
        let (actual, read) = api.call("GET", &path, None).await;
        if status == 200 {
            assert_eq!(actual, 200);
            assert_eq!(read["Dashboard"]["Version"]["SourceEntityArn"], origin);
            assert_eq!(read["Dashboard"]["Version"]["DataSetArns"], json!([valid]));
        } else {
            assert_eq!(actual, 404, "rejected dashboard leaked: {read}");
        }
    }
    let master = &master["Analysis"];
    let draft = format!("{base}/templates/other");
    publish(&api, &draft, source(master, &valid), 400).await;
    assert_eq!(api.call("GET", &draft, None).await.0, 404);
    let correct = source(master, master["DataSetArns"][0].as_str().unwrap());
    publish(&api, &draft, correct.clone(), 200).await;
    publish(&api, &draft, correct, 409).await;
}
