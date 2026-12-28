# Writing the update notes

People read about an update in two places: the release notes on GitHub, and the "What's new" page that opens in rustyfiles after an
update. Both are for someone who wants to know in ten seconds whether there is something for them.

## The release notes on GitHub

The order, top to bottom:

1. **One line on how to get it.** "Already have rustyfiles? It updates itself." and links to the Windows installer and the Mac image.
2. **Highlights.** Three to five changes most people will notice. Each has a heading, a picture, one to three sentences, and where to
   turn it on.
3. **New**, then **Faster**, then **Fixed**, grouped by area (Files and folders, Previews, Tabs, Dock, Add-ons...).
4. **Mac** and **Linux**, when they have changes of their own.
5. **Downloads** and **Thanks**, folded with `<details>`.

`<!-- virustotal -->` stays the last thing: the VirusTotal workflow replaces everything after that mark. An important release keeps
its `<!-- rustyfiles: important -->` line, which the updater looks for.

### The words

- **One change per line.** Two changes joined by "and" are two lines.
- **Say what the person can do now**, or what no longer goes wrong. Leave out how it was built.
- **Under about 120 characters.** What needs more room is a highlight, or belongs in the pull request.
- **Bold only the names of things to click or press**, not whole sentences: when everything is bold, nothing is.
- **Credit** the contributor at the end of the line, and link the issue: `(@name, #1234)`.
- **A number says what it was before**: "273 → 248 ms", not "faster".

Before:

> - **Pasting into an archive over a file of the same name asks** Replace, Skip or Keep both. **A mapped network drive that hasn't
>   reconnected yet is listed.** As the Windows shell, the mail, browser, This PC and calculator keys work.

After:

> #### Files and folders
> - Pasting into an archive over a file of the same name asks: Replace, Skip or Keep both.
> - A mapped network drive that hasn't reconnected yet is listed.
>
> #### Dock, desktop and shell
> - As the Windows shell, the mail, browser, This PC and calculator keys work.

### The pictures

- **Show the change itself**, cropped to it, large enough to read at the width of a GitHub page. A whole desktop shows nothing.
- **A screenshot, or a short GIF for anything that moves.** A drawing is fine for numbers; one that stands in for the interface has to
  match it and be called a drawing.
- **Nothing private in it**: file names, account names, notifications, the wallpaper.
- **Write what it shows as its alternative text**, for people who cannot see it.
- Pictures for GitHub are uploaded there, not committed.

### The template

```markdown
**Already have rustyfiles? It updates itself.** New here? Get it for [Windows](...) or [Mac](...), or see [all downloads](#downloads).

## Highlights

### What it is, in a few words

![What the picture shows](...)

One to three sentences on what you can do with it.

*Turn it on: Settings › ...*

## New

#### Files and folders
- One change (@name, #1234).

## Faster

## Fixed

## Downloads

<details>
<summary>All files, and which one to take</summary>

...

</details>

## Thanks

<details>
<summary>Everyone who helped with this version</summary>

...

</details>

<!-- virustotal -->
```

## The "What's new" page in the app

One file per version, `crates/rf-app/whats_new/<version>.toml` (`src/whats_new.rs` says how it is read). It takes the highlights, not
the list: at most eight cards, each one change in one or two sentences, with `action` where there is a setting to open. Every text is
in English and Turkish. Another language is optional: its locale code (`fr-FR = "..."`) beside `en` and `tr`, in every text of the
file or in none. Where it is missing, the page is in English.

## In a pull request

If people will notice the change, its text ends with one line for the notes, in the words above, so nobody has to work it out from
the code on release day:

> **For the update notes:** Type a pattern such as `*jpg` in the address field to search for it.

The screenshot of the pull request can then be the picture of the notes. A change nobody will notice (tests, tidying, build) says "none".
