# Grant one history read

Start with [broker.yaml](broker.yaml), [secret-map.yaml](secret-map.yaml) and [policies.cedar](policies.cedar). The full fixture permits Slack writes. Choose one service below, [verify it offline](#verify-offline) and replace the [test identities and paths](#operator-values) before use. Platform access needs operator approval.

## Slack thread

For `chat slack get last 1` in a public channel thread, [install the app](https://docs.slack.dev/authentication/installing-with-oauth/) in the selected workspace with [`channels:history`](https://docs.slack.dev/reference/scopes/channels.history/) and invite the bot to the channel. Reinstall after adding scopes. For a different [conversation type](https://docs.slack.dev/reference/methods/conversations.replies/), choose the matching history scope instead (`groups:history` for private channels, `im:history` for DMs, `mpim:history` for group DMs). The bot must participate in the conversation.

1. In `broker.yaml`, keep only `chat.slack.history.read` under `capabilities.chat.capabilities` with all its constraints. The gateway must attest a thread. The broker pins `channel` to `conversation.id` and `ts` to `conversation.thread` on GET `/api/conversations.replies`. Allow `limit` and `oldest` for paging. Keep the query-free GET `/api/auth.test` for identifying the bot. A missing thread slot fails before HTTP.
2. Keep only `drn:secret:chat/slack-history-agent` in `agents.fixture-agent.credentials.chat.default` and the matching entry in `secret-map.yaml`. Drop `pick`. Bind that installation’s bot token to `slack.com` with `httpBearer`. The broker adds the Bearer authorization header on the two exact paths. Keep both `maxRequests` and `maxInjections` at 12.
3. In `policies.cedar`, keep only `slack-history-on-slack` and `slack-history-agent-secret`. Use the same Slack transport name in both (`slack.test` offline).

## Discord text channel

For `chat discord get last 1`, install the bot in the server and check its effective [View Channel and Read Message History permissions](https://docs.discord.com/developers/resources/message#get-channel-messages) in the selected text channel, including channel overrides. For ordinary members’ message text, embeds and attachments, enable the privileged [Message Content intent](https://docs.discord.com/developers/events/gateway#message-content-intent) (`MESSAGE_CONTENT`) on the Developer Portal’s Bot page and obtain approval where required. It affects HTTP responses even outside Gateway events. Without it, messages can arrive with empty fields.

1. In `broker.yaml`, keep only `chat.discord.history.read` under `capabilities.chat.capabilities` with all its constraints. The broker fills `{conversation.apiChannel}` in GET `/api/v10/channels/{conversation.apiChannel}/messages` from the attested channel or thread. The template permits only `limit` and `before` in the query.
2. Keep only `drn:secret:chat/discord-history-agent` in `agents.fixture-agent.credentials.chat.default` and the matching entry in `secret-map.yaml`. Drop `pick`. Bind the bot token to `discord.com` with `httpBot`. The broker adds the Bot authorization header. Keep the `/api/v10/channels` segment prefix and set both `maxRequests` and `maxInjections` to 2.
3. In `policies.cedar`, keep only `discord-history-on-discord` and `discord-history-agent-secret`. Use the same Discord transport name in both (`discord.test` offline).

## Operator values

- Point `providers`, `secretMapPath` and `policiesPath` at the installed component and private configuration files. Replace `SOCKET_PATH` with the broker socket and `TEST_UID` with the gateway service UID, distinct from the broker’s. Replace both `test-gateway` references with its service principal.
- Map the authenticated sender’s subject to your principal in place of `test-user`. Keep only the selected service in `subjects` and `attestor.namespaces`. Substitute your workspace and user IDs for `tfixture` and `ufixture` on Slack, or your Discord user ID for `123456789012345678`. Replace `fixture-agent`, the principal and the transport consistently in broker configuration and Cedar. The history permit checks principal and transport. The request template confines each call to the current conversation. The command takes no channel, URL or token.
- Replace the `FIXTURE_DIR` path with a private `secureFile` owned by the broker. The operator supplies the raw token there. Never put it in YAML, Cedar or a command. Keep the secret DRN consistent across the three files.

Each command leaves credential selection to the broker. The `-agent-secret` rule names the agent, which brokerd requires for the configured credential list. It permits `secret.use` with selection `default`. Brokerd already permits default selection, so the history permit is what rejects the wrong transport.

Leave out sibling-thread reads, member lookup, both canvas grants and file imports. History returns attachment metadata only. Message commands propose separate gateway actions. Each needs its own Cedar permit and a broker entry with only `timeoutMs`. The gateway handles delivery, so the provider needs no HTTP credential for a post.

## Verify offline

From the checkout, use the [build prerequisites](../../AGENTS.md#build-and-verify) and put `dekopon-brokerd` 0.133.0 on `PATH` or set `DEKOPON_BROKERD` to its executable.

```sh
../provider-workflows/build.sh
python3 tests/verify_broker.py
cargo test --locked -p dekopon-chat-provider --test authority --test template --lib
```

[verify_broker.py](../verify_broker.py) copies the fixture and component into a private temporary directory and creates synthetic token files. It substitutes that directory for `FIXTURE_DIR`, its socket for `SOCKET_PATH` and the test runner’s UID for `TEST_UID`. Look for `check=0, boot=0` for each history selection and the full fixture. Both destination mismatches must fail check and boot. The script stops its brokers and removes the copies. No platform access is needed.

[Policy tests](../authority.rs) allow each read on its own transport, reject the wrong transport and deny both post actions. A broker refusal sends no request. A successful empty read emits `{"messages":[],"truncated":false}`. Discord can return HTTP 200 and no messages when Read Message History is missing, so verify that permission separately.
