# Chat history and messages for Dekopon

Gives a [Dekopon](https://github.com/dekopon-agents/dekopon) agent `chat`, for the conversation it is in:

- On Slack it reads and searches threads in the same conversation, lists who is there, reads a
  canvas or takes in a file somebody attached, and posts, edits and deletes its own messages.
- On Discord it reads, searches and posts in the current channel or thread.
- On WhatsApp it posts.

It can't name a channel, a workspace or an address. The broker fills those in from the message that woke
the agent, so it never reads another conversation.

## In Slack or Discord

You need a gateway that already [answers in Slack](https://github.com/dekopon-agents/dekopon/blob/main/docs/deploy.md#slack)
or Discord. Posting, editing and deleting use the gateway's own login, and need nothing more. So does
taking in a file, for which that app needs `files:read` and Slack history as below. Reading needs this:

- **Slack history:** `channels:history` for public channels, `groups:history` for private ones,
  `im:history` for direct messages, `mpim:history` for group ones. The bot has to be in the conversation.
- **Slack members:** `users:read`, and `channels:read`, `groups:read`, `im:read` or `mpim:read` for the
  same four.
- **Slack canvases:** `canvases:read` beside the history. Slack gives the same answer for a canvas that is
  gone and one the bot may not see.
- **Discord history:** Check effective View Channel and Read Message History permissions after channel
  overrides. Without the latter, history looks empty. For ordinary server messages, enable Message
  Content on the Developer Portal’s Bot page and get approval if required.

After adding a Slack permission, reinstall the app.

## Install

These steps let an agent read its Slack thread and post in it. Run them where `broker.yaml` is, and put
your own names in place of `starter`, `alice`, `dekopon-gatewayd` and, for the gateway's Slack transport,
`slack`. They need Dekopon 0.134.0 or later.
For history alone, omit `chat.slack.message.post` from both the broker entry and the permit.

1. For a local file, download and check the plugin, then add it under `providers:` in `broker.yaml`.

   ```sh
   cd providers
   base=https://github.com/dekopon-agents/dekopon-provider-chat/releases/latest/download
   curl -fsSLO "$base/chat-provider.wasm"
   curl -fsSLO "$base/chat-provider.wasm.sha256"
   chmod go-w chat-provider.wasm
   shasum -a 256 -c chat-provider.wasm.sha256
   cd ..
   ```

   ```yaml
     - providers/chat-provider.wasm
   ```

   For a broker that stays up, [install](https://dekopon-agents.github.io/providers/ship/#install)
   `ghcr.io/dekopon-agents/provider-chat` by digest instead. Include all your providers in
   `providers.yaml`. In `broker.yaml`, replace the `providers:` list with
   `providerSet: {lockPath: providers.lock.yaml, storePath: store}`.

2. For either install, add this under `capabilities:` in `broker.yaml`, with its indentation,

   ```yaml
     chat:
       constraints: {timeoutMs: 10000}
       capabilities:
         chat.slack.message.post: {}
         chat.slack.history.read:
           constraints:
             http:
               allowedHosts: [slack.com]
               allowedMethods: [GET]
               maxRequests: 12
               maxRequestBytes: 1024
               maxResponseBytes: 524288
               requestTemplates:
                 - method: GET
                   path: /api/conversations.replies
                   query:
                     pinned: {channel: conversation.id, ts: conversation.thread}
                     allowed: [limit, oldest]
                 - method: GET
                   path: /api/auth.test
   ```

   and this against the left margin. Where the file has one of these keys already, add to it.

   ```yaml
   secretMapPath: secret-map.yaml
   agents:
     starter:
       credentials:
         chat: [drn:secret:chat/slack-history]
   ```

3. Put this in `secret-map.yaml`, with mode 0600 and your own `path`, in a directory that exists. It lets the broker use the bot token
   for these two calls and nothing else.

   ```yaml
   apiVersion: dekopon.dev/secret-map/v1alpha1
   mapRevision: "1"
   secrets:
     - drn: drn:secret:chat/slack-history
       destinations: [slack.com]
       source: {kind: secureFile, path: /etc/dekopon/slack-bot}
       bindings:
         - id: slack-history
           capabilities: [chat.slack.history.read]
           sink: httpBearer
           allowedHosts: [slack.com]
           allowedMethods: [GET]
           allowedPaths:
             - {match: exact, path: /api/conversations.replies}
             - {match: exact, path: /api/auth.test}
           allowQuery: true
           maxInjections: 12
   ```

4. Add this to `policies.cedar`.

   ```cedar
   @id("starter-chat")
   permit(principal == Dekopon::Principal::"alice",
          action in [Dekopon::Action::"chat.slack.history.read",
                     Dekopon::Action::"chat.slack.message.post"],
          resource == Dekopon::Provider::"chat")
   when { context has via && context.via == "dekopon-gatewayd"
        && context has agent && context.agent == "starter"
        && context has transport && context.transport == "slack" };
   ```

5. Save the bot token, which starts with `xoxb-`.

   ```sh
   dekopon-brokerd --config broker.yaml secret set drn:secret:chat/slack-history
   ```

   For a local file, run

   ```sh
   dekopon-brokerd check --materialized broker.yaml
   ```

   For a digest install, use a private check directory separate from the live store.

   ```sh
   dekopon-brokerd check --materialized --provider-set providers.yaml --store check-store broker.yaml
   ```

   After the check passes, restart the broker and the gateway, and in a Slack thread ask the agent
   what was said before it came.

## The rest

The other commands are in the test setup: [broker.yaml](tests/fixtures/broker.yaml),
[secret-map.yaml](tests/fixtures/secret-map.yaml) and [policies.cedar](tests/fixtures/policies.cedar). Copy an entry whole:
its `pinned` lines are what keep the agent in its own conversation. Change its test names to yours. `chat.slack.asset.import`,
`chat.slack.threads.import`, `chat.discord.message.post` and `chat.whatsapp.message.post` aren't there.
They need only a line like `chat.slack.message.post: {}` and a permit.

- Each capability that makes HTTP requests needs its own binding. List the logins under
  `chat: {default: [...]}` as the test setup does. In a plain list only the first is used unasked, and
  `chat` never asks.
- In a direct message, each message that isn't a reply starts a thread. `chat slack get last 1` reads
  the latest message in the current thread. Searching the conversation needs `chat.slack.threads.read`.
- `chat.slack.members.read` needs `maxHttpRequests: 34` under `hostLimits`, because the broker stops at 32,
  and the agent's own bot token, because it tells the agent which of the people it is.
- Reading a canvas takes both `chat.slack.canvas` entries. Keep the `forbid` that goes with them.

## What it leaves open

- What people wrote in the chat goes to the agent, and can steer it.
- A search can miss older messages and replies. Slack shares 12 requests across threads and replies.
  Discord search checks up to 100 messages in two requests, just in the thread when in one.
  Neither searches long-term memory.
- `chat.slack.threads.read` reaches every thread of the conversation, however old, for anybody you permit.

## Licence

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), as you choose.

Report a security hole [privately, in the main repository](https://github.com/dekopon-agents/dekopon/security/advisories/new),
not in a public issue.
