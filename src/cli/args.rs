//! The command line: commands, options and their checks.

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};

use ::kaku::export::Format;
use ::kaku::geom::Rect;
use ::kaku::{open, picture, view};

/// Longest side, in pixels, of a preview (`--preview`, and `check`).
pub(crate) const DEFAULT_PREVIEW: u32 = 800;

#[derive(Parser, Debug)]
#[command(
    name = "kaku",
    version,
    about = "Render .kaku drawings (or one of their boards) to PNG, JPEG, WebP, PDF or SVG, check them for mistakes, and take them to Penpot and Figma. Renders .penpot files too",
    after_help = "Examples:\n  \
        kaku drawing.kaku                       (writes drawing.png)\n  \
        kaku drawing.kaku -e hero.png -s 2\n  \
        kaku drawing.kaku --list\n  \
        kaku drawing.kaku -n \"Login screen\" -e login.pdf\n  \
        kaku drawing.kaku --around Board/Logo -s 4 -e logo.png  (zoom in on a layer)\n  \
        kaku lint drawing.kaku\n  \
        kaku check drawing.kaku -e drawing.png  (lint, then a preview if clean)\n  \
        kaku check drawing.kaku --diff          (also: what changed since the last image)\n  \
        kaku describe drawing.kaku              (the drawing as text: boxes, gaps, contrast)\n  \
        kaku handoff drawing.kaku               (its screens' notes and interactions, to build them)\n  \
        kaku stats drawing.kaku                 (how it is built: tokens, components, layouts)\n  \
        kaku token drawing.kaku                 (its design tokens; --set NAME=VALUE changes one)\n  \
        kaku serve drawing.kaku                 (a live preview in the browser)\n  \
        kaku build drawing.kaku -o drawing.penpot  (a Penpot file)\n  \
        kaku figma drawing.kaku                 (for the Figma plugin in figma/)\n  \
        kaku design.penpot -e design.png        (.penpot files render too)\n  \
        kaku help layout                        (one part of the format docs; kaku help lists them)",
    // `kaku help` is ours: the format docs by topic, and still the help of
    // a command (`kaku help lint`).
    disable_help_subcommand = true,
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,

    /// Input .kaku drawing or .penpot file; `-` reads it from standard
    /// input.
    #[arg(
        value_name = "INPUT",
        required_unless_present = "input_flag",
        conflicts_with = "input_flag"
    )]
    pub(crate) input: Option<PathBuf>,

    /// Input .kaku drawing or .penpot file (alternative to the positional
    /// argument).
    #[arg(short = 'i', long = "in", value_name = "PATH")]
    pub(crate) input_flag: Option<PathBuf>,

    #[command(flatten)]
    pub(crate) out: OutputArgs,

    /// List the pages and boards in the file (with their ids), and its
    /// themes, and exit.
    #[arg(short = 'l', long = "list")]
    pub(crate) list: bool,

    #[command(flatten)]
    pub(crate) stdin: StdinArgs,

    #[command(flatten)]
    pub(crate) fonts: FontArgs,
}

/// How to read an input given as `-` (standard input).
#[derive(Args, Debug, Clone, Default)]
pub(crate) struct StdinArgs {
    /// With input `-`: the file the text on standard input stands for. Its
    /// directory is where images and imports are looked up, its name labels
    /// findings and names the drawing, and its extension says whether it is
    /// a .kaku drawing (without it, the content decides).
    #[arg(long = "stdin-filename", value_name = "PATH")]
    pub(crate) stdin_filename: Option<PathBuf>,
}

/// How `lint` prints its findings.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LintFormat {
    /// `file:line: level: layer: message` lines and a summary.
    Text,
    /// One JSON object with the findings and the counts.
    Json,
}

/// How `handoff` prints what the drawing says.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HandoffFormat {
    /// Markdown, screen by screen.
    Markdown,
    /// One JSON object: flows, pages and their screens, components.
    Json,
}

/// How `stats` prints its counts.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatsFormat {
    /// A few lines for people.
    Text,
    /// One JSON object with every count.
    Json,
}

/// How `token` prints the tokens, or the change --set plans.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokensFormat {
    /// One line per token: its type, its value as written and resolved, and
    /// where it is written. With --set: the line changed, before and after.
    Text,
    /// One JSON object: the themes, and each token with its value in each
    /// theme, the lines that define it and the pages that use it. With
    /// --set: the change (file, line, UTF-16 columns, text).
    Json,
}

