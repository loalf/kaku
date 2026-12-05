//! `kaku help`: one part of the format docs, the topics there are, or a
//! command's help.

use anyhow::{Result, bail};
use clap::CommandFactory;

use ::kaku::help::{self, Answer, Entry};

use super::args::Cli;

/// The word that gives the main command's help, with the rendering options.
const RENDER: &str = "render";

pub(crate) fn help_cmd(topic: &[String], spec: bool) -> Result<()> {
    let query = topic.join(" ");
    let query = query.trim();
    if query.is_empty() || query == "topics" {
        print(&if spec && query.is_empty() {
            format!(
                "The specification (docs/spec.md) by section; kaku help NUMBER prints one:\n\n{}",
                list(&help::spec_contents(), false)
            )
        } else {
            topic_list()
        });
        return Ok(());
    }
    if let Some(command) = command(query) {
        return command_help(&command);
    }
    match help::answer(query, spec) {
        Answer::Show(entries) => {
            let parts: Vec<String> = entries.iter().map(shown).collect();
            print(&format!("{}\n", parts.join("\n\n")));
        }
        Answer::Choose(entries) => {
            let size = entries.iter().map(Entry::size).sum();
            print(&format!(
                "'{query}' matches {} parts ({} together); ask for one:\n\n{}",
                entries.len(),
                kb(size),
                list(&entries, true)
            ));
        }
        Answer::Unknown { near, mentions } => bail!("{}", unknown(query, &near, &mentions)),
    }
    Ok(())
}

/// The command a query names: one of kaku's commands, or `render` for the
/// main one.
fn command(query: &str) -> Option<String> {
    if query == RENDER {
        return Some(RENDER.into());
    }
    Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .find(|name| name == query)
}

/// The command's help, as `kaku COMMAND --help` prints it, and the topic
/// about it.
fn command_help(command: &str) -> Result<()> {
    let args: &[&str] = if command == RENDER {
        &["kaku", "--help"]
    } else {
        &["kaku", command, "--help"]
    };
    match Cli::command().try_get_matches_from(args) {
        Err(e) if e.kind() == clap::error::ErrorKind::DisplayHelp => e.print()?,
        _ => bail!("no help for {command}"),
    }
    if let Some(topic) = help::for_command(command) {
        let entry = topic.entry();
        print(&format!(
            "\nMore: kaku help {}  ({}, {})\n",
            entry.key,
            entry.summary,
            kb(entry.size())
        ));
    }
    Ok(())
}

/// A topic or section as printed: the docs' text, and where to read more.
fn shown(entry: &Entry) -> String {
    let mut text = entry.text();
    if !entry.more.is_empty() {
        let titles: Vec<String> = entry
            .more
            .iter()
            .map(|s| s.title.replace('`', ""))
            .collect();
        let size = entry.more.iter().map(|s| s.text.len()).sum();
        text.push_str(&format!(
            "\n\nMore in spec.md ({}; {}): kaku help {} --spec",
            titles.join(", "),
            kb(size),
            entry.key
        ));
    }
    text
}

/// `kaku help`: the topics, what they cover and their sizes.
fn topic_list() -> String {
    format!(
        "The .kaku format docs, one part at a time. kaku help TOPIC prints the\n\
         guide's section (docs/kaku.md), or with --spec the specification's\n\
         (docs/spec.md):\n\n{}\n\
         Also: the words of any heading (kaku help board options), a section of\n\
         the specification by number (kaku help 10.3; kaku help --spec lists them),\n\
         or a command (kaku help lint; kaku help render for the main command).\n",
        list(&help::topics(false), true)
    )
}

/// One line per entry: what to type, its size, and its summary or heading.
fn list(entries: &[Entry], summaries: bool) -> String {
    let width = entries.iter().map(|e| e.key.len()).max().unwrap_or(0);
    let mut out = String::new();
    for e in entries {
        let what = if summaries {
            e.summary.clone()
        } else {
            // The heading without the number, which is the key.
            let title = e.parts[0].title.replace('`', "");
            title
                .split_once(' ')
                .map_or(title.clone(), |(_, rest)| rest.to_string())
        };
        out.push_str(&format!(
            "  {:width$}  {:>7}  {what}\n",
            e.key,
            kb(e.size())
        ));
    }
    out
}

/// What `kaku help` says to a query it doesn't know.
fn unknown(query: &str, near: &[Entry], mentions: &[Entry]) -> String {
    let mut out = format!("no help topic '{query}'");
    if near.is_empty() && mentions.is_empty() {
        let names: Vec<&str> = help::TOPICS.iter().map(|t| t.name).collect();
        out.push_str(&format!(
            ". The topics (kaku help says what each covers):\n  {}",
            names.join(", ")
        ));
        return out;
    }
    for (heading, entries) in [("Did you mean", near), ("Mentioned in", mentions)] {
        if !entries.is_empty() {
            out.push_str(&format!("\n{heading}:\n{}", list(entries, true)));
        }
    }
    out.trim_end().into()
}

/// A size in kilobytes, to one decimal.
fn kb(bytes: usize) -> String {
    format!("{:.1} KB", bytes as f64 / 1000.0)
}

fn print(text: &str) {
    use std::io::Write;
    // Stop quietly when the reader goes away (e.g. piped into `head`).
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::args::Command;
    use clap::Parser;

    #[test]
    fn help_takes_topic_words() {
        let cli = Cli::try_parse_from(["kaku", "help", "board", "options", "--spec"]).unwrap();
        let Some(Command::Help { topic, spec }) = cli.command else {
            panic!("not a help command");
        };
        assert_eq!(topic, ["board", "options"]);
        assert!(spec);
        let cli = Cli::try_parse_from(["kaku", "help"]).unwrap();
        assert!(matches!(cli.command, Some(Command::Help { topic, .. }) if topic.is_empty()));
    }

    #[test]
    fn commands_come_before_topics() {
        assert_eq!(command("lint").as_deref(), Some("lint"));
        assert_eq!(command("render").as_deref(), Some("render"));
        assert_eq!(command("variants"), None);
        // No topic is named like a command, nor found by its name, so
        // `kaku help COMMAND` never hides one.
        for c in Cli::command().get_subcommands() {
            let name = c.get_name();
            for t in help::TOPICS {
                assert_ne!(t.name, name);
                assert!(!t.aliases().contains(&name), "{}: alias {name}", t.name);
            }
        }
        // Every command a topic is about exists.
        for t in help::TOPICS {
            for c in t.commands() {
                assert!(command(c).is_some(), "{}: no command {c}", t.name);
            }
        }
    }

    #[test]
    fn unknown_queries_say_what_there_is() {
        let message = |q: &str| match help::answer(q, false) {
            Answer::Unknown { near, mentions } => unknown(q, &near, &mentions),
            other => panic!("{q}: {other:?}"),
        };
        let m = message("varaints");
        assert!(
            m.starts_with("no help topic 'varaints'\nDid you mean:\n  variants"),
            "{m}"
        );
        let m = message("xyzzy");
        assert!(m.contains("\n  example, lines, "), "{m}");
    }
}
