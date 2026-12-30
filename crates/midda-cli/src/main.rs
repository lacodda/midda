//! midda on the command line: the second door onto midda-core.
//!
//! What the window shows, for a script, a build server and the task
//! scheduler. `midda scan` says what occupies a folder and writes the picture
//! to a file the window opens; `midda clean` deletes what the rules find, the
//! way the window does; `midda copies` lists files that hold the same bytes. See `docs/cli.md` and
//! `docs/adr/0022-a-command-line-and-an-index-that-travels.md`.
//!
//! Every command prints for a person by default and for a program with
//! `--json`. What is said of a finding is the core's own type, so the two
//! doors cannot drift apart.
//!
//! Exit status, the line's: 0 when the command did what was asked, 1 when it
//! was done in part - something stayed, or it was stopped - and 2 when it
//! could not be done at all.

mod clean;
mod copies;
mod interrupt;
mod mcp;
mod output;
mod progress;
mod scan;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use midda_core::home::Home;
use output::Output;

#[derive(Parser)]
#[command(
    name = "midda",
    version,
    about = "What occupies a disk, and what of it can go.",
    after_help = "Exit status: 0 done, 1 done in part, 2 not done."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Say what occupies a folder: the largest entries, and what it is all for.
    Scan(Scan),
    /// Delete what the rules find: what a tool makes again for good, what may
    /// not come back into the Recycle Bin. Asks first.
    Clean(Clean),
    /// List your files that hold the same bytes, a megabyte or more each.
    /// Looks, and changes nothing.
    Copies(Copies),
    /// Answer an assistant that speaks the Model Context Protocol, over
    /// standard input and output: started by its program, not by hand. Looks,
    /// and changes nothing.
    Mcp,
}

#[derive(Args)]
struct Scan {
    /// The folder or drive to read (`D:`), or an index written with --out.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Print JSON, one document, for a program.
    #[arg(long)]
    json: bool,
    /// Print Markdown: why it is full, who holds what and the largest
    /// entries, to paste into a chat or a note.
    #[arg(long, conflicts_with = "json")]
    markdown: bool,
    /// Also write it to a file, as its name says: `.midx`, the whole picture,
    /// for midda's window to open here or on another computer; `.csv`, a
    /// table; `.json`; `.md`. Can be given more than once. Each holds the
    /// names of what is under the folder, and the contents of nothing.
    #[arg(long, value_name = "FILE")]
    out: Vec<PathBuf>,
    /// How many entries of each folder to list, the largest first: 20 unless
    /// said, and 100 in a table or a JSON file.
    #[arg(long, value_name = "N")]
    top: Option<usize>,
    /// How many levels down to list: 1 unless said, and 3 in a table or a
    /// JSON file.
    #[arg(long, value_name = "N")]
    depth: Option<u8>,
}

#[derive(Args)]
struct Clean {
    /// The folder or drive to clean.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Only what these rules find, by id or by name: `node-modules,cargo-target`.
    /// Without it, everything that comes back as it was; what may not come
    /// back goes only when its rule is named.
    #[arg(long, value_name = "RULE", value_delimiter = ',')]
    rules: Vec<String>,
    /// Only what nothing has written to for this many days.
    #[arg(long, value_name = "DAYS")]
    older_than: Option<u32>,
    /// Say what would go, and delete nothing.
    #[arg(long)]
    dry_run: bool,
    /// Delete without asking: for a script, where nobody can answer.
    #[arg(long, conflicts_with = "dry_run")]
    yes: bool,
    /// Delete for good what may not come back, too, instead of moving it to
    /// the Recycle Bin.
    #[arg(long)]
    for_good: bool,
    /// Print JSON, one document, for a program. Needs --dry-run or --yes.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct Copies {
    /// The folder or drive to look in.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// How many sets of copies to list, those that would give most back
    /// first: 20 unless said.
    #[arg(long, value_name = "N")]
    top: Option<usize>,
    /// Print JSON, one document, for a program.
    #[arg(long)]
    json: bool,
}

/// What a command came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Whole,
    InPart,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let mut output = Output::of_this_process();
    let outcome = match &cli.command {
        Command::Scan(asked) => scan::run(asked, Home::of_this_account().as_ref(), &mut output),
        Command::Clean(asked) => clean::run(asked, Home::of_this_account().as_ref(), &mut output),
        Command::Copies(asked) => copies::run(asked, Home::of_this_account().as_ref(), &mut output),
        Command::Mcp => mcp::run(Home::of_this_account()),
    };
    match outcome {
        Ok(Done::Whole) => ExitCode::SUCCESS,
        Ok(Done::InPart) => ExitCode::from(1),
        Err(why) => {
            output.aside(&format!("midda: {why}"));
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::*;

    #[test]
    fn the_commands_parse_as_the_documentation_writes_them() {
        Cli::command().debug_assert();
        for line in [
            "midda scan D: --json",
            "midda scan . --out disk.midx --top 5 --depth 2",
            "midda scan D: --out disk.csv --out disk.midx",
            "midda scan D: --markdown",
            "midda scan disk.midx",
            "midda clean --rules node_modules --dry-run",
            "midda clean C:\\Projects --rules node-modules,cargo-target --older-than 30 --yes",
            "midda clean D: --for-good --yes --json",
            "midda copies C:\\Users\\ada --top 5 --json",
        ] {
            assert!(Cli::try_parse_from(line.split(' ')).is_ok(), "{line}");
        }
        assert!(
            Cli::try_parse_from(["midda", "clean", "--dry-run", "--yes"]).is_err(),
            "only looking and not asking are two different wishes"
        );
    }

    #[test]
    fn every_option_is_in_the_documentation() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/cli.md")).expect("docs/cli.md");
        for command in Cli::command().get_subcommands() {
            assert!(text.contains(&format!("midda {}", command.get_name())), "midda {}", command.get_name());
            for option in command.get_arguments().filter_map(clap::Arg::get_long) {
                assert!(text.contains(&format!("`--{option}")), "--{option} of midda {}", command.get_name());
            }
        }
    }
}
