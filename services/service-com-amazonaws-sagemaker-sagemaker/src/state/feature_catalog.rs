// SPDX-License-Identifier: CC0-1.0

//! Publish the offline writer's Parquet layout to the co-located Glue catalog.
//! https://docs.aws.amazon.com/sagemaker/latest/APIReference/API_OfflineStoreConfig.html
//! An explicitly disabled association is metadata only. Iceberg has a different layout.

use crate::ops::types::{DataCatalogConfig, FeatureDefinition, OfflineStoreConfig};
use aws_smithy_runtime_api::client::http::HttpConnector;
use aws_smithy_types::body::SdkBody;
use serde_json::{json, Value};
use smithy_server_runtime::EmbeddedEmulator;
use std::time::SystemTime;

pub(crate) struct CatalogTable {
    config: DataCatalogConfig,
    input: Value,
}

impl CatalogTable {
    pub(crate) fn for_store(
        store: Option<&OfflineStoreConfig>,
        name: &str,
        created: SystemTime,
        features: &[FeatureDefinition],
    ) -> Option<Self> {
        let store = store?;
        if store.disable_glue_table_creation == Some(true)
            || !matches!(
                store.table_format.as_deref(),
                None | Some("Glue" | "Default")
            )
        {
            return None;
        }
        let location = store.s3_storage_config.resolved_output_s3_uri.as_deref()?;
        let config = store.data_catalog_config.clone().unwrap_or_else(|| {
            let suffix = created
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            DataCatalogConfig {
                catalog: "AwsDataCatalog".into(),
                database: "sagemaker_featurestore".into(),
                table_name: format!("{}_{suffix}", name.to_ascii_lowercase().replace('-', "_")),
            }
        });
        // Do not redirect a custom catalog into the account's default Glue catalog.
        if !config.catalog.eq_ignore_ascii_case("AwsDataCatalog") {
            return None;
        }
        // The companion Runtime currently serializes ValueAsString as UTF-8 for
        // all user columns (including numeric features), plus two millisecond
        // timestamps and a boolean. Glue must match the files actually emitted.
        let mut columns: Vec<_> = features
            .iter()
            .map(|f| json!({"Name": f.feature_name, "Type": "string"}))
            .collect();
        columns.extend([
            json!({"Name":"write_time","Type":"timestamp"}),
            json!({"Name":"api_invocation_time","Type":"timestamp"}),
            json!({"Name":"is_deleted","Type":"boolean"}),
        ]);
        let partitions: Vec<_> = ["year", "month", "day", "hour"]
            .into_iter()
            .map(|key| json!({"Name": key, "Type": "string"}))
            .collect();
        let input = json!({
            "DatabaseName": config.database,
            "TableInput": {
                "Name": config.table_name,
                "TableType": "EXTERNAL_TABLE",
                "Parameters": {"classification": "parquet", "EXTERNAL": "TRUE"},
                "PartitionKeys": partitions,
                "StorageDescriptor": {
                    "Location": location,
                    "Columns": columns,
                    "InputFormat": "org.apache.hadoop.hive.ql.io.parquet.MapredParquetInputFormat",
                    "OutputFormat": "org.apache.hadoop.hive.ql.io.parquet.MapredParquetOutputFormat",
                    "SerdeInfo": {"SerializationLibrary": "org.apache.hadoop.hive.ql.io.parquet.serde.ParquetHiveSerDe"}
                }
            }
        });
        Some(Self { config, input })
    }

    /// The control-plane-only emulator has no Glue service. Expose a generated
    /// association only after the actual Glue service accepts the new table.
    pub(crate) async fn publish(
        self,
        callback: &EmbeddedEmulator,
        region: &str,
    ) -> Result<Option<DataCatalogConfig>, String> {
        let db = json!({"DatabaseInput": {"Name": self.config.database}});
        match glue(callback, region, "CreateDatabase", db).await {
            Err(code) if code == "UnknownService" => return Ok(None),
            Err(code) if code == "AlreadyExistsException" => {}
            Err(code) => return Err(format!("Glue CreateDatabase: {code}")),
            Ok(()) => {}
        }
        glue(callback, region, "CreateTable", self.input)
            .await
            .map_err(|code| format!("Glue CreateTable: {code}"))?;
        Ok(Some(self.config))
    }
}

async fn glue(
    callback: &EmbeddedEmulator,
    region: &str,
    operation: &str,
    body: Value,
) -> Result<(), String> {
    let host = format!("glue.{region}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(body.to_string().into_bytes())
        .map_err(|_| "invalid request")?;
    service_common::in_process_sigv4::sign_callback_request(&mut request, "glue", region, callback)
        .await
        .map_err(|_| "signing failed")?;
    let (parts, bytes) = request.into_parts();
    let request = http::Request::from_parts(parts, SdkBody::from(bytes));
    let request =
        aws_smithy_runtime_api::http::Request::try_from(request).map_err(|_| "invalid callback")?;
    let response = HttpConnector::call(&callback.http_connector(), request)
        .await
        .map_err(|_| "transport failed")?;
    if response.status().as_u16() == 200 {
        return Ok(());
    }
    let body = serde_json::from_slice::<Value>(response.body().bytes().unwrap_or_default())
        .unwrap_or_default();
    let code = body["__type"]
        .as_str()
        .or_else(|| response.headers().get("x-amzn-errortype"))
        .unwrap_or("unrecognized failure");
    Err(code.rsplit('#').next().unwrap_or(code).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::S3StorageConfig;

    #[test]
    fn only_a_resolved_enabled_glue_store_owns_a_table() {
        let mut store = OfflineStoreConfig::default();
        let table = |s: &OfflineStoreConfig| {
            CatalogTable::for_store(Some(s), "Hourly-Readings", SystemTime::UNIX_EPOCH, &[])
        };
        assert!(table(&store).is_none());
        store.s3_storage_config = S3StorageConfig {
            resolved_output_s3_uri: Some("s3://records/archive/data".into()),
            ..Default::default()
        };
        let default = table(&store).unwrap();
        assert_eq!(default.config.table_name, "hourly_readings_0");
        assert_eq!(
            default.input["TableInput"]["StorageDescriptor"]["Location"],
            "s3://records/archive/data"
        );
        store.data_catalog_config = Some(DataCatalogConfig {
            database: "warehouse".into(),
            catalog: "AwsDataCatalog".into(),
            table_name: "samples".into(),
        });
        let named = table(&store).unwrap();
        assert_eq!(named.input["DatabaseName"], "warehouse");
        assert_eq!(named.input["TableInput"]["Name"], "samples");
        store.disable_glue_table_creation = Some(true);
        assert!(table(&store).is_none());
        store.disable_glue_table_creation = Some(false);
        store.table_format = Some("Iceberg".into());
        assert!(table(&store).is_none());
    }
}
