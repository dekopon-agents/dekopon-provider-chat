use serde::{Deserialize, Serialize};
use serde_json::{Value, json, value::RawValue};
use url::Url;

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

pub(super) fn read(raw: &RawValue) -> (String, Vec<Reaction>) {
    // Repeated optional keys must not invalidate the message or interfere with card recognition.
    let Ok(details) = serde_json::from_str::<Details>(raw.get()) else {
        return (String::new(), Vec::new());
    };
    (
        image_lines(&details.attachments),
        reactions(&details.reactions),
    )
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

pub(super) fn text(typed: &str, images: &str) -> String {
    match (typed, images) {
        ("", _) => super::message_text(images),
        (_, "") => super::message_text(typed),
        _ => super::message_text(&format!("{typed}\n{images}")),
    }
}
