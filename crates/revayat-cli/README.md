# revayat-cli

`revayat-cli` builds the `revayat-subtitle` executable. It parses CLI arguments,
coordinates `revayat-core` and `subsync-rs`, and reports results and errors. The
installer also lives here; it copies skills and manifests into agent directories
and records enough information to recover an interrupted install.

## Usage

Use the signed `revayat-subtitle` binary for your platform. See the workspace's
[installation instructions](../../README.md#install) and
[command reference](../../README.md#command-reference).

```text
revayat-subtitle --help
revayat-subtitle doctor
revayat-subtitle install --dry-run
```

For media work, keep FFmpeg and FFprobe on `PATH`. Rendering needs libass. The
[sync reference](../../skills/revayat-subtitle/references/audio-sync.md) explains
stream selection, diagnostics, and how to review the aligned output.

## Maintenance

New commands should keep parsing, process setup, and output here. Keep editorial
and rendering rules in `revayat-core` and alignment in `subsync-rs`. Tests under
`tests/` exercise the actual CLI, installation, and delivery paths. CI runs those
tests on Windows and Linux, on both x64 and arm64. See
[verification scope](../../docs/verification.md) for the full matrix.
