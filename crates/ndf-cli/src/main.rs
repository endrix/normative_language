use std::process::ExitCode;

use clap::Parser;
use ndf_core::version::{CLI_STABILITY, FORMAT_VERSION, IR_VERSION, PLUGIN_API, TOOL_VERSION};
use serde::Serialize;

use crate::args::{Arguments, Command, DiagramFormat};
use crate::envelope::Envelope;

mod args;
mod envelope;
mod run;

#[derive(Serialize)]
struct MachineVersion<'a> {
    cli_stability: &'a str,
    format_version: &'a str,
    ir_version: &'a str,
    plugin_api: &'a str,
    tool_version: &'a str,
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    if arguments.machine_version {
        let payload = MachineVersion {
            cli_stability: CLI_STABILITY,
            format_version: FORMAT_VERSION,
            ir_version: IR_VERSION,
            plugin_api: PLUGIN_API,
            tool_version: TOOL_VERSION,
        };
        println!(
            "{}",
            serde_json::to_string(&payload).expect("machine version must serialize")
        );
        return ExitCode::SUCCESS;
    }
    if let Some(Command::Diagram {
        file,
        format: DiagramFormat::Graph,
        group,
        workflow,
        view,
        discover,
        since,
        since_label,
    }) = &arguments.command
    {
        // The bare document on stdout: a diagram consumer parses it as is.
        // Exit 0 even for a partial document, so the consumer draws the
        // message; only a file outside every project, or a unit the project
        // does not have, is a failure.
        return match run::diagram_document(
            file,
            run::group_by(group),
            workflow.as_deref(),
            view.as_deref(),
            &args::DiscoverSource::all(discover),
            since.as_deref().map(|index| run::Since {
                index,
                label: since_label.as_deref(),
            }),
        ) {
            Ok((document, _)) => {
                println!(
                    "{}",
                    serde_json::to_string(&document).expect("graph document must serialize")
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("ndf diagram: {error}");
                ExitCode::from(2)
            }
        };
    }
    let command = arguments.command_label();
    let envelope = match run::run(arguments) {
        Ok(envelope) => envelope,
        Err(error) => Envelope::failure(command, error.to_string()),
    };
    println!(
        "{}",
        serde_json::to_string(&envelope).expect("command envelope must serialize")
    );
    if envelope.ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
