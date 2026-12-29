use std::collections::VecDeque;

use serde_json::{Value, json};
use wasmtime::{
    Engine, Result, Store, StoreContextMut,
    component::{Component, Linker, Resource, ResourceType, Val},
};

use super::{COMPONENT_REQUIRED, assert_slack_trailer_projection, component_path};

struct Writer;

struct SlackScript {
    replies: VecDeque<(String, Vec<u8>)>,
    stdout: Vec<u8>,
    stderr: String,
}

#[test]
fn mounted_slack_history_projects_the_shared_trailer_fixture() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/slack-trailers.json")).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    let messages = cases
        .iter()
        .map(|case| &case["message"])
        .collect::<Vec<_>>();
    let page = json!({"ok": true, "messages": messages});
    let identity = json!({"ok": true, "user_id": fixture["bot"]});
    let script = SlackScript {
        replies: [
            (
                format!(
                    "https://slack.com/api/conversations.replies?limit={}",
                    cases.len() * 4
                ),
                serde_json::to_vec(&page).unwrap(),
            ),
            (
                "https://slack.com/api/auth.test".into(),
                serde_json::to_vec(&identity).unwrap(),
            ),
        ]
        .into(),
        stdout: Vec::new(),
        stderr: String::new(),
    };
    let (exit, data) = run_mounted(
        &component,
        script,
        "chat.slack.history.read",
        &json!({"count": cases.len()}),
    )?;
    assert_eq!(exit, Ok(()));
    assert!(data.replies.is_empty());
    let result = serde_json::from_slice(&data.stdout).unwrap();
    assert_slack_trailer_projection(&result, cases).expect("Slack trailer projection");
    Ok(())
}

#[test]
fn mounted_slack_reads_leave_out_the_bots_own_progress_card() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let reply = |uri: &str, body: Value| (uri.to_owned(), serde_json::to_vec(&body).unwrap());
    let message = |ts: &str, user: &str, text: &str, block: &str| json!({"ts":ts,"user":user,"text":text,"blocks":[{"type":block}]});
    let page = json!({"ok":true,"messages":[
        message("1760000000.000001", "U_SYNTHETIC_HUMAN", "question", "rich_text"),
        message("1760000000.000002", "U_SYNTHETIC_BOT", "4 steps \u{b7} 34s", "plan"),
        message("1760000000.000003", "U_SYNTHETIC_BOT", "answer", "rich_text"),
    ]});
    let identity = json!({"ok":true,"user_id":"U_SYNTHETIC_BOT"});
    for (capability, input, uri, list, key) in [
        (
            "chat.slack.history.read",
            json!({"count":2}),
            "https://slack.com/api/conversations.replies?limit=20",
            "messages",
            "id",
        ),
        (
            "chat.slack.threads.read",
            json!({"thread":{"ts":"1760000000.000001","count":2}}),
            "https://slack.com/api/conversations.replies?ts=1760000000.000001&limit=20",
            "messages",
            "id",
        ),
        (
            "chat.slack.threads.read",
            json!({}),
            "https://slack.com/api/conversations.history?limit=100",
            "threads",
            "ts",
        ),
    ] {
        let script = SlackScript {
            replies: [
                reply(uri, page.clone()),
                reply("https://slack.com/api/auth.test", identity.clone()),
            ]
            .into(),
            stdout: Vec::new(),
            stderr: String::new(),
        };
        let (exit, data) = run_mounted(&component, script, capability, &input)?;
        assert_eq!(exit, Ok(()), "{}", data.stderr);
        assert!(data.replies.is_empty());
        let result: Value = serde_json::from_slice(&data.stdout).unwrap();
        let mut read: Vec<_> = result[list]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry[key].as_str().unwrap())
            .collect();
        read.sort_unstable();
        assert_eq!(read, ["1760000000.000001", "1760000000.000003"]);
        assert_eq!(result["truncated"], false);
    }
    Ok(())
}

