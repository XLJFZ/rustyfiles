# Writing texts people understand

For everything somebody reads: settings, menus, tooltips, messages, commit titles, pull requests, issue replies, documentation,
comments and test names. The examples are English, but the same goes for the Turkish.

**If you wouldn't say it that way to a friend, rewrite it.** Read it once as someone who has never seen the code.

## The rules

- **Say what it does.** Start a description with a verb: Shows, Adds, Hides, Keeps, Asks.
- **Use everyday words.** "Hover", not "when the pointer rests on". "Space", not "room".
- **Let people and the program do things.** Icons, files and panels don't stand, wait, leave or get told.
- **One idea per sentence.** Put the main thing first, and the exception after it.
- **Use the name it already has.** Search `crates/rf-app/src/i18n_en.rs` first, so one thing doesn't get two names.
- **Leave out how it was built**, unless it changes something for the reader, such as speed, privacy or battery.
- **Cut what adds nothing**: "simply", "seamless", "powerful", "please note that", a closing line that repeats the first.

## Keep the meaning

A text that reads well and is wrong is worse than a clumsy one. When you reword something:

- Read the code or try the setting first, so you know what it really does.
- Keep every number, limit, condition and warning. "Asks it to close" is not "closes it".
- Keep key names, paths, placeholders such as `{name}` and the names of other settings exactly as they are.
- Leave a text alone when it is already clear. Different is not better.

## In the interface

| Text | How | Example |
| --- | --- | --- |
| Name of a setting | A few words, no full stop | Show details on hover |
| Its description | What it does, starting with a verb | Shows a box with an item's size and dates when you hover over it. |
| The other state | "When off, ..." | When off, the Dock's clock is one line. |
| Button or menu item | The action | Remove from sidebar |
| Error | What went wrong, then what to do | Couldn't open the folder. Check that the drive is connected. |

Skip the description when the name already says it all.

| Before | After |
| --- | --- |
| Stay small under the pointer | Stay small on hover |
| The window previews that open when the pointer rests on an app in the Dock. | Shows window previews when you hover over an app in the Dock. |
| The group leaves the sidebar. The folders in it are not deleted. | Removes the group from the sidebar. The folders in it won't be deleted. |
| Ask about existing names in the middle of the window | Ask about name conflicts in the middle of the window |

"Pointer" is still the right word when the text is about the pointer itself: "Shake the pointer to make it bigger".

## Tests

The name says what should happen, and when. Someone who sees only the name in a failed run should know what broke.

| Before | After |
| --- | --- |
| `only_an_address_is_one` | `only_full_share_addresses_count_as_addresses` |
| `a_place_in_an_archive_is_told_from_one_that_only_begins_the_same` | `a_similar_file_name_is_not_inside_the_archive` |

A message in an `assert!` says what was expected: "Black is opaque whatever the material".

Use this for tests you add or change. Don't rename the others along the way.

## Comments

Say why the code is there, with the issue number. Don't repeat what the line below already says.

## Commits, pull requests and replies

- **Title:** one change, in the words of somebody using the program. "The tab menu has Open in terminal", not "feat: add menu item".
- **Text:** what was wrong, what changed, how you tried it, what you didn't try. Short sentences, no introduction and no summary at the end.
- **Replies:** the answer first. Don't repeat the question, and don't thank or praise out of habit.

## Before you send it

1. Read each new text aloud. Rewrite the ones you stumble over.
2. Check that it still says what the code does.
3. Check that it fits where it is shown, in a narrow window too.

Rewording old texts is welcome as its own pull request. Keep it to one area, change only the wording, and list before and after.