/// How `fonts` prints the fonts.
#[derive(clap::ValueEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FontsFormat {
    /// A line per place kaku looks: the font folders' families, how many
    /// Google Fonts and system families there are.
    Text,
    /// One JSON object: each place's families and their weights.
    Json,
}

/// Which part of the file to render, and how to write it.
#[derive(Args, Debug, Clone)]
pub(crate) struct OutputArgs {
    /// Output file, or `-` for standard output. Defaults to the input name
    /// with the format's extension, in the current directory.
    #[arg(
        short = 'e',
        long = "export",
        visible_alias = "out",
        short_alias = 'o',
        value_name = "PATH"
    )]
    pub(crate) export: Option<PathBuf>,

    /// Output format. Defaults to the --export file extension, or png.
    #[arg(short = 't', long = "export-type", value_enum, value_name = "TYPE")]
    pub(crate) export_type: Option<Format>,

    /// Scale factor (2 = twice the size in pixels).
    #[arg(
        short = 's',
        long = "export-scale",
        default_value_t = 1.0,
        value_name = "N"
    )]
    pub(crate) export_scale: f64,

    /// Node or page to export, by id, exact name or layer path (`Board/Group/Layer`, as lint prints it). Default: the first page with content.
    #[arg(short = 'n', long = "export-node", value_name = "ID|NAME|PATH")]
    pub(crate) export_node: Option<String>,

    /// Export this page (id or name), or restrict --export-node name lookups to it.
    #[arg(short = 'p', long = "page", value_name = "ID|NAME")]
    pub(crate) page: Option<String>,

    /// Background color (e.g. "#ffffff") or "none". Page exports default to the
    /// page's canvas color; node exports default to transparent.
    #[arg(short = 'b', long = "background", value_name = "COLOR|none")]
    pub(crate) background: Option<String>,

    /// Preview: fit the image within PX pixels on its longest side
    /// (default 800) and compress PNGs fast. For a quick, cheap look;
    /// PDF and SVG are not affected.
    #[arg(
        long = "preview",
        value_name = "PX",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "800",
        value_parser = clap::value_parser!(u32).range(16..)
    )]
    pub(crate) preview: Option<u32>,

    /// SVG output: draw text as outlines, so it looks the same where its
    /// fonts are not installed. The text can then no longer be selected.
    #[arg(long = "outline-text")]
    pub(crate) outline_text: bool,

    /// Render only this area, in canvas coordinates (the ones .kaku files and
    /// lint use), e.g. 120,40,200x80. The rest of the design stays in place
    /// around it.
    #[arg(
        long = "crop",
        value_name = "X,Y,WxH",
        value_parser = view::parse_crop,
        allow_hyphen_values = true,
        conflicts_with = "around"
    )]
    pub(crate) crop: Option<Rect>,

    /// Render only the area around a layer (id, path as lint prints it such
    /// as Board/Group/Layer, or a unique name), with --pad around it.
    #[arg(long = "around", value_name = "LAYER")]
    pub(crate) around: Option<String>,

    /// Margin around the --around layer, in canvas units.
    #[arg(
        long = "pad",
        value_name = "N",
        default_value_t = 24.0,
        requires = "around"
    )]
    pub(crate) pad: f64,

    /// Compare with an earlier image of the same view (default: the output
    /// file, read before it is overwritten). Prints the changed areas and the
    /// layers there, and writes them, before | after, to <output>.diff.png.
    #[arg(
        long = "diff",
        value_name = "OLD",
        num_args = 0..=1,
        require_equals = true
    )]
    pub(crate) diff: Option<Option<PathBuf>>,

    /// Also write where each visible layer is in the image, and the .kaku
    /// line it came from, as JSON (`-` for standard output). For editors
    /// that map a click on the image to the source.
    #[arg(long = "layers", value_name = "PATH")]
    pub(crate) layers: Option<PathBuf>,
}

impl OutputArgs {
    /// The format asked for: --export-type, else the --export file's
    /// extension, else PNG.
    pub(crate) fn format(&self) -> Format {
        self.export_type
            .or_else(|| self.export.as_deref().and_then(Format::from_path))
            .unwrap_or(Format::Png)
    }

