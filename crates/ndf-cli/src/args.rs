use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(name = "ndf", arg_required_else_help = true)]
pub struct Arguments {
    #[arg(long)]
    pub machine_version: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

impl Arguments {
    pub fn command_label(&self) -> &'static str {
        match self.command.as_ref() {
            Some(Command::Build { .. }) => "build",
            Some(Command::Check { .. }) => "check",
            Some(Command::Show { .. }) => "show",
            Some(Command::Trace { .. }) => "trace",
            Some(Command::Query { .. }) => "query",
            Some(Command::Report { command }) => match command {
                ReportCommand::Coverage { .. } => "report coverage",
                ReportCommand::Dependencies { .. } => "report dependencies",
            },
            Some(Command::Diff { .. }) => "diff",
            Some(Command::Impact { command }) => match command {
                ImpactCommand::PtoRelease { .. } => "impact pto-release",
            },
            Some(Command::Export { .. }) => "export",
            Some(Command::Id { .. }) => "id allocate",
            Some(Command::Fix { .. }) => "fix",
            Some(Command::Diagram { .. }) => "diagram",
            None => "unknown",
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Command {
    Build {
        #[arg(long)]
        root: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
        /// Also read sources the manifest does not declare (repeatable).
        /// Off by default; an index built with it is not a release input,
        /// and it does not record the flag.
        #[arg(long, value_enum)]
        discover: Vec<DiscoverSource>,
        /// Build the project as it was at this Git revision (a tag, a
        /// branch, a commit), read from the repository's objects; the work
        /// tree is not read or written. Not a release build: see the README.
        #[arg(long, value_name = "REV")]
        revision: Option<String>,
    },
    Check {
        #[arg(long)]
        root: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
        /// Also read sources the manifest does not declare (repeatable).
        #[arg(long, value_enum)]
        discover: Vec<DiscoverSource>,
    },
    Show {
        uri: String,
        #[arg(long, default_value = "graph.sqlite")]
        index: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
    Trace {
        uri: String,
        #[arg(long = "edge")]
        edges: Vec<String>,
        #[arg(long, default_value = "graph.sqlite")]
        index: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
    Query {
        #[arg(long, default_value = "graph.sqlite")]
        index: PathBuf,
        #[arg(long)]
        expression: String,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
    Report {
        #[command(subcommand)]
        command: ReportCommand,
    },
    Diff {
        before: PathBuf,
        after: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
    Impact {
        #[command(subcommand)]
        command: ImpactCommand,
    },
    Export {
        #[arg(long)]
        index: PathBuf,
        #[arg(long)]
        output: PathBuf,
        #[arg(long, value_enum)]
        format: ExportFormat,
    },
    Id {
        #[command(subcommand)]
        command: IdCommand,
    },
    Fix {
        paths: Vec<PathBuf>,
        #[arg(long)]
        generated_only: bool,
        #[arg(long)]
        check: bool,
    },
    /// Emit one NDF document as a diagram graph document.
    Diagram {
        file: PathBuf,
        #[arg(long, value_enum, default_value_t = DiagramFormat::Json)]
        format: DiagramFormat,
        /// Group the document's clauses into containers: by refinement
        /// layer, by domain, by the value of an attribute
        /// (`attribute:<key>`, such as `attribute:surface`), or not at all.
        #[arg(long, default_value = "none", value_parser = DiagramGroup::parse)]
        group: DiagramGroup,
        /// The unit to draw, by name: the project (its id), a document (its
        /// id or title) or a clause (its id). Absent, the document at FILE,
        /// or the project overview when FILE is its ndf.yaml.
        #[arg(long)]
        workflow: Option<String>,
        /// A trace of the unit along one edge type (refines, verifies,
        /// depends-on) instead of its structure.
        #[arg(long)]
        view: Option<String>,
        /// Also read sources the manifest does not declare (repeatable).
        #[arg(long, value_enum)]
        discover: Vec<DiscoverSource>,
        /// Mark what changed since this earlier index (`ndf build
        /// --revision REV`, with the same --discover): a badge and a fact
        /// on each changed clause, totals and removed clauses in the view's
        /// facts.
        #[arg(long, value_name = "INDEX")]
        since: Option<PathBuf>,
        /// What the earlier index is called in the marks (a tag); without
        /// it, the commit it records.
        #[arg(long, value_name = "TEXT", requires = "since")]
        since_label: Option<String>,
    },
}

/// Sources `--discover` can add to the declared roots.
#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub enum DiscoverSource {
    /// PTO-SPEC's tests: `tests/asl/**/*.asl` files with a `// PTO-TEST:` record.
    #[value(name = "pto-tests")]
    PtoTests,
    /// PTO-SPEC's decisions: `docs/status/decisions/ADR-*.md` with a JSON front matter.
    #[value(name = "pto-adrs")]
    PtoAdrs,
}

impl DiscoverSource {
    pub fn all(values: &[Self]) -> Vec<ndf_compiler::adapters::Discovery> {
        values
            .iter()
            .map(|value| match value {
                Self::PtoTests => ndf_compiler::adapters::Discovery::PtoTests,
                Self::PtoAdrs => ndf_compiler::adapters::Discovery::PtoAdrs,
            })
            .collect()
    }
}

#[derive(Debug, Subcommand)]
pub enum ImpactCommand {
    PtoRelease {
        #[arg(long)]
        before: PathBuf,
        #[arg(long)]
        after: PathBuf,
        #[arg(long)]
        consumer_index: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
}

#[derive(Debug, Subcommand)]
pub enum ReportCommand {
    Coverage {
        #[arg(long, default_value = "graph.sqlite")]
        index: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
        /// Read the population from this manifest's `policies.coverage`
        /// (the default population when it declares none).
        #[arg(long, conflicts_with = "policy")]
        manifest: Option<PathBuf>,
        /// A built-in population instead of the default one.
        #[arg(long, value_enum)]
        policy: Option<CoveragePolicyName>,
        /// Add `population` and `verified_by` to the report.
        #[arg(long)]
        evidence: bool,
    },
    Dependencies {
        #[arg(long)]
        root: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
}

/// Built-in coverage populations (`ndf report coverage --policy`).
#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub enum CoveragePolicyName {
    /// PTO-SPEC's readiness rule: every instruction definition and every model.
    #[value(name = "pto-executable")]
    PtoExecutable,
}

impl CoveragePolicyName {
    pub fn name(self) -> &'static str {
        match self {
            Self::PtoExecutable => "pto-executable",
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum IdCommand {
    Allocate {
        prefix: String,
        #[arg(long, default_value = "graph.sqlite")]
        index: PathBuf,
        #[arg(long, value_enum, default_value_t = JsonFormat::Json)]
        format: JsonFormat,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum JsonFormat {
    Json,
}

/// `json` wraps the document in the machine envelope like every other
/// command; `graph` prints the bare document, which is what a diagram
/// consumer parses from stdout.
#[derive(Debug, Clone, Copy, Eq, PartialEq, ValueEnum)]
pub enum DiagramFormat {
    Json,
    Graph,
}

/// `--group`: `none`, `refinement`, `domain` or `attribute:<key>`.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum DiagramGroup {
    None,
    Refinement,
    Domain,
    Attribute(String),
}

impl DiagramGroup {
    pub fn parse(value: &str) -> Result<Self, String> {
        match ndf_compiler::diagram::GroupBy::parse(value) {
            Some(ndf_compiler::diagram::GroupBy::None) => Ok(Self::None),
            Some(ndf_compiler::diagram::GroupBy::Refinement) => Ok(Self::Refinement),
            Some(ndf_compiler::diagram::GroupBy::Domain) => Ok(Self::Domain),
            Some(ndf_compiler::diagram::GroupBy::Attribute(key)) => {
                Ok(Self::Attribute(key.to_owned()))
            }
            None => Err(format!(
                "invalid group {value:?}: expected none, refinement, domain or attribute:<key> \
                 (a-z, 0-9, _ and -)"
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ExportFormat {
    #[value(name = "ndf-json")]
    NdfJson,
}
