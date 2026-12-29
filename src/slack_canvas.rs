use std::fmt;
use std::io::Read;

use clap::Subcommand;
use dekopon_provider_sdk::provider::endpoint::Base;
use dekopon_provider_sdk::provider::{
    Capability, ChildStdin, Code, Failure, Header, Http, HttpError, Proposal, Request, Response,
    Settings, Spawn, Stdout, Usage,
};
use dekopon_provider_sdk::{EffectKind, RiskLevel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{
    Chat, ChatSettings, HistoryError, SLACK_TS_PATTERN, Service, canonical_ts, check_status,
    history_http_error, retry_after, slack_failure, slack_file_id, slack_page, write_json,
};

const CANVAS_MIME: &str = "application/vnd.slack-docs";
const MAX_LOCATE_OUTPUT: usize = 512;

#[derive(Subcommand)]
pub(super) enum CanvasAction {
    /// Read a Slack canvas as Markdown
    Read { message_ts: String, file_id: String },
    #[command(hide = true)]
    Locate { message_ts: String, file_id: String },
}

pub(super) fn propose(action: CanvasAction, stdin_piped: bool) -> Result<Proposal<Chat>, Usage> {
    let (input, propose): (CanvasInput, fn(CanvasInput) -> Proposal<Chat>) = match action {
        CanvasAction::Read {
            message_ts,
            file_id,
        } => (
            CanvasInput {
                message_ts,
                file_id,
            },
            Proposal::to::<SlackCanvasRead>,
        ),
        CanvasAction::Locate {
            message_ts,
            file_id,
        } => (
            CanvasInput {
                message_ts,
                file_id,
            },
            Proposal::to::<SlackCanvasLocate>,
        ),
    };
    if stdin_piped || !input.valid() {
        return Err(Usage::new(
            "provide a canonical Slack message timestamp and file ID",
        ));
    }
    Ok(propose(input))
}

#[derive(Debug, Deserialize, Serialize, JsonSchema, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CanvasInput {
    #[schemars(regex(pattern = SLACK_TS_PATTERN))]
    message_ts: String,
    #[schemars(length(min = 2, max = 32), regex(pattern = "^F[A-Z0-9]+$"))]
    file_id: String,
}

impl CanvasInput {
    fn valid(&self) -> bool {
        canonical_ts(&self.message_ts) && slack_file_id(&self.file_id)
    }
}

pub struct SlackCanvasLocate;

impl Capability for SlackCanvasLocate {
    type Provider = Chat;
    const NAME: &'static str = "slack.canvas.locate";
    const DESCRIPTION: &'static str =
        "Locate a native canvas attachment in the current Slack thread";
    const EFFECT: EffectKind = EffectKind::ReadOnly;
    const RISK: RiskLevel = RiskLevel::Low;
    type Input = CanvasInput;
    type Needs = (Settings<ChatSettings>, Http);
    type Error = CanvasError;

    fn run(
        input: Self::Input,
        (settings, http): Self::Needs,
        out: &mut Stdout,
    ) -> Result<(), Self::Error> {
        if !input.valid() {
            return Err(CanvasError::InvalidInput);
        }
        let base = settings.into_inner().slack_base_url;
        let result = locate(&input, &base, &mut |request| http.send(request));
        write_json(&LocateReply { input, result }, out).map_err(CanvasError::from)
    }
}

pub struct SlackCanvasRead;

impl Capability for SlackCanvasRead {
    type Provider = Chat;
    const NAME: &'static str = "slack.canvas.read";
    const DESCRIPTION: &'static str =
        "Read Markdown from a canvas attached to the current Slack thread";
    const EFFECT: EffectKind = EffectKind::ReadOnly;
    const RISK: RiskLevel = RiskLevel::Low;
    type Input = CanvasInput;
    type Needs = (Settings<ChatSettings>, Spawn, Http);
    type Error = CanvasError;

