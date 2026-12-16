# Security policy

## Reporting a vulnerability

Please report security issues privately through GitHub's
[private vulnerability reporting](https://github.com/blockpattern/ember/security/advisories/new)
rather than a public issue. You will get an acknowledgement within a few days.

## Scope and design

- Ember listens on `127.0.0.1:47821` only. It rejects non-loopback `Host` headers and sends no CORS headers, so web pages cannot read or drive it. Any process running as you on the same machine can post a state; that is intentional and gives it no access to anything else.
- The only file Ember modifies outside its own data folder is `~/.claude/settings.json`, to add or remove its hook entries (a `.bak` copy is kept).
- On macOS, Ember asks for Accessibility access to read the Claude Desktop window's controls and labels. It does not read, log or store message text.
- Ember makes no network requests.

Reports about any of the above, or about ways the hook installer could damage a user's settings, are especially welcome.
