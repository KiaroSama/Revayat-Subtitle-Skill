# Revayat Subtitle in OpenCode

Open the checkout at its root in OpenCode 2.6 to load `./skills` directly.
For an installation in another project, run the signed CLI from the matching checkout. Replace the project path
with an existing directory and check the destinations first.

```text
revayat-subtitle install --agent opencode --scope project --path "/path/to/project" --source . --dry-run
revayat-subtitle install --agent opencode --scope project --path "/path/to/project" --source .
```

For a user install, use `--scope user` and omit `--path`. The Rust installer
places both skills in the native OpenCode skills directory. Keep
`revayat-subtitle` on PATH and install FFmpeg for video input.

When upgrading from 3.6, remove only the Revayat package entry or
`integrations/opencode/v1.ts` URL from your plugin list. Restart OpenCode
and check that `revayat-subtitle` and `revayat-subtitle-sync` each appear
once. Verify each path ends in `<skill-id>/SKILL.md` under the selected root,
either `./skills/`, `./.opencode/skills/` or `~/.config/opencode/skills/`.
On OpenCode 2.6 use `opencode api GET /api/skill` with an active server.
If the first response is empty, repeat the request on the same live server after startup. Older 2.5 installations may also expose this endpoint.
On 1.19 use `opencode debug skill`. To remove an unchanged installation,
repeat the install command with `--uninstall`.
