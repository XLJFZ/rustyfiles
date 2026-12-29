# Contributing to rustyfiles

Start with the smallest change someone can try. A bug report with a folder layout, the steps and what you expected is useful even if you never write code.

- [Report a bug or request a feature](https://github.com/gelenmedya/rustyfiles/issues/new/choose). For questions and early ideas use [Discussions](https://github.com/gelenmedya/rustyfiles/discussions).
- Report security problems [privately](SECURITY.md).
- To list or update a separate program, follow the [add-on guide](docs/addons.md). For a palette or icon pack, see [theme folders](docs/themes.md).

Everyone here, on Discord and in the add-on repositories follows the [code of conduct](https://github.com/gelenmedya/.github/blob/main/CODE_OF_CONDUCT.md). Coding tools follow the stricter [AGENTS.md](AGENTS.md).

## Before writing code

1. Start from today's `main` of `gelenmedya/rustyfiles`. A fork can be behind. Read the issue through its last comment and search open and merged pull requests. Say when you take on a large issue.
2. Reproduce the problem or measure it. Find out why it happens. Keep the steps and a small example for the reviewer.
3. Keep one change per pull request. Ask in the issue before adding a dependency. Leave unrelated formatting, version numbers, workflows and generated files alone. Do not run `cargo fmt` across this tree.

## Build and try it

On Windows use [Rust](https://rustup.rs) stable, at least 1.100, and Visual Studio Build Tools with **Desktop development with C++**. From the repository root in PowerShell, start with a test for the part you will change.

```powershell
.\scripts\cargo-guard.cmd test -p rf-core
```

Use the guard when sharing a machine with other builds. It runs one build at a time. On Linux a first check is `scripts/cargo-guard.sh test --locked -p rf-linux`. The Mac app builds separately on a Mac.

[Start a test copy](docs/contributing/testing.md#start-a-test-copy) with fresh settings and disposable files. Repeat the original steps in a real window when you can. Leave your own settings, Explorer and Windows registrations alone.

## Choose a guide

| If you are changing… | Start here |
|---|---|
| A window, menu, icon, message or shortcut | [Design](docs/contributing/design.md) covers colour, layout, input and accessibility. |
| A setting, shell call or shared type | [Architecture](docs/contributing/architecture.md) follows a setting from storage to search and explains where work runs. |
| A parser, file operation or visible behaviour | [Testing](docs/contributing/testing.md) shows how to select tests and record what happened. |
| Startup, drawing or anything that can stay alive | [Performance and memory](docs/contributing/performance-and-memory.md) shows how to compare runs. Leak checks are required for long-lived resources. |

Keep disk, network and shell work off the interface thread. Give a new option its own switch. Leave it off by default unless it fixes a problem. Explain unusual choices in short English comments with the issue number.

## Texts in the interface

For a wording correction, give the language, page or action, current text and suggested words. Keep placeholders and shortcuts intact. A cropped picture helps when the same word appears in several places.

For new text, use Turkish in `t!("Gizli öğeleri göster")` and add the matching pair `("Gizli öğeleri göster", "Show hidden items")` in [i18n_en.rs](crates/rf-app/src/i18n_en.rs). Reuse an existing pair when it means the same thing.

**Settings needs the Turkish source before the change can pass.** Its test rejects English copied into both places except for a small set of shared names. If you need help, give the English and its context in the issue. Outside Settings, you can supply English and flag it for the maintainer in the pull request. Leave `crates/rf-app/locales/*.json` to the maintainer. The [testing guide](docs/contributing/testing.md#choose-the-smallest-test) includes the text check.

## Send the change

- Add a regression test for logic that can break. Run the affected suites. For a failure, compare with clean main. Report any existing failure and leave its test intact.
- Review the diff. Keep personal settings, notes and pictures out of it. Include `Cargo.lock` if a dependency changed.
- Write short English commit and pull request titles under 72 characters. Say what changes for the person using the app. Combine work-in-progress commits before review. The branch keeps its commits when merged.
- Link the issue. Explain the cause, the fix and how you tested it. Include the operating system, steps, relevant measurements and what you could not try. Attach a screenshot for a visible change or a short GIF for motion.
- End with [one line for the update notes](docs/release-notes.md), about 120 characters or less. Write “none” for changes people will not notice.

After a merge here or in [rarchive](https://github.com/gelenmedya/rarchive), [hyperdownload](https://github.com/gelenmedya/hyperdownload), [hypertask](https://github.com/gelenmedya/hypertask), [inalterm](https://github.com/gelenmedya/inalterm), [hypersnip](https://github.com/gelenmedya/hypersnip) or [rustyeq](https://github.com/gelenmedya/rustyeq), you can claim the Contributor role on [Discord](https://discord.gg/rustyfiles). Connect GitHub to Discord and choose the server name › Linked Roles › Contributor.

[docs/wording.md](docs/wording.md) shows how to word texts so they are easy to understand, with examples
from the app. It covers test names, commits and pull requests too.

## License

By sending a pull request you agree to release your contribution under the project's [MIT licence](LICENSE).
