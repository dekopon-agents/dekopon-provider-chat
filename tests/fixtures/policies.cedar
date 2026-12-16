@id("slack-history-on-slack")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.history.read", resource)
when { context has transport && context.transport == "slack.test" };

@id("slack-threads-on-slack")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.threads.read", resource)
when { context has transport && context.transport == "slack.test" };

@id("slack-roster-on-slack")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.members.read", resource)
when { context has transport && context.transport == "slack.test" };

@id("discord-history-on-discord")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.discord.history.read", resource)
when { context has transport && context.transport == "discord.test" };

@id("slack-history-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-history")
when { context.capability == "chat.slack.history.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" };

@id("slack-history-agent-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-history-agent")
when { context.capability == "chat.slack.history.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" && context has agent && context.agent == "fixture-agent" };

@id("slack-threads-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-threads")
when { context.capability == "chat.slack.threads.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" };

@id("slack-threads-agent-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-threads-agent")
when { context.capability == "chat.slack.threads.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" && context has agent && context.agent == "fixture-agent" };

@id("slack-roster-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-roster")
when { context.capability == "chat.slack.members.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" };

@id("slack-roster-agent-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/slack-roster-agent")
when { context.capability == "chat.slack.members.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "slack.test" && context has agent && context.agent == "fixture-agent" };

@id("discord-history-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/discord-history")
when { context.capability == "chat.discord.history.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "discord.test" };

@id("discord-history-agent-secret")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"secret.use",
       resource == Dekopon::Secret::"drn:secret:chat/discord-history-agent")
when { context.capability == "chat.discord.history.read" &&
       context.selection == "default" &&
       context has transport && context.transport == "discord.test" && context has agent && context.agent == "fixture-agent" };

@id("slack-canvas-locate-on-attested-thread")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.canvas.locate", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation && context.conversation.kind == "thread"
       && context.conversation has container && context.conversation.container == "tfixture"
       && context.conversation.id == "cfixture" && context.conversation has thread };

@id("slack-canvas-read-on-attested-thread")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.canvas.read", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation && context.conversation.kind == "thread"
       && context.conversation has container && context.conversation.container == "tfixture"
       && context.conversation.id == "cfixture" && context.conversation has thread };

@id("slack-canvas-read-markdown-request-only")
forbid(principal, action == Dekopon::Action::"chat.slack.canvas.read", resource)
when { context has request }
unless { context.request.method == "POST"
         && context.request.url.host == "slack.com"
         && context.request.url.path == "/api/canvases.getContent"
         && !(context.request.url has query)
         && context.request has body
         && context.request.body has canvas_id
         && context.request.body.canvas_id like "F*"
         && context.request.body == {canvas_id: context.request.body.canvas_id, content_type: "markdown"} };

@id("slack-message-post-in-attested-conversation")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.message.post", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation };

@id("slack-message-edit-in-attested-conversation")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.message.edit", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation };

@id("slack-message-delete-in-attested-conversation")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.message.delete", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation };

@id("slack-message-permalink-in-attested-conversation")
permit(principal == Dekopon::Principal::"test-user",
       action == Dekopon::Action::"chat.slack.message.permalink", resource)
when { context.agent == "fixture-agent"
       && context has transport && context.transport == "slack.test"
       && context has conversation };