#[test]
fn mounted_slack_members_pages_to_the_end_then_profiles_only_listed_ids() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let reply = |uri: &str, body: Value| (uri.to_owned(), serde_json::to_vec(&body).unwrap());
    let script = SlackScript {
        replies: [
            reply(
                "https://slack.com/api/conversations.members?limit=200",
                json!({"ok":true,"members":["U1","W2","UD"],"response_metadata":{"next_cursor":"c=1"}}),
            ),
            reply(
                "https://slack.com/api/conversations.members?limit=200&cursor=c%3D1",
                json!({"ok":true,"members":["W2","UB","UME"],"response_metadata":{"next_cursor":""}}),
            ),
            reply(
                "https://slack.com/api/auth.test",
                json!({"ok":true,"user_id":"UME"}),
            ),
            reply(
                "https://slack.com/api/users.info?user=U1",
                json!({"ok":true,"user":{"name":"one","profile":{"display_name":"Uno","real_name":"One"}}}),
            ),
            reply(
                "https://slack.com/api/users.info?user=W2",
                json!({"ok":true,"user":{"name":"two","profile":{}}}),
            ),
            reply(
                "https://slack.com/api/users.info?user=UD",
                json!({"ok":true,"user":{"name":"gone","deleted":true,"profile":{}}}),
            ),
            reply(
                "https://slack.com/api/users.info?user=UB",
                json!({"ok":true,"user":{"name":"bot","is_bot":true,"profile":{}}}),
            ),
            reply(
                "https://slack.com/api/users.info?user=UME",
                json!({"ok":true,"user":{"name":"helper","is_bot":true,"profile":{}}}),
            ),
        ]
        .into(),
        stdout: Vec::new(),
        stderr: String::new(),
    };
    let (exit, data) = run_mounted(&component, script, "chat.slack.members.read", &json!({}))?;
    assert_eq!(exit, Ok(()));
    assert!(data.replies.is_empty());
    let roster: Value = serde_json::from_slice(&data.stdout).unwrap();
    assert_eq!(
        roster,
        json!({"members":[
            {"id":"UME","you":true,"name":"helper","realName":null,"displayName":null},
            {"id":"U1","name":"one","realName":"One","displayName":"Uno"},
            {"id":"W2","name":"two","realName":null,"displayName":null},
        ]})
    );
    Ok(())
}

#[test]
fn mounted_slack_members_without_an_own_id_lists_the_people_and_says_why() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let reply = |uri: &str, body: Value| (uri.to_owned(), serde_json::to_vec(&body).unwrap());
    let script = SlackScript {
        replies: [
            reply(
                "https://slack.com/api/conversations.members?limit=200",
                json!({"ok":true,"members":["U1"]}),
            ),
            reply(
                "https://slack.com/api/auth.test",
                json!({"ok":false,"error":"ratelimited","secret":"x"}),
            ),
            reply(
                "https://slack.com/api/users.info?user=U1",
                json!({"ok":true,"user":{"name":"one","profile":{}}}),
            ),
        ]
        .into(),
        stdout: Vec::new(),
        stderr: String::new(),
    };
    let (exit, data) = run_mounted(&component, script, "chat.slack.members.read", &json!({}))?;
    assert_eq!(exit, Ok(()));
    assert!(data.replies.is_empty());
    let roster: Value = serde_json::from_slice(&data.stdout).unwrap();
    assert_eq!(
        roster,
        json!({"youUnavailable":"throttled: Slack rate limited the member list; try again later","members":[
            {"id":"U1","name":"one","realName":null,"displayName":null},
        ]})
    );
    Ok(())
}

#[test]
fn mounted_slack_members_with_a_continuing_cursor_fails_at_least_with_empty_stdout() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let members = (0..32).map(|n| format!("U{n}")).collect::<Vec<_>>();
    let script = SlackScript {
        replies: [(
            "https://slack.com/api/conversations.members?limit=200".to_owned(),
            serde_json::to_vec(&json!({"ok":true,"members":members,
                "response_metadata":{"next_cursor":"more"}}))
            .unwrap(),
        )]
        .into(),
        stdout: Vec::new(),
        stderr: String::new(),
    };
    let (exit, data) = run_mounted(&component, script, "chat.slack.members.read", &json!({}))?;
    assert_ne!(exit, Ok(()));
    assert!(data.stdout.is_empty());
    assert!(
        data.stderr.contains("at least 32 members"),
        "{}",
        data.stderr
    );
    assert!(data.replies.is_empty());
    Ok(())
}

