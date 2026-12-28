# Contributing to rustyfiles

Thanks for wanting to help! rustyfiles has had pull requests from more than thirty people in its
first month; here is what makes yours easy to take.

Everyone who takes part, here, on Discord and in the add-ons' repositories, follows our
[code of conduct](https://github.com/gelenmedya/.github/blob/main/CODE_OF_CONDUCT.md).

## Where to start

- **Bugs and requests:** [open an issue](https://github.com/gelenmedya/rustyfiles/issues/new/choose).
  Ideas and questions go to [Discussions](https://github.com/gelenmedya/rustyfiles/discussions).
- **Security problems:** never in public: see [SECURITY.md](SECURITY.md).
- **An add-on or an add-on's update:** [docs/addons.md](docs/addons.md) has the rules for the list, the package, the look it has to follow (`look.json`) and the pull request.
- **Something to work on:** any open issue is fair game. If it is big, say in the issue that you
  are on it, so two people don't build the same thing.

## Building

You need [Rust](https://rustup.rs) (stable) and, on Windows, the Visual Studio Build Tools with the
"Desktop development with C++" workload.

```
cargo run --release -p rf-app --bin rustyfiles   # run it
cargo test -p rf-app -p rf-win -p rf-core        # the main test suites
```

If you build several worktrees or run AI agents at the same time, use the guard:

```
scripts\cargo-guard.cmd test -p rf-app -p rf-win -p rf-core   # Windows
scripts/cargo-guard.sh test -p rf-app -p rf-win -p rf-core     # Linux and macOS
```

It runs one cargo build at a time, at most 4 compiler jobs, without incremental cache or
dev/test debug info, at a lower priority, so parallel builds share the machine and disk instead
of competing for them. With a shared Cargo `build.build-dir`, use `cargo clean -p <crate>`, not
plain `cargo clean`, which empties the cache of every project using it.

Try your change in a copy that does not touch your own settings:

```
$env:RUSTYFILES_CONFIG_DIR = "$env:TEMP\rf-test"; $env:RUSTYFILES_MULTI_INSTANCE = "1"
cargo run -p rf-app --bin rustyfiles -- C:\some\folder
```

The macOS app (`macos/`, `crates/rf-mac`) is built on a Mac only; it is not part of the Windows
workspace.

## Pull requests

Working with an AI coding tool? Point it at [AGENTS.md](AGENTS.md) first: the same rules, written for it.

- **One change per pull request.** Small and focused PRs are reviewed and merged fastest; a PR that
  does three things usually waits for the slowest of them.
- **Say what was wrong and how you tried the fix**, with a picture for anything visible.
- **Please try it yourself before you send it**, as far as you can: run the build, do what the issue
  describes, and show us the result (a screenshot, or a short GIF for anything that moves). A change
  we have seen working is reviewed and merged much sooner. If you could not try it (no Windows 10 at
  hand, no second monitor), just say so.
- **New settings are off by default** unless the change fixes something, and each has a switch of its
  own in Settings.
- **Commit titles:** short and plain English, under 72 characters.
- **Code comments** explain *why*, in plain English, the way the code around them does. The project
  does not run `rustfmt` on the whole tree: please don't reformat files you didn't change.
- **Tests:** add one for logic that can break (parsing, sorting, file operations). The suites must
  pass.

Once a pull request of yours is merged here or in one of the companion projects ([rarchive](https://github.com/gelenmedya/rarchive),
[hyperdownload](https://github.com/gelenmedya/hyperdownload), [hypertask](https://github.com/gelenmedya/hypertask),
[inalterm](https://github.com/gelenmedya/inalterm), [hypersnip](https://github.com/gelenmedya/hypersnip),
[rustyeq](https://github.com/gelenmedya/rustyeq)), you can take the Contributor role on our
[Discord](https://discord.gg/rustyfiles): connect GitHub to your Discord account, then server name ›
Linked Roles › Contributor.

## Texts in the interface

The interface is written in Turkish and shown in 49 languages. A new text goes through
`t!("...")` with its Turkish wording, plus its English in `crates/rf-app/src/i18n_en.rs`; if you
don't know Turkish, write the English and say so in the PR: the maintainer words the Turkish and
runs the translations for the other languages (`scripts/i18n_*.py`).

## License

rustyfiles is MIT licensed. By sending a pull request you agree that your contribution is released
under the same license.
