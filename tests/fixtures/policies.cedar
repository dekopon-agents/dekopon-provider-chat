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