#[test]
fn mounted_slack_members_missing_scope_fails_with_empty_stdout() -> Result<()> {
    let component = component_path().expect(COMPONENT_REQUIRED);
    let script = SlackScript {
        replies: [(
            "https://slack.com/api/conversations.members?limit=200".to_owned(),
            serde_json::to_vec(&json!({"ok":false,"error":"missing_scope","secret":"x"})).unwrap(),
        )]
        .into(),
        stdout: Vec::new(),
        stderr: String::new(),
    };
    let (exit, data) = run_mounted(&component, script, "chat.slack.members.read", &json!({}))?;
    assert_eq!(exit, Err(1));
    assert!(data.stdout.is_empty());
    assert_eq!(
        data.stderr,
        "Slack denied the member list (missing_scope)\n"
    );
    Ok(())
}

fn run_mounted(
    component: &std::path::Path,
    script: SlackScript,
    capability: &str,
    input: &Value,
) -> Result<(std::result::Result<(), u8>, SlackScript)> {
    let engine = Engine::default();
    let artifact = Component::from_file(&engine, component)?;
    let mut linker = Linker::<SlackScript>::new(&engine);
    let mut http = linker.instance("dekopon:http/client@1.1.0")?;
    http.func_new("send", |mut store, _, args, result| {
        let [Val::Record(request)] = args else {
            return Err(wasmtime::Error::msg("expected a single HTTP request"));
        };
        let fields = request
            .iter()
            .map(|(key, value)| (key.as_str(), value))
            .collect::<std::collections::BTreeMap<_, _>>();
        let (uri, body) = store
            .data_mut()
            .replies
            .pop_front()
            .ok_or_else(|| wasmtime::Error::msg("unexpected HTTP call"))?;
        assert!(matches!(fields["method"], Val::String(method) if method == "GET"));
        assert!(matches!(fields["uri"], Val::String(target) if target == &uri));
        assert!(matches!(fields["headers"], Val::List(headers) if headers.is_empty()));
        assert!(matches!(fields["body"], Val::List(body) if body.is_empty()));
        let response = Val::Record(vec![
            ("status".into(), Val::U16(200)),
            ("headers".into(), Val::List(Vec::new())),
            (
                "body".into(),
                Val::List(body.into_iter().map(Val::U8).collect()),
            ),
        ]);
        result[0] = Val::Result(Ok(Some(Box::new(response))));
        Ok(())
    })?;
    linker
        .instance("dekopon:settings/config@0.1.0")?
        .func_new("get", |_, _, _, result| {
            result[0] = Val::Option(None);
            Ok(())
        })?;
    let mut streams = linker.instance("dekopon:stdio/streams@0.1.0")?;
    streams.resource("writer", ResourceType::host::<Writer>(), |_, _| Ok(()))?;
    streams.func_wrap("stdout", |_, (): ()| Ok((Resource::<Writer>::new_own(1),)))?;
    streams.func_wrap(
        "[method]writer.write",
        |mut store: StoreContextMut<'_, SlackScript>, (_, bytes): (Resource<Writer>, Vec<u8>)| {
            let stdout = &mut store.data_mut().stdout;
            if stdout.len() + bytes.len() > 64 * 1024 {
                return Ok((Err(WriteError::Closed),));
            }
            stdout.extend(bytes);
            Ok((Ok(()),))
        },
    )?;
    streams.func_wrap(
        "write-stderr",
        |mut store: StoreContextMut<'_, SlackScript>, (text,): (String,)| {
            store.data_mut().stderr.push_str(&text);
            Ok(())
        },
    )?;
    linker.define_unknown_imports_as_traps(&artifact)?;

    let mut store = Store::new(&engine, script);
    let instance = linker.instantiate(&mut store, &artifact)?;
    let invoke = instance
        .get_typed_func::<(&str, &str), (std::result::Result<(), u8>,)>(&mut store, "invoke")?;
    let (exit,) = invoke.call(&mut store, (capability, &input.to_string()))?;
    Ok((exit, store.into_data()))
}

#[derive(Clone, Copy, wasmtime::component::ComponentType, wasmtime::component::Lower)]
#[component(enum)]
#[repr(u8)]
enum WriteError {
    #[component(name = "closed")]
    Closed,
}
