# Revayat Subtitle in Pi

Pi reads the `pi.skills` field from the package's `package.json`. Put the
matching signed `revayat-subtitle` and `subsync` executables on your PATH.

```sh
pi install --local "/path/to/Revayat-Subtitle-Skill"
pi list
```

Run these commands from the project that will use the skills. Point to the
directory containing `package.json`. In a fresh session, check that
`/skill:revayat-subtitle` and `/skill:revayat-subtitle-sync` each appear once.
Use `pi remove --local` with the same package path to remove the registration.
