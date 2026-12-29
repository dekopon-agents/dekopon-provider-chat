use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use url::Url;

use super::{NO_TEXT, SlackHistoryInput};

const MAX_IMAGE_BLOCKS: usize = 4;
const MAX_IMAGE_ALT_BYTES: usize = 1024;
const MAX_IMAGE_URL_BYTES: usize = 2048;

#[derive(Deserialize)]
struct Details {
    #[serde(default)]
    attachments: Value,
    #[serde(default)]
    reactions: Value,
}

impl Details {
    fn has_attachments(&self) -> bool {
        self.attachments
            .as_array()
            .is_some_and(|items| !items.is_empty())
    }
}

fn has_blocks(blocks: Option<&RawValue>) -> bool {
    blocks.is_some_and(|blocks| {
        serde_json::from_str::<Vec<&RawValue>>(blocks.get()).is_ok_and(|items| !items.is_empty())
    })
}

pub(super) fn hidden_in_preview(raw: &RawValue, blocks: Option<&RawValue>) -> bool {
    has_blocks(blocks)
        || serde_json::from_str::<Details>(raw.get()).is_ok_and(|details| details.has_attachments())
}

#[derive(Default)]
pub(super) struct Projection {
    images: String,
    has_attachments: bool,
    pub(super) reactions: Vec<Reaction>,
}

pub(super) fn read(raw: &RawValue) -> Projection {
    // Repeated optional keys must not invalidate the message or interfere with card recognition.
    let Ok(details) = serde_json::from_str::<Details>(raw.get()) else {
        return Projection::default();
    };
    Projection {
        images: image_lines(&details.attachments),
        has_attachments: details.has_attachments(),
        reactions: reactions(&details.reactions),
    }
}

pub(super) fn blocks(raw: &RawValue) -> Result<Box<Value>, super::HistoryError> {
    let mut blocks =
        serde_json::from_str(raw.get()).map_err(|_| super::HistoryError::InvalidResponse)?;
    remove_private_urls(&mut blocks);
    Ok(Box::new(blocks))
}

fn remove_private_urls(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(remove_private_urls),
        Value::Object(fields) => {
            fields.remove("url_private");
            fields.remove("url_private_download");
            if let Some(Value::Object(file)) = fields.get_mut("slack_file") {
                file.remove("url");
            }
            fields.values_mut().for_each(remove_private_urls);
        }
        Value::String(text) => remove_file_links(text),
        _ => {}
    }
}

fn remove_file_links(text: &mut String) {
    if !text.contains("/files-") {
        return;
    }
    let delimiter = |c: char| c.is_whitespace() || "<>|\",".contains(c);
    let mut clean = String::new();
    for part in text.split_inclusive(delimiter) {
        let token = part.trim_end_matches(delimiter);
        let lower = token.to_ascii_lowercase();
        let private = ["https://files.slack", "http://files.slack"]
            .into_iter()
            .filter_map(|prefix| lower.find(prefix))
            .find(|&start| {
                Url::parse(&token[start..]).is_ok_and(|url| {
                    matches!(
                        url.host_str(),
                        Some("files.slack.com" | "files.slack-gov.com")
                    ) && (url.path().starts_with("/files-pri/")
                        || url.path().starts_with("/files-tmb/"))
                })
            });
        if let Some(start) = private {
            clean.push_str(&part[..start]);
            clean.push_str(&part[token.len()..]);
        } else {
            clean.push_str(part);
        }
    }
    *text = clean;
}

#[derive(Serialize)]
pub(super) struct Reaction {
    name: String,
    count: u64,
    users: Vec<String>,
}

fn reactions(value: &Value) -> Vec<Reaction> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item["name"].as_str().filter(|name| !name.is_empty())?;
            let count = item["count"].as_u64()?;
            let users = item["users"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|id| super::bounded(id, 256))
                .collect();
            Some(Reaction {
                name: super::bounded(name, 256),
                count,
                users,
            })
        })
        .collect()
}

fn image_lines(attachments: &Value) -> String {
    attachments
        .as_array()
        .into_iter()
        .flatten()
        .filter(|attachment| {
            ["from_url", "original_url", "is_msg_unfurl", "is_share"]
                .iter()
                .all(|key| attachment[key].is_null())
        })
        .filter_map(|attachment| attachment["blocks"].as_array())
        .flatten()
        .filter(|block| block["type"] == "image")
        .filter_map(image_line)
        .take(MAX_IMAGE_BLOCKS)
        .collect::<Vec<_>>()
        .join("\n")
}

fn image_line(block: &Value) -> Option<String> {
    let mut alt = String::new();
    if let Some(text) = block["alt_text"].as_str() {
        for c in text.trim().chars().filter(|c| !c.is_control()) {
            if alt.len() + c.len_utf8() > MAX_IMAGE_ALT_BYTES {
                break;
            }
            alt.push(c);
        }
    }
    let url = block["image_url"]
        .as_str()
        .filter(|url| url.len() <= MAX_IMAGE_URL_BYTES)
        .and_then(|url| match Url::parse(url) {
            Ok(url) if url.scheme() == "https" => Some(url),
            Ok(_) | Err(_) => None,
        });
    match (alt.trim(), url) {
        ("", None) => None,
        ("", Some(url)) => Some(format!("[Slack image — url: {}]", json!(url.as_str()))),
        (alt, None) => Some(format!("[Slack image — alt text: {}]", json!(alt))),
        (alt, Some(url)) => Some(format!(
            "[Slack image — alt text: {}; url: {}]",
            json!(alt),
            json!(url.as_str())
        )),
    }
}

impl Projection {
    pub(super) fn text(
        &self,
        typed: &str,
        blocks: Option<&RawValue>,
        input: &SlackHistoryInput,
    ) -> String {
        let mut text = match (typed, self.images.as_str()) {
            ("", images) => super::message_text(images),
            (_, "") => super::message_text(typed),
            (_, images) => super::message_text(&format!("{typed}\n{images}")),
        };
        if input.blocks {
            remove_file_links(&mut text);
        }
        if !text.is_empty() {
            return text;
        }
        if !input.blocks && has_blocks(blocks) {
            return format!("[{NO_TEXT}; --blocks shows it]");
        }
        if self.has_attachments {
            return format!("[{NO_TEXT}]");
        }
        text
    }
}
