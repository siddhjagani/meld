# mise

**One command for all your Claude Desktop accounts.**

mise combines the two tools in this repository:

- **guise** (in [`guise/`](../guise)) runs each Claude Desktop account in its own window, all logged in at once.
- **meld** (the repository root) gives every account the same Claude Code chat history.

Before mise you had to run a meld command and then a guise command. Now one command does both:

```console
$ mise work        # sync your chats, then open (or focus) the "work" account
$ mise             # sync, then pick an account from a menu
```

Windows, macOS and Linux are supported.

## Install

macOS / Linux:

```bash
curl -fsSL https://raw.githubusercontent.com/siddhjagani/meld/main/mise/install.sh | bash
```

Windows (PowerShell, no administrator needed):

```powershell
irm https://raw.githubusercontent.com/siddhjagani/meld/main/mise/install.ps1 | iex
```

From source (needs Rust):

```bash
cargo install --path mise
```

## Get started

```bash
mise add work        # save an account: a fresh Claude window opens, log in once
mise add personal
mise setup           # one time: share chats between all accounts and sync them
mise work            # from now on: sync, then open
```

`mise setup --background` also turns on background syncing at every login.

On Linux, mise looks for a community `claude-desktop` build (there is no official Linux app). If yours is somewhere else, point mise at it with `mise guise config set app-path <path>`.

## Commands

| Command | What it does |
|---|---|
| `mise` | Sync chats, then pick an account to open |
| `mise <account>` | Sync chats, then open that account (same as `mise open <account>`) |
| `mise all` | Sync chats, then open every account |
| `mise setup` | One-time setup: share chats between all accounts and sync them |
| `mise add <name>` | Save a new account |
| `mise ls` | List accounts (● marks the open ones) |
| `mise rm <name>` | Forget an account. Shared chats are kept |
| `mise sync` | Sync chats now (`--dry-run` to preview) |
| `mise watch` | Keep syncing while it runs |
| `mise status` | Accounts, open windows and chat-sync state in one view |
| `mise doctor` | Check that accounts and chat sync are both healthy |
| `mise service install` | Sync chats in the background at every login |
| `mise guise …` | Run any guise command, e.g. `mise guise config` |
| `mise meld …` | Run any meld command, e.g. `mise meld restore --list` |

`--no-sync` on `open` / `all` skips the sync step.

## How it works

mise is a thin binary over two libraries in one Cargo workspace:

```
.            meld: the chat-sync library + `meld` binary (unchanged CLI)
guise/       guise: the account library + `guise` binary (unchanged CLI)
mise/        mise: one CLI that calls both
```

- Each guise account's `claude-code-sessions` folder is linked into meld's shared sessions folder, so meld syncs every account's chats.
- Before an account opens, mise runs a quick sync and stays silent when there is nothing to do.
- meld's lock file keeps a background `meld watch`, or the mise background service, from syncing at the same time.
- meld's safety rules all still apply: snapshots before writes, atomic writes, and `meld restore` to undo.

The `meld` and `guise` binaries keep working on their own, exactly as before.