    /// What to draw, as these options say, with `preview` in place of
    /// --preview.
    pub(crate) fn picture(&self, preview: Option<u32>) -> picture::Options {
        picture::Options {
            format: self.format(),
            scale: self.export_scale,
            preview,
            page: self.page.clone(),
            node: self.export_node.clone(),
            background: self.background.clone(),
            crop: self.crop,
            around: self.around.clone(),
            pad: self.pad,
            outline_text: self.outline_text,
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        if !(self.export_scale.is_finite() && self.export_scale > 0.0) {
            bail!("--export-scale must be a positive number");
        }
        if !(self.pad.is_finite() && self.pad >= 0.0) {
            bail!("--pad must be zero or more");
        }
        Ok(())
    }
}

#[derive(Args, Debug, Clone)]
pub(crate) struct FontArgs {
    /// Extra directory with font files (searched before downloading), besides
    /// the `fonts` folder found next to the drawing. Repeatable.
    #[arg(long = "fonts-dir", value_name = "DIR")]
    pub(crate) fonts_dir: Vec<PathBuf>,

    /// Never download fonts; use only the font folders, the cache and system fonts.
    #[arg(long = "no-font-download")]
    pub(crate) no_font_download: bool,

    /// Print progress information.
    #[arg(short = 'v', long = "verbose")]
    pub(crate) verbose: bool,

    /// For .kaku drawings with design tokens: apply this theme instead of the
    /// active one (it replaces the active theme of its group). Repeatable.
    #[arg(long = "theme", value_name = "NAME")]
    pub(crate) theme: Vec<String>,

    /// For .kaku drawings with design tokens: use this value for a token
    /// instead of the one written, e.g. `--token color.brand=#0F766E`. Name
    /// the set to change only its value (`Dark:color.bg=#000000`), and the
    /// part of a typography token (`type.h1/size=48`). Repeatable.
    #[arg(long = "token", value_name = "[SET:]NAME[/PART]=VALUE", value_parser = parse_token)]
    pub(crate) token: Vec<::kaku::kaku::tokens::Override>,
}

/// Where to find fonts, without the token options: for `fonts`, which
/// doesn't draw.
#[derive(Args, Debug, Clone)]
pub(crate) struct FontDirArgs {
    /// Extra directory with font files (searched before downloading), besides
    /// the `fonts` folder found next to the drawing. Repeatable.
    #[arg(long = "fonts-dir", value_name = "DIR")]
    pub(crate) fonts_dir: Vec<PathBuf>,

    /// Never download fonts; use only the font folders, the cache and system fonts.
    #[arg(long = "no-font-download")]
    pub(crate) no_font_download: bool,

    /// Print progress information.
    #[arg(short = 'v', long = "verbose")]
    pub(crate) verbose: bool,
}

impl FontDirArgs {
    /// The same options, with no themes or tokens.
    pub(crate) fn font_args(&self) -> FontArgs {
        FontArgs {
            fonts_dir: self.fonts_dir.clone(),
            no_font_download: self.no_font_download,
            verbose: self.verbose,
            theme: Vec::new(),
            token: Vec::new(),
        }
    }
}

fn parse_token(s: &str) -> std::result::Result<::kaku::kaku::tokens::Override, String> {
    ::kaku::kaku::tokens::Override::parse(s)
}

impl FontArgs {
    /// How to open the input, as these options say.
    pub(crate) fn open_options(&self) -> open::Options {
        open::Options {
            themes: self.theme.clone(),
            fonts_dirs: self.fonts_dir.clone(),
            download: !self.no_font_download,
            verbose: self.verbose,
            tokens: self.token.clone(),
        }
    }

