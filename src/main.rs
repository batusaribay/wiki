mod config;
mod output;
mod sources;
mod theme;

use std::env;
use std::io::{self, Write};
use std::process;
use std::thread::sleep;
use std::time::Duration;

use sources::{Source, fetch};
use theme::{Role, Theme};

const DEFAULT_WIDTH: usize = 80;
const SLOW_CPM: u64 = 1200;

struct Args {
    query: String,
    full: bool,
    lang: String,
    source: Source,
    json: bool,
    pager: bool,
    editor: bool,
    slow: bool,
}

fn usage(code: i32) -> ! {
    let text = "A Rust CLI to read Wikipedia

Usage: wiki [OPTIONS] <QUERY>...

Options:
  -s, --source <NAME>  Source: wikipedia, itsfoss, or wikihow (default: wikipedia)
  -f, --full           Print the whole Wikipedia article, not just the intro
  -l, --lang <CODE>    Wikipedia language code (default: en)
      --json           Print the article as JSON
      --pager          Page output through less
      --editor         Open output in $EDITOR
      --slow           Print output at 1200 characters per minute
  -h, --help           Print help
  -V, --version        Print version
";

    if code == 0 {
        let mut stdout = io::stdout().lock();
        finish_output(write!(stdout, "{text}"));
    } else {
        let mut stderr = io::stderr().lock();
        let _ = write!(stderr, "{text}");
    }
    process::exit(code);
}

fn reject_flag_value(flag: &str, inline: &Option<String>) {
    if inline.is_some() {
        eprintln!("error: {flag} does not take a value");
        usage(2);
    }
}

fn parse_args() -> Args {
    let raw_args = match env::args_os()
        .skip(1)
        .map(|arg| arg.into_string())
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(args) => args,
        Err(_) => {
            eprintln!("error: arguments must be valid UTF-8");
            usage(2);
        }
    };
    if raw_args.is_empty() {
        usage(0);
    }
    let mut args = Args {
        query: String::new(),
        full: false,
        lang: "en".to_string(),
        source: Source::Wikipedia,
        json: false,
        pager: false,
        editor: false,
        slow: false,
    };
    let mut words = Vec::new();
    let mut source_set = false;
    let mut lang_set = false;
    let mut argv = raw_args.into_iter();

    while let Some(arg) = argv.next() {
        if arg == "--" {
            words.extend(argv);
            break;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with('-') => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };

        let mut take_value = |name: &str| -> String {
            inline.clone().unwrap_or_else(|| {
                argv.next().unwrap_or_else(|| {
                    eprintln!("error: {name} needs a value");
                    usage(2);
                })
            })
        };

        match flag.as_str() {
            "-h" | "--help" => {
                reject_flag_value(&flag, &inline);
                usage(0);
            }
            "-V" | "--version" => {
                reject_flag_value(&flag, &inline);
                finish_output(writeln!(io::stdout(), "wiki {}", env!("CARGO_PKG_VERSION")));
                process::exit(0);
            }
            "-f" | "--full" => {
                reject_flag_value(&flag, &inline);
                args.full = true;
            }
            "--json" => {
                reject_flag_value(&flag, &inline);
                args.json = true;
            }
            "--pager" => {
                reject_flag_value(&flag, &inline);
                args.pager = true;
            }
            "--editor" => {
                reject_flag_value(&flag, &inline);
                args.editor = true;
            }
            "--slow" => {
                reject_flag_value(&flag, &inline);
                args.slow = true;
            }
            "-s" | "--source" => {
                let value = take_value("--source");
                args.source = Source::parse(&value).unwrap_or_else(|| {
                    eprintln!("error: unknown source: {value}");
                    eprintln!("available sources: {}", Source::NAMES);
                    usage(2);
                });
                source_set = true;
            }
            "-l" | "--lang" => {
                args.lang = take_value("--lang").to_lowercase();
                lang_set = true;
                if let Err(error) = sources::validate_lang(&args.lang) {
                    eprintln!("error: {error}");
                    usage(2);
                }
            }
            _ if arg.starts_with('-') && arg != "-" => {
                eprintln!("error: unknown option: {arg}");
                usage(2);
            }
            _ => words.push(arg),
        }
    }

    args.query = words.join(" ");
    if args.query.trim().is_empty() {
        usage(2);
    }
    if [args.pager, args.editor, args.slow]
        .iter()
        .filter(|on| **on)
        .count()
        > 1
    {
        eprintln!("error: --pager, --editor, and --slow are mutually exclusive");
        usage(2);
    }
    if args.json && (args.pager || args.editor || args.slow) {
        eprintln!("error: --json cannot be combined with an output mode");
        usage(2);
    }

    let config = config::load().unwrap_or_else(|error| {
        eprintln!("error: {error}");
        process::exit(1);
    });
    if !source_set
        && let Some(source) = config.source().unwrap_or_else(|error| {
            eprintln!("error: {error}");
            process::exit(1);
        })
    {
        args.source = source;
    }
    if !lang_set && let Some(lang) = config.lang {
        let lang = lang.trim().to_lowercase();
        if let Err(error) = sources::validate_lang(&lang) {
            eprintln!("error: {error}");
            process::exit(1);
        }
        args.lang = lang;
    }
    args
}

