use bloatmark_packaging::Decision;
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

use bloatmark_i18n::Lang;

#[derive(Parser)]
#[command(
    version,
    about = "Bloatmark · offline Windows app measurements and package review"
)]
pub struct Cli {
    /// Emit one versioned JSON object.
    #[arg(long, global = true)]
    pub json: bool,
    /// Language of the initial report and Studio window.
    #[arg(long, global = true)]
    pub lang: Option<Lang>,
    /// Select a local database. Synthetic and measured series use separate files.
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,
    /// Private, content-addressed package payload directory. The default is
    /// in the user profile and is shared with Studio.
    #[arg(long, global = true)]
    pub store: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum DemoFixture {
    Cedar,
}

#[derive(Subcommand)]
pub enum Command {
    Languages,
    /// Inspect capabilities without changing the machine.
    Doctor,
    /// Generate the offline comparison of two measured 7-Zip releases.
    Demo {
        #[arg(long, default_value = "out/demo")]
        out: PathBuf,
        /// Select an explicit synthetic training fixture with a SQLite database and plan.
        #[arg(long, value_enum)]
        fixture: Option<DemoFixture>,
    },
    /// Compare synthetic files or stored series IDs.
    Compare {
        base: String,
        candidate: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Generate a standalone report. Pass --base to include deltas.
    Report {
        series: String,
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Import strict synthetic vectors or inspect the local database.
    #[command(subcommand)]
    Series(SeriesCmd),
    /// Lint or export a copy with recorded operator decisions.
    #[command(subcommand)]
    Plan(PlanCmd),
    /// Check independent release gates on recorded evidence.
    #[command(subcommand)]
    Budget(BudgetCmd),
    /// Validate, plan or run a dedicated lab and ingest paired evidence.
    #[command(subcommand)]
    Lab(LabCmd),
    /// Open the native Rust editor.
    #[command(subcommand)]
    Studio(StudioCmd),
    /// Work with approved payloads, package sources, builds and verifications.
    #[command(subcommand)]
    Package(PackageCmd),
    /// Project local measurements into a public-safe directory. No upload.
    #[command(subcommand)]
    Public(PublicCmd),
    /// Generate or browse the offline catalog.
    #[command(subcommand)]
    Index(IndexCmd),
}

#[derive(Subcommand)]
pub enum SeriesCmd {
    Import {
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    List {
        #[arg(long)]
        synthetic: bool,
    },
    Show {
        id: String,
    },
}
#[derive(Subcommand)]
pub enum BudgetCmd {
    Check {
        #[arg(long)]
        base: String,
        #[arg(long)]
        candidate: String,
        #[arg(long)]
        rules: PathBuf,
    },
}
#[derive(Subcommand)]
pub enum PlanCmd {
    Lint {
        plan: PathBuf,
    },
    Decide {
        plan: PathBuf,
        id: String,
        decision: Decision,
        #[arg(long, default_value = "operator")]
        actor: String,
        #[arg(long, default_value = "Manual review")]
        note: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Decide every undecided entry at once. Protected files stay undecided.
    DecidePending {
        plan: PathBuf,
        decision: Decision,
        #[arg(long, default_value = "operator")]
        actor: String,
        #[arg(long, default_value = "Batch review")]
        note: String,
        #[arg(long)]
        out: PathBuf,
    },
    Product {
        plan: PathBuf,
        #[command(flatten)]
        product: ProductArgs,
        #[arg(long, conflicts_with = "icon")]
        no_icon: bool,
        /// Replaces the shortcuts. Format: NAME|app/Program.exe|ARGUMENTS
        #[arg(long)]
        shortcut: Vec<String>,
        #[arg(long, conflicts_with = "shortcut")]
        no_shortcuts: bool,
        #[arg(long)]
        out: PathBuf,
    },
    Reapply {
        plan: PathBuf,
        previous: PathBuf,
        #[arg(long, default_value = "operator")]
        actor: String,
        #[arg(long)]
        out: PathBuf,
    },
}

/// Product data Windows shows for the installed program.
#[derive(Args)]
pub struct ProductArgs {
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub publisher: Option<String>,
    #[arg(long)]
    pub website: Option<String>,
    #[arg(long)]
    pub support: Option<String>,
    #[arg(long)]
    pub icon: Option<PathBuf>,
}

#[derive(Args)]
pub struct RunArgs {
    pub recipe: PathBuf,
    #[arg(long)]
    pub lab: PathBuf,
    #[arg(long, default_value_t = 3)]
    pub repeat: u16,
}

#[derive(Subcommand)]
pub enum LabCmd {
    /// Profile Bloatmark's own native widgets with bundled data only.
    SelfProfile {
        #[arg(long,default_value="report",value_parser=["index","report","compare","lab","studio"])]
        screen: String,
        #[arg(long,default_value_t=5,value_parser=clap::value_parser!(u16).range(1..=300))]
        seconds: u16,
        #[arg(long)]
        motion: bool,
        #[arg(long)]
        gpu: bool,
        #[arg(long)]
        out: PathBuf,
    },
    Validate {
        profile: PathBuf,
    },
    Plan(RunArgs),
    Run {
        #[command(flatten)]
        request: RunArgs,
        #[arg(long, default_value = "out/lab")]
        out: PathBuf,
    },
    Inspect {
        evidence: PathBuf,
    },
    Diff {
        evidence: PathBuf,
        #[arg(long, default_value_t = 0)]
        before: u8,
        #[arg(long, default_value_t = 1)]
        after: u8,
    },
    /// Supply both experiment and control JSON files for every trial.
    Import {
        #[arg(required=true,num_args=2..)]
        files: Vec<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum StudioCmd {
    /// Review a plan or local series. With no path, open the embedded demo.
    Open {
        #[arg(conflicts_with = "series")]
        plan: Option<PathBuf>,
        #[arg(long)]
        series: Option<String>,
    },
}
#[derive(Subcommand)]
pub enum PackageCmd {
    Plan {
        #[arg(long)]
        series: String,
        #[arg(long)]
        out: PathBuf,
    },
    Portable {
        root: PathBuf,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        version: String,
        #[arg(long)]
        authorized: bool,
        #[command(flatten)]
        product: ProductArgs,
        #[arg(long)]
        out: PathBuf,
    },
    Export {
        plan: PathBuf,
        #[arg(long, default_value = "wix")]
        format: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        executable: Option<String>,
    },
    Build {
        plan: PathBuf,
        #[arg(long, default_value = "native")]
        backend: String,
        #[arg(long)]
        out: PathBuf,
    },
    /// Check a package built here against its own rules.
    Inspect { msi: PathBuf },
    /// Show what any MSI contains. The package is only read.
    Show {
        msi: PathBuf,
        /// Also write the report to a new HTML file.
        #[arg(long = "out", id = "html_out", value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Compare two MSI packages, the older one first.
    Compare {
        before: PathBuf,
        after: PathBuf,
        /// Also write the report to a new HTML file.
        #[arg(long = "out", id = "html_out", value_name = "FILE")]
        out: Option<PathBuf>,
    },
    /// Check any MSI in separate virtual machines.
    #[command(subcommand)]
    Exam(ExamCmd),
    Verify {
        build: PathBuf,
        #[arg(long)]
        lab: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Transform {
        msi: PathBuf,
        #[arg(long)]
        property: String,
        #[arg(long)]
        value: String,
        #[arg(long)]
        out: PathBuf,
    },
    Intune {
        msi: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}
#[derive(Subcommand)]
pub enum ExamCmd {
    /// Copy the package into a new folder for the check. Nothing is installed.
    Prepare {
        msi: PathBuf,
        /// Up to 40 lowercase letters, digits and hyphens.
        #[arg(long = "name", id = "exam_name", value_name = "NAME")]
        name: String,
        /// Earlier version, to check the upgrade as well.
        #[arg(long = "previous", id = "exam_previous", value_name = "MSI")]
        previous: Option<PathBuf>,
        /// Setup parameter, kept in the files of the check. Can be repeated.
        #[arg(long = "parameter", value_name = "NAME=VALUE")]
        parameters: Vec<String>,
        /// Installed program to start, for example bin\\app.exe.
        #[arg(long)]
        program: Option<String>,
        /// Folder of all checks.
        #[arg(
            long = "out",
            id = "exam_out",
            value_name = "DIR",
            default_value = "out/exam"
        )]
        out: PathBuf,
    },
    /// Show the result of a finished check.
    Report {
        result: PathBuf,
        /// Also write the report to a new HTML file.
        #[arg(long = "out", id = "html_out", value_name = "FILE")]
        out: Option<PathBuf>,
    },
}
#[derive(Subcommand)]
pub enum PublicCmd {
    Export {
        #[arg(long, required = true)]
        series: Vec<String>,
        #[arg(long)]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum IndexCmd {
    /// Browse measurements and compare any two releases in an offline native window.
    Open {
        index: Option<PathBuf>,
    },
    Build {
        input: Option<PathBuf>,
        #[arg(long)]
        out: PathBuf,
    },
    Search {
        index: PathBuf,
        query: String,
    },
    Compare {
        index: PathBuf,
        base: String,
        candidate: String,
        #[arg(long)]
        out: PathBuf,
    },
}
