// SPDX-License-Identifier: GPL-3.0-or-later
//! forgefpga-tools: Rust port of tools/*.py. Each subcommand mirrors one Python tool as steps.sh calls it.
//! R0: every subcommand is a stub.

mod bitgen;
mod emit_sdc;
mod fmax;
mod hb_emit;
mod mcu_image;
mod pack;
mod pack_model;
mod ojson;
mod route_bits;
mod routing_graph;
mod run_timeout;
mod vhdl_synth;

use clap::{CommandFactory, Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "forgefpga-tools", version)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// tools/vhdl_synth.py: VHDL to Verilog via GHDL
    VhdlSynth {
        #[arg(long)]
        top: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long = "list")]
        src_list: PathBuf,
    },
    /// tools/run_timeout.py <seconds> <command>...
    RunTimeout {
        seconds: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<String>,
    },
    /// tools/hb_emit.py: nextpnr raw json to placement/routing json
    HbEmit {
        chipdb: PathBuf,
        placement_in: PathBuf,
        routing_in: PathBuf,
        placement_out: PathBuf,
        routing_out: PathBuf,
    },
    /// tools/route_bits.py
    RouteBits {
        routing: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        lut_inputs: PathBuf,
    },
    /// tools/emit_sdc.py
    EmitSdc {
        placement: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        lut_inputs: PathBuf,
    },
    /// tools/pack.py
    Pack {
        sdc: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        template: Option<PathBuf>,
        #[arg(long)]
        db: Option<PathBuf>,
        #[arg(long)]
        route_template: Option<PathBuf>,
        #[arg(long)]
        verify: Option<PathBuf>,
        #[arg(long)]
        mcu: Option<PathBuf>,
        #[arg(long)]
        axi_log: Option<PathBuf>,
        #[arg(short, long)]
        verbose: bool,
    },
    /// tools/mcu_image.py <in> <out>
    McuImage { input: PathBuf, output: PathBuf },
    /// tools/routing_graph.py (developer tool; not part of the flow)
    RoutingGraph {
        #[arg(long)]
        graph: Option<PathBuf>,
        #[command(subcommand)]
        sub: Option<RgCmd>,
    },
    /// the Fmax summary heredoc in steps.sh: reads nextpnr.log
    FmaxSummary { log: PathBuf },
}

#[derive(Subcommand)]
enum RgCmd {
    /// Print routing graph summary
    Summary,
    /// Export graph as JSON
    Export {
        #[arg(short, long, default_value = "routing_graph.json")]
        output: PathBuf,
    },
    /// Show node details
    Node { node_id: i64 },
    /// Show site pin details (e.g. 0,0L0)
    Site { site: String },
    /// Find shortest path between nodes
    Path { src: i64, dst: i64 },
    /// Show chip floorplan and CLB mapping
    Layout,
}

impl Cmd {
    fn name(&self) -> &'static str {
        match self {
            Cmd::VhdlSynth { .. } => "vhdl-synth",
            Cmd::RunTimeout { .. } => "run-timeout",
            Cmd::HbEmit { .. } => "hb-emit",
            Cmd::RouteBits { .. } => "route-bits",
            Cmd::EmitSdc { .. } => "emit-sdc",
            Cmd::Pack { .. } => "pack",
            Cmd::McuImage { .. } => "mcu-image",
            Cmd::RoutingGraph { .. } => "routing-graph",
            Cmd::FmaxSummary { .. } => "fmax-summary",
        }
    }
}

fn run(cmd: &Cmd) -> Result<(), String> {
    match cmd {
        Cmd::McuImage { input, output } => {
            let src = input.to_string_lossy();
            let image = std::fs::read(input).map_err(|e| format!("{src}: {e}"))?;
            let out = mcu_image::convert(&image, &src)?;
            std::fs::write(output, out).map_err(|e| format!("{}: {e}", output.display()))
        }
        Cmd::FmaxSummary { log } => {
            let text = std::fs::read(log).map_err(|e| format!("{}: {e}", log.display()))?;
            print!("{}", fmax::summary(&String::from_utf8_lossy(&text)));
            Ok(())
        }
        Cmd::HbEmit { chipdb, placement_in, routing_in, placement_out, routing_out } => {
            // an uncaught Python exception ends with exit status 1
            hb_emit::run(chipdb, placement_in, routing_in, placement_out, routing_out).map_err(|e| format!("\u{1}{e}"))
        }
        Cmd::RouteBits { routing, output, lut_inputs } => {
            let mut log = |m: &str| eprintln!("{m}");
            let msg = route_bits::run(routing, output, lut_inputs, &mut log).map_err(|e| if e.starts_with('\u{1}') { e } else { format!("\u{1}{e}") })?;
            println!("{msg}");
            Ok(())
        }
        Cmd::RoutingGraph { .. } => unreachable!("handled in main"),
        _ => Err(format!("{}: not yet ported", cmd.name())),
    }
}

