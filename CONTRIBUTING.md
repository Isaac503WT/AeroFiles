# Contributing to AeroFiles

AeroFiles is a Windows file explorer built with Rust and GPUI, based on [rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT License; original copyright retained in [LICENSE](LICENSE)).

## Where to start

- **Bugs and requests:** [open an issue](https://github.com/Isaac503WT/AeroFiles/issues/new/choose).
- **Security problems:** never in public: see [SECURITY.md](SECURITY.md).
- **Something to work on:** any open issue is fair game. If it is big, mention in the issue that you are working on it so effort is not duplicated.

## Building

You need [Rust](https://rustup.rs) (stable) and, on Windows, Visual Studio Build Tools with the "Desktop development with C++" workload and the Windows 10/11 SDK (`rc.exe`).

```powershell
cargo run --release -p rf-app --bin rustyfiles   # run it
cargo test --workspace --exclude rustdecoder     # blocking Windows test suite
```

Try your change in a copy that does not touch your own settings:

```powershell
$env:RUSTYFILES_CONFIG_DIR = "$env:TEMP\rf-test"; $env:RUSTYFILES_MULTI_INSTANCE = "1"
cargo run -p rf-app --bin rustyfiles -- C:\some\folder
```

## Pull requests

Working with an AI coding tool? Point it at [AGENTS.md](AGENTS.md) first: the same rules, written for it.

- **One change per pull request.** Small and focused PRs are easier to review and test.
- **Describe what changed and how you verified it**, with screenshots for anything visible.
- **Test in an isolated folder** (never against your personal `%APPDATA%\AeroFiles` or real files) when changing file operations, rules, cloud actions, or the updater.
- **New settings are off by default** unless the change fixes a bug, and each has its own switch in Settings.
- **Commit titles:** short and clear, under 72 characters.
- **Code comments:** explain *why*, without reformatting unrelated files.
- **Tests:** add one for logic that can break (parsing, sorting, file operations, safety checks). The blocking suite must pass.

## License

AeroFiles is MIT licensed ([LICENSE](LICENSE)), retaining attribution and copyright to the upstream `rustyfiles` project. By sending a pull request you agree that your contribution is released under the same license.