    fn run(
        input: Self::Input,
        (settings, spawn, http): Self::Needs,
        out: &mut Stdout,
    ) -> Result<(), Self::Error> {
        if !input.valid() {
            return Err(CanvasError::InvalidInput);
        }
        let mut child = spawn
            .run(
                &format!(
                    "chat slack canvas locate {} {}",
                    input.message_ts, input.file_id
                ),
                ChildStdin::None,
            )
            .map_err(|_| CanvasError::LookupFailed)?;
        let mut stdout = Vec::new();
        let read = child
            .stdout
            .by_ref()
            .take((MAX_LOCATE_OUTPUT + 1) as u64)
            .read_to_end(&mut stdout);
        let exit = child.wait();
        if exit.status != 0 {
            return Err(CanvasError::LookupFailed);
        }
        read.map_err(|_| CanvasError::InvalidResponse)?;
        if stdout.len() > MAX_LOCATE_OUTPUT {
            return Err(CanvasError::InvalidResponse);
        }
        let reply: LocateReply =
            serde_json::from_slice(&stdout).map_err(|_| CanvasError::InvalidResponse)?;
        if reply.input != input {
            return Err(CanvasError::InvalidResponse);
        }
        let Matched::Canvas = reply.result?;
        let base = settings.into_inner().slack_base_url;
        let markdown = read_markdown(&input.file_id, &base, |request| http.send(request))?;
        write_json(
            &json!({"canvasId": input.file_id, "messageTs": input.message_ts, "markdown": markdown}),
            out,
        )
        .map_err(CanvasError::from)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LocateReply {
    input: CanvasInput,
    result: Result<Matched, CanvasError>,
}

#[derive(Deserialize, Serialize)]
enum Matched {
    Canvas,
}

#[derive(Deserialize)]
struct Replies {
    ok: bool,
    error: Option<String>,
    messages: Option<Vec<Message>>,
}

#[derive(Deserialize)]
struct Message {
    ts: String,
    #[serde(default)]
    files: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    id: Option<String>,
    mimetype: Option<String>,
}

fn locate(
    input: &CanvasInput,
    base: &Base,
    send: &mut dyn FnMut(Request) -> Result<Response, HttpError>,
) -> Result<Matched, CanvasError> {
    let uri = base
        .join(&format!(
            "/api/conversations.replies?oldest={}&inclusive=true&limit=10",
            input.message_ts
        ))
        .map_err(|_| CanvasError::InvalidResponse)?;
    let response = slack_page(uri, send)?;
    let reply: Replies =
        serde_json::from_slice(&response.body).map_err(|_| CanvasError::InvalidResponse)?;
    if !reply.ok {
        return Err(slack_failure(reply.error, retry_after(&response)).into());
    }
    let file = reply
        .messages
        .ok_or(CanvasError::InvalidResponse)?
        .into_iter()
        .find(|message| message.ts == input.message_ts)
        .and_then(|message| {
            message
                .files
                .into_iter()
                .find(|file| file.id.as_deref() == Some(&input.file_id))
        })
        .ok_or(CanvasError::AttachmentMissing)?;
    match file.mimetype.as_deref() {
        Some(CANVAS_MIME) => Ok(Matched::Canvas),
        _ => Err(CanvasError::UnsupportedAttachment),
    }
}

#[derive(Deserialize)]
struct Content {
    ok: bool,
    error: Option<String>,
    content: Option<String>,
}

fn read_markdown(
    canvas_id: &str,
    base: &Base,
    send: impl FnOnce(Request) -> Result<Response, HttpError>,
) -> Result<String, CanvasError> {
    let body = json!({"canvas_id": canvas_id, "content_type": "markdown"});
    let uri = base
        .join("/api/canvases.getContent")
        .map_err(|_| CanvasError::InvalidResponse)?;
    let header = Header::text("content-type", "application/json")
        .map_err(|_| CanvasError::InvalidResponse)?;
    let request = Request::new("POST", uri)
        .map_err(|_| CanvasError::InvalidResponse)?
        .with_header(header)
        .with_body(body.to_string().into_bytes());
    let response = send(request).map_err(|e| history_http_error(Service::Slack, e))?;
    check_status(Service::Slack, &response)?;
    if response.status != 200 {
        return Err(HistoryError::Answered(Service::Slack, response.status).into());
    }
    let reply: Content =
        serde_json::from_slice(&response.body).map_err(|_| CanvasError::InvalidResponse)?;
    if reply.ok {
        return reply.content.ok_or(CanvasError::InvalidResponse);
    }
    Err(slack_failure(reply.error, retry_after(&response)).into())
}

#[derive(Debug, Deserialize, Serialize)]
pub enum CanvasError {
    InvalidInput,
    LookupFailed,
    AttachmentMissing,
    UnsupportedAttachment,
    History(HistoryError),
    InvalidResponse,
}

impl From<HistoryError> for CanvasError {
    fn from(error: HistoryError) -> Self {
        Self::History(error)
    }
}

impl fmt::Display for CanvasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "provide a canonical Slack message timestamp and file ID",
            Self::LookupFailed => "canvas attachment lookup failed or was denied",
            Self::AttachmentMissing => {
                "canvas attachment was not found on that message in this thread"
            }
            Self::UnsupportedAttachment => "that attachment is not a native Slack canvas",
            Self::History(HistoryError::TooLarge) => {
                "Slack canvas response exceeded the byte limit"
            }
            Self::History(error) => {
                return error.describe(
                    f,
                    super::Read {
                        action: "the canvas read",
                        target: "the thread or canvas",
                        response: "canvas",
                    },
                );
            }
            Self::InvalidResponse => "invalid canvas response",
        })
    }
}

impl Failure for CanvasError {
    fn code(&self) -> Code {
        match self {
            Self::InvalidInput => Code::INVALID_INPUT,
            Self::LookupFailed => Code::new("canvas-lookup-failed"),
            Self::AttachmentMissing => Code::new("canvas-attachment-missing"),
            Self::UnsupportedAttachment => Code::new("unsupported-canvas-attachment"),
            Self::History(HistoryError::Unavailable(_)) => Code::new("canvas-unavailable"),
            Self::History(HistoryError::Answered(..) | HistoryError::Refused(_)) => {
                Code::new("http-failed")
            }
            Self::History(error) => error.code(),
            Self::InvalidResponse => Code::new("invalid-response"),
        }
    }
}

#[test]
fn native_canvas_transport_errors_survive_lookup_and_match_the_markdown_read() {
    for &(code, message, exit) in super::tests::TRANSPORT_ERRORS {
        let input = CanvasInput {
            message_ts: "1760000000.000002".into(),
            file_id: format!("F{}", "1".repeat(31)),
        };
        let mut fail = |_| {
            Err(HttpError {
                code,
                message: "private".into(),
            })
        };
        let result = locate(&input, &super::SLACK, &mut fail);
        let bytes = serde_json::to_vec(&LocateReply { input, result }).unwrap();
        assert!(bytes.len() < MAX_LOCATE_OUTPUT);
        let reply: LocateReply = serde_json::from_slice(&bytes).unwrap();
        let post = read_markdown(&reply.input.file_id, &super::SLACK, fail);
        for error in [reply.result.err().unwrap(), post.unwrap_err()] {
            assert!(
                matches!(error, CanvasError::History(HistoryError::Transport(Service::Slack, cause)) if cause == code)
            );
            assert_eq!(error.code().status().get(), exit);
            assert_eq!(
                error.to_string(),
                message
                    .replace("SERVICE", "Slack")
                    .replace("this read", "the canvas read")
            );
        }
    }
}
