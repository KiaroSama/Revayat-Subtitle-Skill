# Revayat Subtitle in OpenCode

Put the matching signed `revayat-subtitle` and `subsync` executables on
your PATH. Add FFmpeg for video and render checks. Work from a copy of
your subtitle.

Open the verified package as a project in OpenCode 2.5 or later. Review
`integrations/opencode/index.ts` before trusting it. The included
`.opencode/opencode.json` points to the package root. To load it from
a different project, add the package's absolute path to that project's
`plugins` array and keep the existing entries.

For OpenCode 1.19, add the absolute file URL of
`integrations/opencode/v1.ts` to the singular `plugin` array instead.
Encode spaces as `%20`.

Start a fresh session and check that `revayat-subtitle` and
`revayat-subtitle-sync` each appear once. Use `opencode api GET /api/skill`
on an active 2.5 server or `opencode debug skill` on 1.19. Confirm each
skill path points into this package. To remove it, delete the one entry
you added or close the package project.
