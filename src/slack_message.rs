use std::fmt;

use clap::Subcommand;
use dekopon_provider_sdk::provider::{Capability, Code, Failure, Proposal, Stdout, Usage};
use dekopon_provider_sdk::{EffectKind, RiskLevel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Chat, SLACK_TS_PATTERN, canonical_ts};

#[derive(Subcommand)]
pub(super) enum MessageAction {
    /// Post TEXT, or only the files queued for your reply, in this conversation
    Post {
        #[arg(allow_hyphen_values = true)]
        text: Option<String>,
    },
    /// Replace the text of a message you posted in this conversation
    Edit {
        ts: String,
        #[arg(allow_hyphen_values = true)]
        text: String,
    },
    /// Delete a message you posted in this conversation
    Delete { ts: String },
    /// Print a link to a message in this conversation
    Permalink { ts: String },
}

pub(super) fn propose(action: MessageAction, stdin_piped: bool) -> Result<Proposal<Chat>, Usage> {
    let (verb, proposal) = match action {
        MessageAction::Post { text } => ("post", PostInput { text }.checked()),
        MessageAction::Edit { ts, text } => ("edit", EditInput { ts, text }.checked()),
        MessageAction::Delete { ts } => ("delete", MessageRef { ts }.checked_as::<Delete>()),
        MessageAction::Permalink { ts } => {
            ("permalink", MessageRef { ts }.checked_as::<Permalink>())
        }
    };
    if stdin_piped {
        return Err(Usage::new(format!(
            "chat slack message {verb}: pass TEXT as an argument; stdin is not read"
        )));
    }
    proposal.map_err(|error| Usage::new(format!("chat slack message {verb}: {error}")))
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum MessageError {
    InvalidTimestamp,
    BlankText,
}

impl fmt::Display for MessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidTimestamp => "TS must be a Slack timestamp like 1760000000.000100",
            Self::BlankText => "TEXT must not be blank",
        })
    }
}

impl Failure for MessageError {
    fn code(&self) -> Code {
        Code::INVALID_INPUT
    }
}

fn check_ts(ts: &str) -> Result<(), MessageError> {
    if canonical_ts(ts) {
        Ok(())
    } else {
        Err(MessageError::InvalidTimestamp)
    }
}

fn check_text(text: &str) -> Result<(), MessageError> {
    if text.trim().is_empty() {
        Err(MessageError::BlankText)
    } else {
        Ok(())
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PostInput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    text: Option<String>,
}

impl PostInput {
    fn check(&self) -> Result<(), MessageError> {
        self.text.as_deref().map_or(Ok(()), check_text)
    }

    fn checked(self) -> Result<Proposal<Chat>, MessageError> {
        self.check()?;
        Ok(Proposal::to::<Post>(self))
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditInput {
    #[schemars(regex(pattern = SLACK_TS_PATTERN))]
    ts: String,
    #[schemars(length(min = 1))]
    text: String,
}

impl EditInput {
    fn check(&self) -> Result<(), MessageError> {
        check_ts(&self.ts)?;
        check_text(&self.text)
    }

    fn checked(self) -> Result<Proposal<Chat>, MessageError> {
        self.check()?;
        Ok(Proposal::to::<Edit>(self))
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MessageRef {
    #[schemars(regex(pattern = SLACK_TS_PATTERN))]
    ts: String,
}

impl MessageRef {
    fn checked_as<C: Capability<Provider = Chat, Input = Self>>(
        self,
    ) -> Result<Proposal<Chat>, MessageError> {
        check_ts(&self.ts)?;
        Ok(Proposal::to::<C>(self))
    }
}

pub struct Post;

impl Capability for Post {
    type Provider = Chat;
    const NAME: &'static str = "slack.message.post";
    const DESCRIPTION: &'static str =
        "Post text or the queued reply files in the current Slack conversation";
    const EFFECT: EffectKind = EffectKind::ExternalWrite;
    const RISK: RiskLevel = RiskLevel::Medium;
    type Input = PostInput;
    type Needs = ();
    type Error = MessageError;

    fn run(input: Self::Input, (): (), _out: &mut Stdout) -> Result<(), Self::Error> {
        input.check()
    }
}

pub struct Edit;

impl Capability for Edit {
    type Provider = Chat;
    const NAME: &'static str = "slack.message.edit";
    const DESCRIPTION: &'static str =
        "Replace the text of the agent's own message in the current Slack conversation";
    const EFFECT: EffectKind = EffectKind::ExternalWrite;
    const RISK: RiskLevel = RiskLevel::Medium;
    type Input = EditInput;
    type Needs = ();
    type Error = MessageError;

    fn run(input: Self::Input, (): (), _out: &mut Stdout) -> Result<(), Self::Error> {
        input.check()
    }
}

pub struct Delete;

impl Capability for Delete {
    type Provider = Chat;
    const NAME: &'static str = "slack.message.delete";
    const DESCRIPTION: &'static str =
        "Delete the agent's own message from the current Slack conversation";
    const EFFECT: EffectKind = EffectKind::ExternalWrite;
    const RISK: RiskLevel = RiskLevel::Medium;
    type Input = MessageRef;
    type Needs = ();
    type Error = MessageError;

    fn run(input: Self::Input, (): (), _out: &mut Stdout) -> Result<(), Self::Error> {
        check_ts(&input.ts)
    }
}

pub struct Permalink;

impl Capability for Permalink {
    type Provider = Chat;
    const NAME: &'static str = "slack.message.permalink";
    const DESCRIPTION: &'static str = "Get a link to a message in the current Slack conversation";
    const EFFECT: EffectKind = EffectKind::ReadOnly;
    const RISK: RiskLevel = RiskLevel::Low;
    type Input = MessageRef;
    type Needs = ();
    type Error = MessageError;

    fn run(input: Self::Input, (): (), _out: &mut Stdout) -> Result<(), Self::Error> {
        check_ts(&input.ts)
    }
}
