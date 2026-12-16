use dekopon_chat_provider::Chat;
use dekopon_provider_sdk::{CommandRunOutcome, EffectKind, RiskLevel, provider};
use dekopon_provider_sdk_testkit::{Harness, Native};
use serde_json::{Value, json};

use super::component;

const TS: &str = "1700000000.000100";

fn run(words: &[&str], stdin_piped: bool) -> CommandRunOutcome {
    let argv = words
        .iter()
        .map(|word| (*word).to_owned())
        .collect::<Vec<_>>();
    provider::command::<Chat>(&argv, stdin_piped)
}

fn commands() -> [(Vec<&'static str>, &'static str, Value); 6] {
    [
        (
            vec!["slack", "message", "post", "hello there"],
            "chat.slack.message.post",
            json!({"text": "hello there"}),
        ),
        (
            vec!["slack", "message", "post"],
            "chat.slack.message.post",
            json!({}),
        ),
        (
            vec!["slack", "message", "post", "- a list item"],
            "chat.slack.message.post",
            json!({"text": "- a list item"}),
        ),
        (
            vec!["slack", "message", "edit", TS, "fixed text"],
            "chat.slack.message.edit",
            json!({"ts": TS, "text": "fixed text"}),
        ),
        (
            vec!["slack", "message", "delete", TS],
            "chat.slack.message.delete",
            json!({"ts": TS}),
        ),
        (
            vec!["slack", "message", "permalink", TS],
            "chat.slack.message.permalink",
            json!({"ts": TS}),
        ),
    ]
}

#[test]
fn message_commands_propose_their_capability_with_exactly_the_named_inputs() {
    for (words, capability, input) in commands() {
        assert!(
            matches!(
                run(&words, false),
                CommandRunOutcome::Proposed { capability: proposed, input: value, secret_use: None }
                    if proposed.as_str() == capability && value == input
            ),
            "{words:?}"
        );
    }
}

#[test]
fn message_manifest_marks_writes_medium_and_permalink_read_only_low() {
    let manifest = provider::manifest::<Chat>().expect("manifest");
    for (id, effect, risk, required) in [
        (
            "chat.slack.message.post",
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(null),
        ),
        (
            "chat.slack.message.edit",
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(["ts", "text"]),
        ),
        (
            "chat.slack.message.delete",
            EffectKind::ExternalWrite,
            RiskLevel::Medium,
            json!(["ts"]),
        ),
        (
            "chat.slack.message.permalink",
            EffectKind::ReadOnly,
            RiskLevel::Low,
            json!(["ts"]),
        ),
    ] {
        let capability = manifest
            .capabilities
            .iter()
            .find(|capability| capability.id.as_str() == id)
            .expect("message capability in manifest");
        assert_eq!(capability.effect, effect, "{id}");
        assert_eq!(capability.risk, risk, "{id}");
        assert_eq!(capability.input_schema["additionalProperties"], false);
        assert_eq!(capability.input_schema["required"], required, "{id}");
    }
}

#[test]
fn message_commands_refuse_a_bad_timestamp_missing_or_blank_text_and_piped_stdin() {
    for words in [
        &["slack", "message", "edit", "notats", "hi"][..],
        &["slack", "message", "delete", "1700000000.1"],
        &["slack", "message", "permalink", "0700000000.000100"],
        &["slack", "message", "delete", "1700000000.000100;pwd"],
    ] {
        let CommandRunOutcome::Failed { error } = run(words, false) else {
            panic!("{words:?} must be a usage error");
        };
        assert!(
            error
                .message
                .contains("TS must be a Slack timestamp like 1760000000.000100"),
            "{words:?}: {}",
            error.message
        );
    }
    assert!(matches!(
        run(&["slack", "message", "edit", TS], false),
        CommandRunOutcome::Rendered { status: 2, .. }
    ));
    for words in [
        &["slack", "message", "edit", TS, "  "][..],
        &["slack", "message", "post", ""],
    ] {
        let CommandRunOutcome::Failed { error } = run(words, false) else {
            panic!("{words:?} must be a usage error");
        };
        assert!(error.message.contains("TEXT"), "{}", error.message);
    }
    for (words, _, _) in commands() {
        assert!(
            matches!(run(&words, true), CommandRunOutcome::Failed { .. }),
            "{words:?}"
        );
    }
}

#[test]
fn message_capabilities_make_no_http_request_and_refuse_bad_input() {
    for (_, capability, input) in commands() {
        let output = Harness::<Chat>::get(component())
            .call(capability, input.clone())
            .expect("component call");
        assert_eq!(output.status, 0, "{capability}: {}", output.stderr);
        assert!(output.http_calls.is_empty(), "{capability}");
        assert!(output.http_request.is_none(), "{capability}");
        assert!(output.stdout.is_empty(), "{capability}");
        let native = Native::<Chat>::new();
        let result = native.call(capability, &input.to_string());
        assert_eq!(result.status, 0, "{capability}: {}", result.stderr);
        assert!(native.requests().is_empty(), "{capability}");
    }
    for (capability, input) in [
        ("chat.slack.message.post", json!({"text": " "})),
        (
            "chat.slack.message.post",
            json!({"text": "hi", "channel": "C1"}),
        ),
        (
            "chat.slack.message.edit",
            json!({"ts": "notats", "text": "hi"}),
        ),
        ("chat.slack.message.edit", json!({"ts": TS})),
        ("chat.slack.message.delete", json!({"ts": "1700000000.1"})),
        ("chat.slack.message.permalink", json!({})),
    ] {
        let output = Harness::<Chat>::get(component())
            .call(capability, input.clone())
            .expect("component call");
        assert_ne!(output.status, 0, "{capability} {input}");
        assert!(output.http_calls.is_empty(), "{capability} {input}");
    }
}

#[test]
fn help_lists_the_message_commands_and_limits_edit_and_delete_to_own_messages() {
    let CommandRunOutcome::Rendered { stdout, status, .. } = run(&["--help"], false) else {
        panic!("expected rendered help");
    };
    assert_eq!(status, 0);
    for line in [
        "  chat slack message post [TEXT]   ",
        "  chat slack message edit TS TEXT  ",
        "  chat slack message delete TS     ",
        "  chat slack message permalink TS  ",
        "Edit and delete work only on messages you posted in this conversation.",
    ] {
        assert!(stdout.contains(line), "{line}");
    }
    let CommandRunOutcome::Rendered { stdout, status, .. } =
        run(&["slack", "message", "--help"], false)
    else {
        panic!("expected rendered help");
    };
    assert_eq!(status, 0);
    for verb in ["post", "edit", "delete", "permalink"] {
        assert!(
            stdout
                .lines()
                .any(|line| line.trim_start().starts_with(verb)),
            "{verb}"
        );
    }
}
