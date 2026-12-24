# Releasing verge

Before tagging, move the Unreleased entries in the [changelog](CHANGELOG.md) under a heading for the
new version and the day's date, and add the version's compare link to the list at its end. That
section is the release's notes.

`.github/workflows/release.yml` builds verge and verge-gui when a tag `v<version>` is pushed, the
version matching the workspace version in `Cargo.toml`. It makes one archive per platform, with a
`.sha256` file and a minisign signature made with the firmware release key; [Getting
started](docs/getting-started.md#download-verge) lists them and says how to check one.

Signing uses a `release` environment with a required reviewer. Configure it as described in
mculink-verge's
[RELEASING.md](https://github.com/Escapement-Project/mculink-verge/blob/HEAD/RELEASING.md).
