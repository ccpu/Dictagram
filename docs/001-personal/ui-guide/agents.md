# AI agents

[Personal build](../build.md)

## Enable agent access

Allow discovery of installed agents and use of the CLI agent commands.

```yaml
who: local user
needs: Dictagram Settings open with AI agent integration off
steps:
  - click: AI agents
  - click: AI agent integration
see: connection controls appear
```

## Disable agent access

Stop agent discovery and block new tool calls.

```yaml
who: local user
needs: AI agents page open with AI agent integration on
steps:
  - click: AI agent integration
see: Off. No agent settings are read or changed.
```