fn sanitize(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character == '\n' {
                '\n'
            } else if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn display_width() -> usize {
    env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_WIDTH)
        .max(20)
}

fn wrap_paragraph(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

fn print_slowly<W: Write>(out: &mut W, text: &str, cpm: Option<u64>) -> io::Result<()> {
    let width = display_width();

    let per_character = cpm.map(|cpm| Duration::from_millis((60_000 / cpm).max(1)));
    let mut column = 0usize;

    for line in text.lines() {
        let line = line.trim();

        if line.is_empty() {
            writeln!(out)?;
            out.flush()?;
            column = 0;
            continue;
        }

        for word in line.split_whitespace() {
            let len = word.chars().count();

            if column > 0 && column + 1 + len > width {
                writeln!(out)?;
                column = 0;
            }

            let separator = if column > 0 { " " } else { "" };
            write!(out, "{separator}")?;
            column += separator.len() + len;

            for character in word.chars() {
                write!(out, "{character}")?;
                if let Some(delay) = per_character {
                    out.flush()?;
                    sleep(delay);
                }
            }
        }

        writeln!(out)?;
        out.flush()?;
        column = 0;
    }
    Ok(())
}

fn finish_output(result: io::Result<()>) {
    if let Err(error) = result
        && error.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("error: could not write output: {error}");
        process::exit(1);
    }
}

fn main() {
    let args = parse_args();

    match fetch(args.source, &args.query, &args.lang, args.full) {
        Ok(article) => {
            if args.json {
                let value = serde_json::json!({
                    "source": args.source.name(),
                    "query": args.query,
                    "language": if args.source == Source::Wikipedia { Some(&args.lang) } else { None },
                    "title": article.title,
                    "text": article.text,
                });
                let stdout = io::stdout();
                let mut out = stdout.lock();
                let result = serde_json::to_writer_pretty(&mut out, &value)
                    .map_err(|error| match error.io_error_kind() {
                        Some(kind) => io::Error::new(kind, error),
                        None => io::Error::other(error),
                    })
                    .and_then(|()| writeln!(out));
                drop(out);
                finish_output(result);
                return;
            }
            let mode = output::Mode::resolve(args.pager, args.editor, args.slow)
                .unwrap_or(output::Mode::Stdout);
            let theme = if mode.decorated() {
                Theme::from_env()
            } else {
                Theme::plain()
            };
            let result = (|| -> io::Result<()> {
                match mode {
                    output::Mode::Pager | output::Mode::Editor => {
                        let mut buffer = Vec::new();
                        for line in wrap_paragraph(&sanitize(&article.title), display_width()) {
                            writeln!(buffer, "{}", theme.paint(Role::Heading, &line))?;
                        }
                        writeln!(buffer)?;
                        print_slowly(&mut buffer, &sanitize(&article.text), None)?;
                        let text = String::from_utf8_lossy(&buffer);
                        output::write(&text, mode)
                    }
                    output::Mode::Stdout | output::Mode::Slow => {
                        let stdout = io::stdout();
                        let mut out = stdout.lock();
                        for line in wrap_paragraph(&sanitize(&article.title), display_width()) {
                            writeln!(out, "{}", theme.paint(Role::Heading, &line))?;
                        }
                        writeln!(out)?;
                        let cpm = (mode == output::Mode::Slow).then_some(SLOW_CPM);
                        print_slowly(&mut out, &sanitize(&article.text), cpm)
                    }
                }
            })();
            finish_output(result);
        }
        Err(message) => {
            eprintln!("error: {message}");
            process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_control_characters_but_keeps_newlines() {
        assert_eq!(sanitize("a\u{1b}[31mred\nnext\ttab"), "a [31mred\nnext tab");
    }

    #[test]
    fn prints_paragraphs_and_propagates_success() {
        let mut output = Vec::new();
        print_slowly(&mut output, "one two\n\nthree", None).unwrap();
        assert_eq!(String::from_utf8(output).unwrap(), "one two\n\nthree\n");
    }

    #[test]
    fn slow_reading_matches_plain_output() {
        let mut plain = Vec::new();
        print_slowly(&mut plain, "one two\n\nthree", None).unwrap();
        let mut slow = Vec::new();
        print_slowly(&mut slow, "one two\n\nthree", Some(100_000)).unwrap();
        assert_eq!(plain, slow);
    }

    #[test]
    fn broken_pipes_are_not_output_errors() {
        finish_output(Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed")));
    }
}
