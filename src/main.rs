//! Command line of wav2flac: shows a preview, and changes files only with --apply.
use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use wav2flac::files::human_size;
use wav2flac::plan::{self, Control, Left, Options, Plan};
use wav2flac::report::{self, counted};
use wav2flac::{run, undo};

/// Turns WAV and AIFF samples into FLAC without losing a single byte, and tidies up the rest of the
/// folder. Without --apply it only shows what it would do.
#[derive(Parser)]
#[command(version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    convert: ConvertOptions,
}

#[derive(Args)]
#[allow(clippy::struct_excessive_bools)] // one per command-line switch
struct ConvertOptions {
    /// Folder of samples [default: the current one]
    folder: Option<PathBuf>,
    /// Do it for real: without this, only the preview is shown
    #[arg(long)]
    apply: bool,
    /// Delete each original after its FLAC has given back all its bytes [default: move it to _old_wav_check]
    #[arg(long)]
    delete_originals: bool,
    /// Convert also the files that FLAC can hold only by rounding (their originals are always kept)
    #[arg(long)]
    lossy: bool,
    /// Leave files with loop points as they are
    #[arg(long)]
    leave_loops: bool,
    /// Convert also the samples used by an instrument or a project (it may stop finding them)
    #[arg(long)]
    ignore_instruments: bool,
    /// Do not convert: only tidy up
    #[arg(long)]
    no_convert: bool,
    /// Leave these where they are
    #[arg(long, value_delimiter = ',')]
    keep: Vec<Group>,
    /// Change accented and special characters in names to plain ones
    #[arg(long)]
    ascii_names: bool,
    /// Also report identical audio files (nothing is deleted)
    #[arg(long)]
    find_duplicates: bool,
    /// List every file in the preview
    #[arg(long, short)]
    verbose: bool,
    /// Files converted at the same time [default: one per processor core]
    #[arg(long)]
    jobs: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Group {
    Midi,
    Presets,
    Documents,
    Archives,
    Junk,
}

#[derive(Subcommand)]
enum Command {
    /// Rebuild the original WAV or AIFF of FLAC files, with all their metadata
    Restore {
        /// FLAC file, or folder that contains them
        path: PathBuf,
        /// Delete each FLAC once its original has been rebuilt and checked, unless it has other tags or pictures
        #[arg(long)]
        remove_flac: bool,
    },
    /// Undo the last run in a folder
    Undo { folder: PathBuf },
}

fn main() -> ExitCode {
    match start(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn start(cli: Cli) -> Result<()> {
    match cli.command {
        None => convert(cli.convert),
        Some(Command::Restore { path, remove_flac }) => {
            let flacs = undo::flac_files(&path)?;
            finish_undo(with_progress("Rebuilding", |control| undo::restore(&flacs, remove_flac, control)))
        }
        Some(Command::Undo { folder }) => {
            finish_undo(with_progress("Undoing", |control| undo::undo(&folder, control))?)
        }
    }
}

fn convert(cli: ConvertOptions) -> Result<()> {
    if let Some(jobs) = cli.jobs {
        rayon::ThreadPoolBuilder::new().num_threads(jobs).build_global().context("cannot set --jobs")?;
    }
    let moves = |group| !cli.keep.contains(&group);
    let options = Options {
        convert: !cli.no_convert,
        delete_originals: cli.delete_originals,
        move_midi: moves(Group::Midi),
        move_presets: moves(Group::Presets),
        move_documents: moves(Group::Documents),
        move_archives: moves(Group::Archives),
        move_junk: moves(Group::Junk),
        protect_instruments: !cli.ignore_instruments,
        leave_loops: cli.leave_loops,
        lossy: cli.lossy,
        ascii_names: cli.ascii_names,
        find_duplicates: cli.find_duplicates,
    };
    let folder = cli.folder.unwrap_or_else(|| PathBuf::from("."));
    let plan = with_progress("Looking", |control| plan::make(&folder, &options, control))?;
    print_plan(&plan, cli.verbose);
    if plan.is_empty() {
        println!("Nothing to do.");
        return Ok(());
    }
    if !cli.apply {
        println!("\nPreview only: nothing was changed. Add --apply to do it.");
        return Ok(());
    }
    let outcome = with_progress("Working", |control| run::run(&plan, control))?;
    println!();
    report::summary(&outcome).iter().for_each(|line| println!("{line}"));
    if let Some(report) = &outcome.report {
        println!("Report: {}", report.display());
    }
    if !outcome.errors.is_empty() {
        print_left("Errors", &outcome.errors, true);
        bail!("not everything went well: see the errors above");
    }
    Ok(())
}

fn print_plan(plan: &Plan, verbose: bool) {
    println!("Folder: {}", plan.root.display());
    println!(
        "To convert: {}, {}",
        counted(plan.conversions.len(), "file", "files"),
        human_size(plan.audio_size())
    );
    let loops = plan.conversions.iter().filter(|conversion| conversion.has_loops).count();
    if loops > 0 {
        println!(
            "  {} loop points: they are kept inside, but most samplers read them only from WAV",
            counted(loops, "has", "have")
        );
    }
    println!("To move: {}", counted(plan.moves.len(), "file", "files"));
    if verbose {
        plan.conversions.iter().for_each(|conversion| println!("  convert {}", conversion.source.display()));
        plan.moves
            .iter()
            .for_each(|moved| println!("  move {} -> {}", moved.from.display(), moved.to.display()));
    }
    if plan.options.ascii_names {
        println!("To rename: {}", plan.renames);
    }
    if !plan.empty_folders.is_empty() {
        println!("Empty folders to remove: {}", plan.empty_folders.len());
    }
    print_left("Fit into FLAC only with loss (add --lossy to convert them too)", &plan.lossy, true);
    print_left("Left as they are", &plan.left, verbose);
    if !plan.duplicates.is_empty() {
        println!("Identical files: {}", counted(plan.duplicates.len(), "group", "groups"));
        for group in &plan.duplicates {
            group.iter().for_each(|path| println!("  {}", path.display()));
            println!();
        }
    }
    plan.warnings.iter().for_each(|warning| println!("Warning: {warning}"));
}

fn print_left(title: &str, files: &[Left], with_paths: bool) {
    if files.is_empty() {
        return;
    }
    println!("{title}:");
    for (why, files) in report::grouped(files) {
        println!("  {} - {why}", files.len());
        if with_paths {
            files.iter().for_each(|left| println!("      {}", left.path.display()));
        }
    }
}

fn finish_undo(result: undo::Undone) -> Result<()> {
    let words = report::way_back(&result);
    words.lines.iter().for_each(|line| println!("{line}"));
    print_left(words.gone, &result.gone, true);
    print_left(words.errors, &result.errors, true);
    if !result.errors.is_empty() {
        bail!("not everything went well: see the errors above");
    }
    Ok(())
}

fn with_progress<T>(what: &str, work: impl FnOnce(&Control) -> T) -> T {
    let show = std::io::stderr().is_terminal();
    let result = work(&Control {
        cancelled: &AtomicBool::new(false),
        step: &|done, total| {
            if show {
                eprint!("\r{what}: {done} of {total}   ");
                // progress is cosmetic: a closed terminal must not stop the work
                let _ = std::io::stderr().flush();
            }
        },
    });
    if show {
        eprintln!();
    }
    result
}