    pub(crate) fn check(&self) -> Result<()> {
        for dir in &self.fonts_dir {
            if !dir.is_dir() {
                bail!("--fonts-dir {} is not a directory", dir.display());
            }
        }
        Ok(())
    }
}

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// Compile a .kaku drawing into a .penpot file, to open in Penpot.
    Build {
        /// The .kaku drawing, or `-` for standard input.
        input: PathBuf,
        /// Output .penpot file, or `-` for standard output. Defaults to the
        /// input name, in the current directory.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        output: Option<PathBuf>,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Write a .kaku drawing (or a .penpot file) as JSON for the kaku Figma
    /// plugin, which turns it into Figma layers (see figma/README.md).
    Figma {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Output file, or `-` for standard output. Defaults to
        /// <input name>.figma.json, in the current directory.
        #[arg(short = 'o', long = "out", value_name = "PATH")]
        output: Option<PathBuf>,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Check a .kaku drawing (or a .penpot file) for likely mistakes.
    Lint {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Exit with status 1 on warnings too, not only on errors.
        #[arg(long)]
        strict: bool,
        /// Leave out hints (near-miss alignment, duplicate names).
        #[arg(long = "no-hints")]
        no_hints: bool,
        /// Output format.
        #[arg(long, value_enum, default_value_t = LintFormat::Text)]
        format: LintFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Describe a drawing as text: every layer's box in its board's
    /// coordinates, measured text, colours and contrast, what it sits on and
    /// its distances to that shape's edges and to its neighbours. Answers
    /// most "how does it look" questions without rendering an image.
    Describe {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Only this page (id or name).
        #[arg(short = 'p', long = "page", value_name = "ID|NAME")]
        page: Option<String>,
        /// Only this layer and what is inside it: an id, a path as lint
        /// prints it (Board/Group/Layer) or a unique name. A page's id or
        /// name (without --page) describes that whole page.
        #[arg(short = 'n', long = "node", value_name = "LAYER|PAGE")]
        node: Option<String>,
        /// Show only this many levels below the boards (or the --node).
        #[arg(long, value_name = "N")]
        depth: Option<usize>,
        /// Also draw a map of each board, COLS characters wide (default 60):
        /// one character per cell for the top-most shape there.
        #[arg(
            long,
            value_name = "COLS",
            num_args = 0..=1,
            require_equals = true,
            default_missing_value = "60",
            value_parser = clap::value_parser!(u16).range(8..=400)
        )]
        map: Option<u16>,
        /// Leave out the legend at the top.
        #[arg(long = "no-legend")]
        no_legend: bool,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// What a .kaku drawing's note, on and when lines say, screen by
    /// screen: what each screen is for, which lines lead to it, what its
    /// parts do and where they lead, the flows and where they start, and
    /// what its components do. The spec to read before building the
    /// screens; `describe` gives their geometry.
    Handoff {
        /// The .kaku drawing, or `-` for standard input.
        input: PathBuf,
        /// Only this page, or this top-level board (`Page/Board` when two
        /// pages have one with that name), and the components it uses.
        #[arg(short = 'n', long = "node", value_name = "BOARD|PAGE")]
        node: Option<String>,
        /// Output format.
        #[arg(long, value_enum, default_value_t = HandoffFormat::Markdown)]
        format: HandoffFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Count how a .kaku drawing is built: shapes by kind; colours from
    /// tokens, the palette or written out; tokens, sets and themes;
    /// components, their copies and variants; boards with and without
    /// layout=; texts with a style or their own font options; and the
    /// pages and their boards, with sizes.
    Stats {
        /// The .kaku drawing, or `-` for standard input.
        input: PathBuf,
        /// Output format.
        #[arg(long, value_enum, default_value_t = StatsFormat::Text)]
        format: StatsFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// List a .kaku drawing's design tokens: their values in the theme
    /// shown (--theme) and in each theme, and the lines that define them.
    /// With --set, change one token's value where it is written, in the
    /// drawing or the file it imports it from, after checking it in every
    /// theme: printed as the change to make, or made with --write.
    Token {
        /// The .kaku drawing, or `-` for standard input.
        input: PathBuf,
        /// The value to give a token: `[SET:]NAME[/PART]=VALUE` (the set
        /// when several define it; the part of a typography token).
        #[arg(long = "set", value_name = "[SET:]NAME[/PART]=VALUE", value_parser = parse_token)]
        set: Option<::kaku::kaku::tokens::Override>,
        /// With --set: write the change to the file, instead of printing it.
        #[arg(long, requires = "set")]
        write: bool,
        /// Output format of the list, or of the change --set plans.
        #[arg(long, value_enum, default_value_t = TokensFormat::Text)]
        format: TokensFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// List the fonts a drawing could use, in the order kaku looks for a
    /// family: its font folders, Google Fonts (the catalogue, kept for a
    /// day), then this computer's. With --sample, a font file of a family
    /// for a picker to show its name in; with --copy, a Google family's
    /// files copied into the drawing's fonts folder, so it travels with it.
    Fonts {
        /// The drawing (only its folder matters), or `-` with --stdin-filename.
        input: PathBuf,
        /// Write a font file of FAMILY, its regular face, that has at least
        /// the letters of its name.
        #[arg(long, value_name = "FAMILY", conflicts_with = "copy")]
        sample: Option<String>,
        /// Copy FAMILY from Google Fonts (or kaku's cache) into the fonts folder.
        #[arg(long, value_name = "FAMILY")]
        copy: Option<String>,
        /// Where to write the list or the sample.
        #[arg(short = 'o', long = "out", value_name = "PATH", default_value = "-")]
        out: PathBuf,
        /// Output format of the list.
        #[arg(long, value_enum, default_value_t = FontsFormat::Text)]
        format: FontsFormat,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontDirArgs,
    },
    /// Lint a drawing and, only if it has no errors, render a preview of it
    /// (800 px on the longest side): the review loop in one step.
    Check {
        /// The .kaku drawing or .penpot file, or `-` for standard input.
        input: PathBuf,
        /// Treat warnings as failures too: exit with status 1 and don't render.
        #[arg(long)]
        strict: bool,
        /// Leave out hints (near-miss alignment, duplicate names).
        #[arg(long = "no-hints")]
        no_hints: bool,
        /// Render at full size (--export-scale) instead of a preview.
        #[arg(long = "full-size", conflicts_with = "preview")]
        full_size: bool,
        #[command(flatten)]
        out: OutputArgs,
        #[command(flatten)]
        stdin: StdinArgs,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Show a drawing in the browser, redrawn whenever its file is saved:
    /// the VS Code extension's preview, for any editor. Pick its page or
    /// board and theme, point at a layer to see its path (right-click it
    /// for its .kaku line), and see lint's findings.
    Serve {
        /// The .kaku drawing or .penpot file.
        input: PathBuf,
        /// Port to listen on, on 127.0.0.1. Default: any free one.
        #[arg(long, value_name = "N", default_value_t = 0, hide_default_value = true)]
        port: u16,
        /// Don't open the browser; only print the address.
        #[arg(long = "no-open")]
        no_open: bool,
        /// Send the page the drawing as a PNG kaku draws, instead of an SVG
        /// for the browser to draw: slower to redraw, and sharp when zoomed
        /// in only once kaku has drawn that part again, but exactly as
        /// kaku's exports look.
        #[arg(long)]
        png: bool,
        #[command(flatten)]
        fonts: FontArgs,
    },
    /// Print one part of the .kaku format docs (`kaku help` lists the
    /// topics), or a command's help (`kaku help lint`).
    Help {
        /// A topic (`variants`), words of a heading (`board options`), a
        /// section number of the specification (`10.3`), or a command.
        #[arg(value_name = "TOPIC")]
        topic: Vec<String>,
        /// Print the specification's sections instead of the guide's
        /// (without a topic: list them).
        #[arg(long)]
        spec: bool,
    },
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::cli::input::is_dash;

    #[test]
    fn stdin_and_stdout_options() {
        let cli = Cli::try_parse_from([
            "kaku",
            "lint",
            "-",
            "--stdin-filename",
            "d/a.kaku",
            "--format",
            "json",
        ])
        .unwrap();
        let Some(Command::Lint {
            input,
            stdin,
            format,
            ..
        }) = cli.command
        else {
            panic!("not a lint command");
        };
        assert!(is_dash(&input));
        assert_eq!(stdin.stdin_filename.as_deref(), Some(Path::new("d/a.kaku")));
        assert_eq!(format, LintFormat::Json);
        // `-` is taken as the input and as the output, not as a flag.
        let cli = Cli::try_parse_from(["kaku", "-", "-e", "-", "-t", "svg"]).unwrap();
        assert!(cli.input.as_deref().is_some_and(is_dash));
        assert!(cli.out.export.as_deref().is_some_and(is_dash));
    }

    #[test]
    fn check_takes_output_options() {
        let cli = Cli::try_parse_from([
            "kaku",
            "check",
            "a.kaku",
            "-e",
            "a.png",
            "--preview=600",
            "--strict",
        ])
        .unwrap();
        let Some(Command::Check { out, strict, .. }) = cli.command else {
            panic!("not a check command");
        };
        assert_eq!(out.preview, Some(600));
        assert!(strict);
        // `--preview` takes its size only with `=`, so it never swallows the input.
        let cli = Cli::try_parse_from(["kaku", "--preview", "a.kaku"]).unwrap();
        assert_eq!(cli.out.preview, Some(DEFAULT_PREVIEW));
        assert_eq!(cli.input.as_deref(), Some(Path::new("a.kaku")));
        assert!(
            Cli::try_parse_from(["kaku", "check", "a.kaku", "--full-size", "--preview"]).is_err()
        );
    }
}
