# Revayat Subtitle in Hermes Agent

Use the signed `revayat-subtitle` and `subsync` executables on your PATH.
Hermes Agent 1.0.7 reads the root `plugin.json` and the skills under
`skills/`.

```sh
hermes plugins install KiaroSama/Revayat-Subtitle-Skill --no-enable
hermes plugins list
hermes plugins enable revayat-subtitle
```

You can also extract the verified portable plugin to a directory under
`~/.hermes/plugins/`, with `plugin.json` at that directory's root.
Review the files before enabling the plugin. In a new session, use
`skills_list` to find the two skill entries.

Use `hermes plugins update revayat-subtitle` for a repository install.
To remove it, run `hermes plugins disable revayat-subtitle` followed by
`hermes plugins remove revayat-subtitle`. For a manual install, move the
extracted directory out of the plugins folder after disabling it.