fn routing_graph_main(graph: Option<&std::path::Path>, sub: Option<&RgCmd>) -> ExitCode {
    use std::io::Write;
    let Some(sub) = sub else {
        let _ = Cli::command().find_subcommand_mut("routing-graph").unwrap().print_help();
        return ExitCode::SUCCESS;
    };
    let path = match graph {
        Some(p) => p.to_path_buf(),
        None => match bitgen::database::check() {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(1);
            }
        },
    };
    let g = match routing_graph::load(&path) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("forgefpga-tools: {e}");
            return ExitCode::from(2);
        }
    };
    let (text, rc) = match sub {
        RgCmd::Summary => (routing_graph::summary(&g), 0),
        RgCmd::Layout => (routing_graph::layout(&g), 0),
        RgCmd::Node { node_id } => (routing_graph::node(&g, *node_id), 0),
        RgCmd::Site { site } => routing_graph::site(&g, site),
        RgCmd::Path { src, dst } => (routing_graph::path(&g, *src, *dst), 0),
        RgCmd::Export { output } => {
            let j = routing_graph::export_json(&g);
            if let Err(e) = std::fs::write(output, &j) {
                eprintln!("forgefpga-tools: {}: {e}", output.display());
                return ExitCode::from(2);
            }
            eprintln!("Exported {} ({:.1} MB)", output.display(), j.len() as f64 / 1024.0 / 1024.0);
            (String::new(), 0)
        }
    };
    let _ = std::io::stdout().write_all(text.as_bytes());
    ExitCode::from(rc as u8)
}

fn emit_sdc_main(placement: &std::path::Path, output: &std::path::Path, lut_inputs: &std::path::Path) -> ExitCode {
    use std::io::Write;
    let o = emit_sdc::run(placement, output, lut_inputs);
    let _ = std::io::stdout().write_all(o.stdout.as_bytes());
    match o.result {
        Ok(()) => ExitCode::SUCCESS,
        // UnsupportedBackendFeature: "ERROR: msg", exit 2
        Err(emit_sdc::E::Unsupported(m)) => {
            eprintln!("ERROR: {m}");
            ExitCode::from(2)
        }
        // any other Python exception: message on stderr, exit 1
        Err(emit_sdc::E::Other(m)) => {
            eprintln!("{m}");
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Cmd::RoutingGraph { graph, sub } = &cli.cmd {
        return routing_graph_main(graph.as_deref(), sub.as_ref());
    }
    if let Cmd::EmitSdc { placement, output, lut_inputs } = &cli.cmd {
        return emit_sdc_main(placement, output, lut_inputs);
    }
    if let Cmd::Pack { sdc, output, template, db, route_template, verify, mcu, axi_log, verbose } = &cli.cmd {
        let a = pack::Args { sdc: sdc.clone(), output: output.clone(), template: template.clone(), db: db.clone(), route_template: route_template.clone(), verify: verify.clone(), mcu: mcu.clone(), axi_log: axi_log.clone(), verbose: *verbose };
        return match pack::run(&a) {
            Ok(code) => ExitCode::from(code as u8),
            Err(m) => {
                eprintln!("{m}");
                ExitCode::from(1)
            }
        };
    }
    if let Cmd::VhdlSynth { top, out, src_list } = &cli.cmd {
        return ExitCode::from(vhdl_synth::run(top, out, src_list) as u8);
    }
    if let Cmd::RunTimeout { seconds, command } = &cli.cmd {
        return ExitCode::from(run_timeout::run(seconds, command) as u8);
    }
    match run(&cli.cmd) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            if let Some(m) = e.strip_prefix('\u{1}') {
                eprintln!("{m}");
                return ExitCode::from(1);
            }
            eprintln!("forgefpga-tools: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn smoke_cli_and_stub() {
        Cli::command().debug_assert();

    }
}
