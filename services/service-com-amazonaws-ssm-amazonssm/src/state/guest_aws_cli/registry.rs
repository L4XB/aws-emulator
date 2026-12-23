// SPDX-License-Identifier: CC0-1.0

//! Read Model Registry groups and versions using the session of this managed node.
//! All decisions, lookups and response fields come from the in-process SageMaker service.

use super::{cli, cli_options, failed, reported, GuestAwsCli, ProgramStreams};
use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::serde_json::{json, Value};

const SERVICE: &str = "sagemaker";

pub(super) struct Read {
    operation: &'static str,
    region: Option<String>,
    body: String,
    printing: cli_options::Printing,
}

pub(super) fn requested(arguments: &[String]) -> Option<Read> {
    let mut words = arguments.iter().map(String::as_str);
    if words.next()? != SERVICE {
        return None;
    }
    let (operation, member, parameter) = match words.next()? {
        "describe-model-package-group" => (
            "DescribeModelPackageGroup",
            "ModelPackageGroupName",
            "model-package-group-name",
        ),
        "describe-model-package" => (
            "DescribeModelPackage",
            "ModelPackageName",
            "model-package-name",
        ),
        _ => return None,
    };
    let line = cli_options::CommandLine::read(words, &cli_options::switches_of(&[]), &[])?;
    let mut allowed = cli_options::GLOBAL_PARAMETERS.to_vec();
    allowed.push(parameter);
    if !line.names_only(&allowed) {
        return None;
    }
    Some(Read {
        operation,
        region: line.region(),
        body: json!({(member):line.one(parameter)?}).to_string(),
        printing: cli_options::requested_printing(&line)?,
    })
}

impl GuestAwsCli {
    pub(super) fn registry_read(&self, read: &Read, default_region: &str) -> ProgramStreams {
        let region = read.region.as_deref().unwrap_or(default_region);
        if let Err(detail) = self.admits_call(SERVICE, read.operation, region, &read.body) {
            return failed(cli_options::COMMAND_SERVICE_ERROR, &detail);
        }
        let (key, secret, token) = match self.signing_as() {
            Ok(session) => session,
            Err(detail) => return failed(cli_options::COMMAND_ERROR, &detail),
        };
        reported(self.made(async {
            let mut request = ::http::Request::builder()
                .method("POST")
                .uri("https://127.0.0.1/")
                .header("host", "127.0.0.1")
                .header("content-type", "application/x-amz-json-1.1")
                .header("x-amz-target", format!("SageMaker.{}", read.operation))
                .header("x-amz-security-token", token)
                .body(read.body.as_bytes().to_vec())
                .map_err(|_| "Could not prepare registry request".to_owned())?;
            ::service_common::in_process_sigv4::sign_in_process_request_as(
                &mut request,
                SERVICE,
                region,
                &key,
                &secret,
            )
            .await
            .map_err(|_| "Could not sign registry request".to_owned())?;
            let request = ::aws_smithy_runtime_api::http::Request::try_from(
                request.map(::aws_smithy_types::body::SdkBody::from),
            )
            .map_err(|_| "Could not bind registry request".to_owned())?;
            let response = HttpConnector::call(&self.callback.http_connector(), request)
                .await
                .map_err(|_| "Registry transport failed".to_owned())?;
            let body = response.body().bytes().ok_or("Missing registry reply")?;
            let answer: Value =
                ::serde_json::from_slice(body).map_err(|_| "Invalid registry reply")?;
            if !(200..300).contains(&response.status().as_u16()) {
                let code = answer["__type"]
                    .as_str()
                    .unwrap_or("ServiceError")
                    .rsplit('#')
                    .next()
                    .unwrap_or("ServiceError");
                let message = answer["Message"]
                    .as_str()
                    .or_else(|| answer["message"].as_str())
                    .unwrap_or("Registry request failed");
                return Err(cli::service_answered(read.operation, code, message));
            }
            cli_options::printed_selection(&answer, read.printing.0, read.printing.1.as_ref())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &str) -> Option<Read> {
        requested(
            &args
                .split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn registry_arguments_are_bound_to_the_requested_operation() {
        let group = parse("sagemaker describe-model-package-group --model-package-group-name sample --output json").unwrap();
        assert_eq!(group.operation, "DescribeModelPackageGroup");
        assert_eq!(
            group.body,
            json!({"ModelPackageGroupName":"sample"}).to_string()
        );
        let version = parse(
            "sagemaker describe-model-package --model-package-name sample/42 --region us-east-1",
        )
        .unwrap();
        assert_eq!(version.operation, "DescribeModelPackage");
        assert_eq!(
            version.body,
            json!({"ModelPackageName":"sample/42"}).to_string()
        );
        assert_eq!(version.region.as_deref(), Some("us-east-1"));
    }

    #[test]
    fn registry_reader_rejects_other_commands_and_unsupported_parameters() {
        for args in [
            "sagemaker describe-model-package",
            "sagemaker describe-model-package --model-package-group-name sample",
            "sagemaker describe-model-package-group --model-package-name sample",
            "sagemaker delete-model-package --model-package-name sample",
            "sagemaker describe-model-package --model-package-name sample --endpoint-url local",
            "sagemaker describe-model-package --model-package-name sample --region one two",
        ] {
            assert!(parse(args).is_none(), "{args}");
        }
    }
}
