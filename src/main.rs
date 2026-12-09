//! kaku: write `.kaku` drawings, check them, render them to PNG, JPEG, WebP,
//! PDF or SVG, and take them to Penpot and Figma.
//!
//! This is the command line; the work is done by the library (`src/lib.rs`).

mod cli;

use std::process::ExitCode;

use clap::Parser;

use cli::args::{Cli, Command};
use cli::build::{build_cmd, figma_cmd};
use cli::describe::{DescribeArgs, describe_cmd};
use cli::fonts::{FontsArgs, fonts_cmd};
use cli::handoff::handoff_cmd;
use cli::help::help_cmd;
use cli::input::read_input;
use cli::lint::{check_cmd, lint_cmd};
use cli::render::run;
use cli::serve::serve_cmd;
use cli::stats::stats_cmd;
use cli::token::token_cmd;
use kaku::describe;

fn main() -> ExitCode {
    let mut cli = Cli::parse();
    let result = match cli.command.take() {
        Some(Command::Build {
            input,
            output,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| build_cmd(&input, output, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Figma {
            input,
            output,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| figma_cmd(&input, output, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Lint {
            input,
            strict,
            no_hints,
            format,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| lint_cmd(&input, strict, no_hints, format, &fonts)),
        Some(Command::Describe {
            input,
            page,
            node,
            depth,
            map,
            no_legend,
            stdin,
            fonts,
        }) => {
            let args = DescribeArgs {
                page,
                node,
                no_legend,
                opts: describe::Options {
                    depth,
                    map: map.map(usize::from),
                },
            };
            read_input(&input, &stdin)
                .and_then(|input| describe_cmd(&input, &args, &fonts))
                .map(|_| ExitCode::SUCCESS)
        }
        Some(Command::Handoff {
            input,
            node,
            format,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| handoff_cmd(&input, node.as_deref(), format, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Stats {
            input,
            format,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| stats_cmd(&input, format, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Token {
            input,
            set,
            write,
            format,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| token_cmd(&input, set.as_ref(), write, format, &fonts))
            .map(|_| ExitCode::SUCCESS),
        Some(Command::Fonts {
            input,
            sample,
            copy,
            out,
            format,
            stdin,
            fonts,
        }) => {
            let args = FontsArgs {
                sample: sample.as_deref(),
                copy: copy.as_deref(),
                out: &out,
                format,
            };
            read_input(&input, &stdin)
                .and_then(|input| fonts_cmd(&input, &args, &fonts.font_args()))
                .map(|_| ExitCode::SUCCESS)
        }
        Some(Command::Check {
            input,
            strict,
            no_hints,
            full_size,
            out,
            stdin,
            fonts,
        }) => read_input(&input, &stdin)
            .and_then(|input| check_cmd(&input, strict, no_hints, full_size, &out, &fonts)),
        Some(Command::Serve {
            input,
            port,
            no_open,
            png,
            fonts,
        }) => serve_cmd(&input, port, no_open, !png, &fonts).map(|_| ExitCode::SUCCESS),
        Some(Command::Help { topic, spec }) => help_cmd(&topic, spec).map(|_| ExitCode::SUCCESS),
        None => run(cli).map(|_| ExitCode::SUCCESS),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}
