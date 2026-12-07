//! mise — one command for all your Claude Desktop accounts.
//!
//! Combines two tools that live in this repo:
//! - **guise** (`packages/guise`): each account in its own Claude window, all
//!   logged in at once.
//! - **meld** (`packages/meld`): one shared Claude Code chat history across
//!   every account.
//!
//! `mise` wires them together: `mise setup` connects guise's accounts to
//! meld's shared chat folder once, and every `mise <account>` syncs chats
//! before opening the window, so the account you open is already up to date.

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use guise::account;
use guise::app::{self, AppControl};
use guise::config::ToolConfig;
use guise::paths::Paths;
use meld::cli::{Cli as MeldCli, Command as MeldCommand, ServiceAction};
use meld::config::Config as MeldConfig;
use meld::errors::MeldError;
use std::io::{BufRead, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "mise",
    version,
    about = "All your Claude Desktop accounts, open side by side, sharing one chat history.",
    long_about = "mise = guise (every account in its own window, all logged in) + meld (one shared \
Claude Code chat history).\n\nFirst time: `mise setup`. Then `mise <account>` syncs your chats \
and opens that account. Run `mise` alone for a menu."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// One-time setup: share chats between all your accounts and sync them.
    Setup {
        /// Also keep chats in sync in the background, now and at every login.
        #[arg(long)]
        background: bool,
        /// Don't ask for confirmation.
        #[arg(long, short)]
        yes: bool,
    },
    /// Sync chats, then open an account (bare `mise <name>` does the same).
    Open {
        name: String,
        /// Open without syncing chats first.
        #[arg(long)]
        no_sync: bool,
    },
    /// Sync chats, then open every account's window.
    All {
        #[arg(long)]
        no_sync: bool,
    },
    /// Save a new account: opens a fresh Claude window to log into.
    Add {
        name: String,
        /// Email to show in the listing (optional label).
        #[arg(long)]
        email: Option<String>,
    },
    /// List your accounts (● marks the ones open now).
    Ls,
    /// Forget an account: closes its window and deletes its profile.
    /// Shared chats are kept.
    Rm { name: String },
    /// Copy chats so every account has the same history.
    Sync {
        /// Show what would change without changing anything.
        #[arg(long)]
        dry_run: bool,
    },
    /// Keep syncing chats while this runs (Ctrl-C to stop).
    Watch,
    /// Accounts, open windows and chat-sync state in one view.
    Status,
    /// Check that both halves (accounts and chat sync) are healthy.
    Doctor,
    /// Background chat sync at every login (install / uninstall / status).
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
    /// Run any guise command directly, e.g. `mise guise config`.
    #[command(disable_help_flag = true)]
    Guise {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run any meld command directly, e.g. `mise meld restore --list`.
    #[command(disable_help_flag = true)]
    Meld {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

/// Words that are mise subcommands; anything else in first position is an
/// account name (`mise work` == `mise open work`), like guise.
const SUBCOMMANDS: [&str; 15] = [
    "setup", "open", "all", "add", "ls", "rm", "sync", "watch", "status", "doctor", "service",
    "guise", "meld", "help", "-h",
];

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    if let Err(e) = dispatch(argv) {
        eprintln!("mise: {e:#}");
        std::process::exit(1);
    }
}

fn dispatch(argv: Vec<String>) -> Result<()> {
    let rest = &argv[1..];
    if rest.is_empty() {
        // Bare `mise`: bring chats up to date, then show guise's account menu.
        sync_quietly();
        return guise_run(&[]);
    }
    run(Cli::parse_from(with_open_shorthand(argv)).command)
}

/// `mise work` is shorthand for `mise open work`: a first word that isn't a
/// subcommand or a flag is an account name.
fn with_open_shorthand(argv: Vec<String>) -> Vec<String> {
    match argv.get(1) {
        Some(first) if !first.starts_with('-') && !SUBCOMMANDS.contains(&first.as_str()) => {
            let mut out = vec![argv[0].clone(), "open".to_string()];
            out.extend(argv[1..].iter().cloned());
            out
        }
        _ => argv,
    }
}

fn run(command: Commands) -> Result<()> {
    match command {
        Commands::Setup { background, yes } => setup(background, yes),
        Commands::Open { name, no_sync } => {
            if !no_sync {
                sync_quietly();
            }
            guise_run(&["open", &name])
        }
        Commands::All { no_sync } => {
            if !no_sync {
                sync_quietly();
            }
            guise_run(&["all"])
        }
        Commands::Add { name, email } => {
            let mut args = vec!["add".to_string(), name];
            if let Some(e) = email {
                args.push("--email".into());
                args.push(e);
            }
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            guise_run(&refs)?;
            if !sharing_enabled() {
                println!("  Tip: run `mise setup` so this account shares chats with the others.");
            }
            Ok(())
        }
        Commands::Ls => guise_run(&["ls"]),
        Commands::Rm { name } => guise_run(&["rm", &name]),
        Commands::Sync { dry_run } => meld_run(MeldCommand::Sync {
            dry_run,
            no_backup: false,
            restart_claude: false,
        }),
        Commands::Watch => meld_run(MeldCommand::Watch {
            dry_run: false,
            no_backup: false,
        }),
        Commands::Status => status(),
        Commands::Doctor => doctor(),
        Commands::Service { action } => meld_run(MeldCommand::Service { action }),
        Commands::Guise { args } => {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            guise_run(&refs)
        }
        Commands::Meld { args } => {
            let mut full = vec!["meld".to_string()];
            full.extend(args);
            meld::commands::main_with(MeldCli::parse_from(full))
        }
    }
}

// ---------------------------------------------------------------------------
// Running the two tools in-process
// ---------------------------------------------------------------------------

/// Run a guise command exactly as `guise <args>` would.
fn guise_run(args: &[&str]) -> Result<()> {
    let mut argv = vec!["guise".to_string()];
    argv.extend(args.iter().map(|s| s.to_string()));
    guise::cli::dispatch(argv)
}

/// Run a meld command exactly as `meld <command>` would.
fn meld_run(command: MeldCommand) -> Result<()> {
    meld::commands::main_with(MeldCli {
        verbose: false,
        json: false,
        command,
    })
}

/// guise's paths, honouring its `app-path` setting (as `guise` itself does).
fn guise_paths() -> Result<Paths> {
    let mut paths = Paths::resolve()?;
    if let Ok(cfg) = ToolConfig::load(&paths) {
        if let Some(ap) = cfg.app_path {
            paths.app = PathBuf::from(ap);
        }
    }
    Ok(paths)
}

fn sharing_enabled() -> bool {
    guise_paths()
        .and_then(|p| ToolConfig::load(&p))
        .map(|c| c.sharing())
        .unwrap_or(false)
}

fn is_locked(e: &anyhow::Error) -> bool {
    matches!(e.downcast_ref::<MeldError>(), Some(MeldError::Locked(_)))
}

/// Sync chats before opening a window. Never blocks the open: if there is
/// nothing to do it stays silent; if background sync is running (it holds
/// meld's lock) chats are already being kept in sync; any other problem is a
/// one-line note.
fn sync_quietly() {
    if let Err(e) = try_sync_quietly() {
        if !is_locked(&e) {
            eprintln!("note: chats weren't synced ({e:#}); opening anyway. `mise doctor` can help.");
        }
    }
}

fn try_sync_quietly() -> Result<()> {
    let cfg = MeldConfig::load()?;
    if !cfg.sessions_root.exists() {
        // No Claude Code chats on this machine yet: nothing to sync.
        return Ok(());
    }
    let _lock = meld::lock::Lock::acquire(&cfg)?;
    let m = meld::commands::do_scan(&cfg)?;
    if meld::diff::compute(&m, cfg.policy()).is_empty() && m.skipped_recent == 0 {
        return Ok(());
    }
    println!("Syncing chats across your accounts...");
    meld::commands::sync_once(&cfg, false, false)
}

// ---------------------------------------------------------------------------
// setup / status / doctor
// ---------------------------------------------------------------------------

fn setup(background: bool, yes: bool) -> Result<()> {
    println!("mise setup: connecting your accounts to one shared chat history.\n");

    // 1. Pin meld's chat folder so it can't drift to another one later.
    if !meld::config::config_path().exists() {
        MeldConfig::init()?;
    }
    let mcfg = MeldConfig::load()?;
    let shared = mcfg.sessions_root.clone();
    println!("  Shared chat folder: {}", shared.display());

    if cfg!(windows) && !yes {
        println!(
            "\n  Heads-up (Windows): sharing chats between separate account windows is new on\n  \
             Windows. Your chats are safe: nothing is deleted, existing chats are moved into the\n  \
             shared folder (never overwritten), and every sync is backed up (`mise meld restore`)."
        );
        if !confirm("  Continue?")? {
            println!("Cancelled. Nothing was changed.");
            return Ok(());
        }
    }
    std::fs::create_dir_all(&shared)?;

    // 2. Turn on guise's chat sharing, pointed at exactly that folder.
    let paths = guise_paths()?;
    let mut gcfg = ToolConfig::load(&paths)?;
    gcfg.share_code_sessions = Some(true);
    gcfg.code_sessions_root = Some(shared.display().to_string());
    gcfg.save(&paths)?;
    println!("  ✓ Chat sharing turned on for every account");

    // 3. Link every saved account whose window is closed. Open ones are linked
    //    automatically the next time `mise <name>` opens them.
    let accounts = account::list_accounts(&paths)?;
    let ctrl = app::control();
    let mut waiting = Vec::new();
    for a in &accounts {
        if account::is_code_sessions_linked(a, &shared) {
            println!("  ✓ {} already shares chats", a.meta.name);
            continue;
        }
        if ctrl.is_instance_running(&a.data_dir()).unwrap_or(true) {
            waiting.push(a.meta.name.clone());
            continue;
        }
        match account::link_code_sessions(a, &shared) {
            Ok(()) => {
                let _ = account::ensure_meld_account_folder(a, &shared);
                println!("  ✓ {} now shares chats", a.meta.name);
            }
            Err(e) => println!("  ! {}: couldn't share chats yet ({e:#})", a.meta.name),
        }
    }
    if accounts.is_empty() {
        println!("  (No accounts saved yet: add one with `mise add <name>`.)");
    }
    if !waiting.is_empty() {
        println!(
            "  • Open right now, linked next time you open them with mise: {}",
            waiting.join(", ")
        );
    }

    // 4. First sync, so every account starts with the full history.
    println!();
    match sync_now(&mcfg) {
        Ok(()) => {}
        Err(e) if is_locked(&e) => println!("Background sync is already running and keeps chats in sync."),
        Err(e) => println!("! First sync didn't run: {e:#}\n  Run `mise doctor` to see why."),
    }

    // 5. Optional: background sync.
    if background {
        println!();
        meld_run(MeldCommand::Service {
            action: ServiceAction::Install,
        })?;
    }

    println!("\nAll set. From now on:");
    println!("  mise <name>      sync chats and open that account");
    println!("  mise             pick an account from a menu");
    println!("  mise add <name>  add another account");
    if !background {
        println!("  mise service install   keep chats in sync in the background");
    }
    Ok(())
}

fn sync_now(cfg: &MeldConfig) -> Result<()> {
    if !cfg.sessions_root.exists() {
        println!("No Claude Code chats yet. They will sync once you start one.");
        return Ok(());
    }
    let _lock = meld::lock::Lock::acquire(cfg)?;
    println!("Syncing chats across your accounts...");
    meld::commands::sync_once(cfg, false, false)
}

fn confirm(prompt: &str) -> Result<bool> {
    print!("{prompt} [y/N] ");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

fn status() -> Result<()> {
    println!("== Accounts ==");
    guise_run(&["ls"])?;
    println!(
        "\nChat sharing: {}",
        if sharing_enabled() { "on" } else { "off (run `mise setup`)" }
    );
    println!("\n== Chats ==");
    if let Err(e) = meld_run(MeldCommand::Status) {
        println!("Chat sync isn't ready: {e:#}");
    }
    println!("\n== Background sync ==");
    if let Err(e) = meld_run(MeldCommand::Service {
        action: ServiceAction::Status,
    }) {
        println!("{e:#}");
    }
    Ok(())
}

fn doctor() -> Result<()> {
    let mut healthy = true;

    println!("== Accounts (guise) ==");
    let paths = guise_paths()?;
    let report = guise::doctor::run(&paths)?;
    guise::doctor::print_human(&report);
    healthy &= report.healthy;

    println!("\n== Chat sync (meld) ==");
    let mcfg = MeldConfig::load()?;
    if let Err(e) = meld::commands::doctor(&mcfg) {
        println!("{e:#}");
        healthy = false;
    }

    println!("\n== Connected ==");
    let gcfg = ToolConfig::load(&paths).unwrap_or_default();
    // The folder guise actually links accounts into (its setting, else meld's,
    // else Claude's default), not only an explicit setting.
    let guise_root = guise::cli::code_sessions_target(&paths, &gcfg);
    let same_folder = same_path(&guise_root, &mcfg.sessions_root);
    if gcfg.sharing() && same_folder {
        println!("✓ Accounts and chat sync use the same folder");
    } else if gcfg.sharing() {
        println!("! Accounts share chats into a different folder than meld syncs. Run `mise setup`.");
        healthy = false;
    } else {
        println!("! Chat sharing between accounts is off. Run `mise setup`.");
        healthy = false;
    }

    if healthy {
        println!("\nEverything looks good.");
        Ok(())
    } else {
        Err(anyhow!("some checks need attention (see above)"))
    }
}

/// Do two paths name the same folder? Resolves links and `..` when both
/// exist; otherwise compares them as written.
fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_sees_through_dot_dot() {
        let dir = std::env::temp_dir();
        let roundabout = dir.join("mise-nope").join("..");
        std::fs::create_dir_all(dir.join("mise-nope")).unwrap();
        assert!(same_path(&dir, &roundabout));
        assert!(!same_path(&dir, &dir.join("mise-nope")));
        let _ = std::fs::remove_dir(dir.join("mise-nope"));
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn parse(v: &[&str]) -> Commands {
        Cli::try_parse_from(with_open_shorthand(args(v))).unwrap().command
    }

    #[test]
    fn bare_account_name_opens_it() {
        assert!(matches!(parse(&["mise", "work"]), Commands::Open { name, no_sync: false } if name == "work"));
        assert!(matches!(parse(&["mise", "work", "--no-sync"]), Commands::Open { no_sync: true, .. }));
    }

    #[test]
    fn subcommands_and_flags_are_not_account_names() {
        assert!(matches!(parse(&["mise", "all"]), Commands::All { .. }));
        assert!(matches!(parse(&["mise", "setup", "--yes"]), Commands::Setup { yes: true, background: false }));
        assert!(matches!(parse(&["mise", "sync", "--dry-run"]), Commands::Sync { dry_run: true }));
        assert_eq!(with_open_shorthand(args(&["mise", "--version"])), args(&["mise", "--version"]));
    }

    #[test]
    fn passthrough_keeps_every_argument() {
        match parse(&["mise", "guise", "config", "set", "app-path", "auto"]) {
            Commands::Guise { args: a } => assert_eq!(a, args(&["config", "set", "app-path", "auto"])),
            other => panic!("{other:?}"),
        }
        match parse(&["mise", "meld", "restore", "--list"]) {
            Commands::Meld { args: a } => assert_eq!(a, args(&["restore", "--list"])),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn every_listed_subcommand_parses() {
        // Keeps SUBCOMMANDS in step with the clap enum.
        use clap::CommandFactory;
        let cmd = Cli::command();
        for name in SUBCOMMANDS.iter().filter(|n| !n.starts_with('-') && **n != "help") {
            assert!(cmd.find_subcommand(name).is_some(), "{name} is not a subcommand");
        }
    }

    #[test]
    fn background_service_entry_points_exist() {
        // meld's background service re-runs this binary as `<exe> service run`
        // (Windows) and `<exe> watch`, so mise must accept both.
        assert!(matches!(parse(&["mise", "watch"]), Commands::Watch));
        assert!(matches!(parse(&["mise", "service", "run"]), Commands::Service { action: ServiceAction::Run }));
    }
}
