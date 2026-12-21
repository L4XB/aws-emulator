// SPDX-License-Identifier: CC0-1.0

//! Collect the same decisions used by ClassifierEvaluationMetrics. A plain-text
//! model publishes one confusion_matrix.json in the requested S3 archive.
//! https://docs.aws.amazon.com/comprehend/latest/dg/train-classifier-output.html

use super::{TrainedClassifier, MAX_CLASSIFIER_LABELS, MULTI_LABEL_MODE};
use std::collections::BTreeSet;

enum Counts {
    Classes(Vec<Vec<u32>>),
    Labels(Vec<[[u32; 2]; 2]>),
}

pub(crate) struct Matrix {
    labels: Vec<String>,
    counts: Counts,
}

impl Matrix {
    pub(crate) fn new(
        model: &TrainedClassifier,
        data: &[(Vec<String>, String)],
    ) -> Result<Self, String> {
        // The fit already bounds the vocabulary. Bound unseen holdout labels
        // too, before allocating the square matrix.
        let mut names: BTreeSet<_> = model.labels.keys().collect();
        for (expected, _) in data {
            for label in expected {
                names.insert(label);
                if names.len() > MAX_CLASSIFIER_LABELS {
                    return Err(
                        "The evaluation vocabulary exceeds the classifier label limit.".to_string(),
                    );
                }
            }
        }
        let size = names.len();
        let counts = if model.mode == MULTI_LABEL_MODE {
            Counts::Labels(vec![[[0; 2]; 2]; size])
        } else {
            Counts::Classes(vec![vec![0; size]; size])
        };
        Ok(Self {
            labels: names.into_iter().cloned().collect(),
            counts,
        })
    }

    pub(crate) fn observe(
        &mut self,
        actual: &[String],
        predicted: &[String],
    ) -> Result<(), String> {
        match &mut self.counts {
            Counts::Classes(values) => {
                let position = |labels: &[String]| match labels {
                    [label] => self
                        .labels
                        .binary_search(label)
                        .map_err(|_| "Unknown class".to_string()),
                    _ => Err("A multi-class prediction must have exactly one label.".to_string()),
                };
                values[position(actual)?][position(predicted)?] += 1;
            }
            Counts::Labels(values) => {
                // Both axes are [absent, present]. Rows are actual labels.
                let actual: BTreeSet<_> = actual.iter().collect();
                let predicted: BTreeSet<_> = predicted.iter().collect();
                for (matrix, label) in values.iter_mut().zip(&self.labels) {
                    let row = usize::from(actual.contains(label));
                    let column = usize::from(predicted.contains(label));
                    matrix[row][column] += 1;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn archive(self) -> Result<Vec<u8>, String> {
        // Serialize the potentially large array directly, without a Value
        // allocation per cell.
        let (kind, counts) = match self.counts {
            Counts::Classes(rows) => ("multi_class", serde_json::to_string(&rows)),
            Counts::Labels(rows) => ("multi_label", serde_json::to_string(&rows)),
        };
        let counts = counts.map_err(|err| err.to_string())?;
        let labels = serde_json::to_string(&self.labels).map_err(|err| err.to_string())?;
        let json = format!(
            r#"{{"type":"{kind}","confusion_matrix":{counts},"labels":{labels},"all_labels":{labels}}}"#
        );
        crate::state::named_archive("confusion_matrix.json", &json).map_err(|err| err.to_string())
    }
}

pub(crate) struct Delivery {
    pub(crate) id: String,
    pub(crate) prefix: String,
    pub(crate) key_id: Option<String>,
    pub(crate) published: Option<String>,
}

impl Delivery {
    pub(crate) async fn publish(
        &mut self,
        client: &aws_sdk_s3::Client,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        let target =
            crate::state::parse_s3_uri(&self.prefix).ok_or("Invalid classifier output URI.")?;
        let prefix = match target.key.trim_end_matches('/') {
            "" => String::new(),
            key => format!("{key}/"),
        };
        let key = format!(
            "{prefix}{}-classifier-{}/output/output.tar.gz",
            engine::EMULATOR_ACCOUNT_ID,
            self.id
        );
        let mut request = client
            .put_object()
            .bucket(&target.bucket)
            .key(&key)
            .content_type("application/x-gzip")
            .body(aws_sdk_s3::primitives::ByteStream::from(bytes));
        if let Some(key_id) = &self.key_id {
            request = request
                .server_side_encryption(aws_sdk_s3::types::ServerSideEncryption::AwsKms)
                .ssekms_key_id(key_id);
        }
        request.send().await.map_err(|err| {
            format!(
                "Could not write classifier evaluation to s3://{}/{}: {}",
                target.bucket,
                key,
                aws_smithy_types::error::display::DisplayErrorContext(&err)
            )
        })?;
        self.published = Some(format!("s3://{}/{key}", target.bucket));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_label_counts_absence_and_presence_per_label() {
        let mut matrix = Matrix {
            labels: vec!["a".into(), "b".into()],
            counts: Counts::Labels(vec![[[0; 2]; 2]; 2]),
        };
        matrix
            .observe(&["a".into(), "b".into()], &["b".into()])
            .unwrap();
        matrix.observe(&[], &["b".into()]).unwrap();
        matrix.observe(&["a".into()], &["a".into()]).unwrap();
        let Counts::Labels(rows) = matrix.counts else {
            panic!("wrong mode")
        };
        assert_eq!(rows, vec![[[1, 0], [1, 1]], [[1, 1], [0, 1]]]);
    }
}
