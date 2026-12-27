use std::fmt;

use clap::Subcommand;
use dekopon_provider_sdk::provider::{Capability, Code, Failure, Proposal, Stdout, Usage};
use dekopon_provider_sdk::{EffectKind, RiskLevel};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Chat, SLACK_TS_PATTERN, canonical_ts};

pub(super) const POST_HELP: &str =
    "Post TEXT, or only the files queued for your reply, in this conversation";

#[derive(Subcommand)]
pub(super) enum PostAction {
    #[command(about = POST_HELP)]
    Post(PostInput),
}

impl PostAction {
    pub(super) fn propose<C: Capability<Provider = Chat, Input = PostInput>>(
        self,
        stdin_piped: bool,
    ) -> Result<Proposal<Chat>, Usage> {
        let Self::Post(input) = self;
        let proposal = input.check().map(|()| Proposal::to::<C>(input));
        checked(C::NAME, proposal, stdin_piped)
    }
}

#[derive(Subcommand)]
pub(super) enum SlackAction {
    #[command(flatten)]
    Post(PostAction),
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

pub(super) fn propose_slack(
    action: SlackAction,
    stdin_piped: bool,
) -> Result<Proposal<Chat>, Usage> {
    let (name, proposal) = match action {
        SlackAction::Post(post) => return post.propose::<SlackPost>(stdin_piped),
        SlackAction::Edit { ts, text } => (Edit::NAME, EditInput { ts, text }.checked()),
        SlackAction::Delete { ts } => (Delete::NAME, MessageRef { ts }.checked_as::<Delete>()),
        SlackAction::Permalink { ts } => {
            (Permalink::NAME, MessageRef { ts }.checked_as::<Permalink>())
        }
    };
    checked(name, proposal, stdin_piped)
}

fn checked(
    name: &str,
    proposal: Result<Proposal<Chat>, MessageError>,
    stdin_piped: bool,
) -> Result<Proposal<Chat>, Usage> {
    let command = || name.replace('.', " ");
    if stdin_piped {
        return Err(Usage::new(format!(
            "chat {}: pass TEXT as an argument; stdin is not read",
            command()
        )));
    }
    proposal.map_err(|error| Usage::new(format!("chat {}: {error}", command())))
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

#[derive(clap::Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PostInput {
    #[arg(allow_hyphen_values = true)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(length(min = 1))]
    text: Option<String>,
}

impl PostInput {
    fn check(&self) -> Result<(), MessageError> {
        self.text.as_deref().map_or(Ok(()), check_text)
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

macro_rules! post_capability {
    ($post:ident, $name:literal, $service:literal) => {
        pub struct $post;

        impl Capability for $post {
            type Provider = Chat;
            const NAME: &'static str = $name;
            const DESCRIPTION: &'static str = concat!(
                "Post text or the queued reply files in the current ",
                $service,
                " conversation"
            );
            const EFFECT: EffectKind = EffectKind::ExternalWrite;
            const RISK: RiskLevel = RiskLevel::Medium;
            type Input = PostInput;
            type Needs = ();
            type Error = MessageError;

            fn run(input: Self::Input, (): (), _out: &mut Stdout) -> Result<(), Self::Error> {
                input.check()
            }
        }
    };
}

post_capability!(SlackPost, "slack.message.post", "Slack");
post_capability!(DiscordPost, "discord.message.post", "Discord");
post_capability!(WhatsAppPost, "whatsapp.message.post", "WhatsApp");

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
