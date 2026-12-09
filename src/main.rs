mod cache;
mod config;
mod sources;

use std::env;
use std::io::{self, Write};
use std::process;
use std::thread::sleep;
use std::time::Duration;

use cache::Cache;
use sources::{Article, Discovery, Source, fetch};
use theme::{Role, Theme};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const DEFAULT_WIDTH: usize = 80;
const SLOW_CPM: u64 = 1200;
const DEFAULT_LIMIT: usize = 10;
const MAX_LIMIT: usize = 50;

struct Args {
    query: String,
    full: bool,
    lang: String,
    source: Source,
    json: bool,
    no_pager: bool,
    slow: bool,
    speak: bool,
    discover: bool,
    search: bool,
    limit: usize,
    sections: bool,
    section: Option<String>,
    no_cache: bool,
    no_wrap: bool,
}

fn usage(code: i32) -> ! {
    let text = "A Rust CLI to read Wikipedia

Usage: wiki [OPTIONS] <QUERY>...

Options:
  -s, --source <NAME>  Source: wikipedia, itsfoss, or wikihow (default: wikipedia)
  -f, --full           Print the whole Wikipedia article, not just the intro
  -l, --lang <CODE>    Wikipedia language code (default: en)
  -n, --limit <N>      Results for --search, 1-50 (default: 10)
      --search         List matching articles instead of reading the first
      --sections       List the section headings of an article
      --section <NAME> Print one section of an article
      --discover       Read today's featured Wikipedia article
      --json           Print the article as JSON
      --no-pager       Print to stdout instead of the pager
      --slow           Print output at 1200 characters per minute
      --no-wrap        Do not wrap prose to the terminal width
      --speak          Read the article aloud with Piper
      --no-cache       Fetch fresh responses instead of using the cache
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

fn parse_limit(value: &str) -> usize {
    match value.parse::<usize>() {
        Ok(limit) if (1..=MAX_LIMIT).contains(&limit) => limit,
        _ => {
            eprintln!("error: --limit must be an integer from 1 to {MAX_LIMIT}");
            usage(2);
        }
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
        no_pager: false,
        slow: false,
        speak: false,
        discover: false,
        search: false,
        limit: DEFAULT_LIMIT,
        sections: false,
        section: None,
        no_cache: false,
        no_wrap: false,
    };
    let mut words = Vec::new();
    let mut source_set = false;
    let mut lang_set = false;
    let mut limit_set = false;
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
            "--no-pager" => {
                reject_flag_value(&flag, &inline);
                args.no_pager = true;
            }
            "--slow" => {
                reject_flag_value(&flag, &inline);
                args.slow = true;
            }
            "--speak" => {
                reject_flag_value(&flag, &inline);
                args.speak = true;
            }
            "--discover" => {
                reject_flag_value(&flag, &inline);
                args.discover = true;
            }
            "--search" => {
                reject_flag_value(&flag, &inline);
                args.search = true;
            }
            "--sections" => {
                reject_flag_value(&flag, &inline);
                args.sections = true;
            }
            "--no-cache" => {
                reject_flag_value(&flag, &inline);
                args.no_cache = true;
            }
            "--no-wrap" => {
                reject_flag_value(&flag, &inline);
                args.no_wrap = true;
            }
            "-n" | "--limit" => {
                args.limit = parse_limit(&take_value("--limit"));
                limit_set = true;
            }
            "--section" => {
                let value = take_value("--section");
                if value.trim().is_empty() {
                    eprintln!("error: --section must not be empty");
                    usage(2);
                }
                args.section = Some(value);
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
    if args.query.trim().is_empty() && !args.discover {
        usage(2);
    }
    if args.discover && !args.query.trim().is_empty() {
        eprintln!("error: --discover takes no query");
        usage(2);
    }
    if args.json && (args.slow || args.speak) {
        eprintln!("error: --json cannot be combined with --slow or --speak");
        usage(2);
    }
    if args.speak && args.slow {
        eprintln!("error: --speak cannot be combined with --slow");
        usage(2);
    }
    if args.speak && (args.search || args.sections) {
        eprintln!("error: --speak cannot be combined with --search or --sections");
        usage(2);
    }
    if limit_set && !args.search {
        eprintln!("error: --limit only applies to --search");
        usage(2);
    }
    if args.sections && args.section.is_some() {
        eprintln!("error: --sections and --section are mutually exclusive");
        usage(2);
    }
    if args.discover && (args.search || args.sections || args.section.is_some()) {
        eprintln!("error: --discover cannot be combined with a query mode");
        usage(2);
    }
    if args.search && (args.sections || args.section.is_some()) {
        eprintln!("error: --search cannot be combined with --sections or --section");
        usage(2);
    }
    if args.search && args.full {
        eprintln!("error: --search cannot be combined with --full");
        usage(2);
    }
    let full_set = args.full;

    let config = config::load().unwrap_or_else(|error| {
        eprintln!("error: {error}");
        process::exit(1);
    });
    if config.wrap == Some(false) {
        args.no_wrap = true;
    }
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

    if args.source != Source::Wikipedia && lang_set {
        eprintln!("error: --lang only applies to Wikipedia");
        usage(2);
    }
    if args.source != Source::Wikipedia
        && (full_set || args.search || args.sections || args.section.is_some())
    {
        eprintln!("error: --full, --search, --sections, and --section only apply to Wikipedia");
        usage(2);
    }
    if args.discover && args.source != Source::Wikipedia {
        eprintln!(
            "error: --discover reads Wikipedia, not {}",
            args.source.name()
        );
        usage(2);
    }

    if args.sections || args.section.is_some() {
        args.full = true;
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

fn wrap_line(line: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![line.to_string()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut length = 0;

    for word in line.split_whitespace() {
        // A terminal column holds one cell, not one char: CJK and emoji take
        // two, combining marks none.
        let word_length = word.width();
        if length > 0 && length + 1 + word_length > width {
            lines.push(std::mem::take(&mut current));
            length = 0;
        }
        if word_length > width {
            if length > 0 {
                lines.push(std::mem::take(&mut current));
            }
            let mut chunk = String::new();
            let mut chunk_length = 0;
            for character in word.chars() {
                let character_width = character.width().unwrap_or(0);
                if chunk_length > 0 && chunk_length + character_width > width {
                    lines.push(std::mem::take(&mut chunk));
                    chunk_length = 0;
                }
                chunk.push(character);
                chunk_length += character_width;
            }
            current = chunk;
            length = chunk_length;
            continue;
        }
        if length > 0 {
            current.push(' ');
            length += 1;
        }
        current.push_str(word);
        length += word_length;
    }

    if length > 0 {
        lines.push(current);
    }
    lines
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim();
    let level = line
        .chars()
        .take_while(|character| *character == '=')
        .count();
    if level < 2 || line.len() < level * 2 {
        return None;
    }
    let closing = line
        .chars()
        .rev()
        .take_while(|character| *character == '=')
        .count();
    if closing != level {
        return None;
    }
    let inner = line[level..line.len() - level].trim();
    if inner.is_empty() {
        return None;
    }
    Some((level, inner))
}

fn write_line<W: Write + ?Sized>(
    out: &mut W,
    line: &str,
    delay: Option<Duration>,
) -> io::Result<()> {
    match delay {
        None => out.write_all(line.as_bytes()),
        Some(delay) => {
            for character in line.chars() {
                write!(out, "{character}")?;
                out.flush()?;
                sleep(delay);
            }
            Ok(())
        }
    }
}

fn render_text<W: Write + ?Sized>(
    out: &mut W,
    text: &str,
    theme: Theme,
    cpm: Option<u64>,
    width: usize,
) -> io::Result<()> {
    let delay = cpm.map(|cpm| Duration::from_millis((60_000 / cpm).max(1)));

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            writeln!(out)?;
            out.flush()?;
            continue;
        }

        if let Some((_, title)) = heading(line) {
            for wrapped in wrap_line(title, width) {
                writeln!(out, "{}", theme.paint(Role::Heading, &wrapped))?;
            }
            out.flush()?;
            continue;
        }

        for wrapped in wrap_line(line, width) {
            write_line(out, &wrapped, delay)?;
            writeln!(out)?;
        }
        out.flush()?;
    }
    Ok(())
}

fn render_article<W: Write + ?Sized>(
    out: &mut W,
    article: &Article,
    theme: Theme,
    cpm: Option<u64>,
    width: usize,
) -> io::Result<()> {
    for line in wrap_line(&sanitize(&article.title), width) {
        writeln!(out, "{}", theme.paint(Role::Heading, &line))?;
    }
    writeln!(out)?;
    render_text(out, &sanitize(&article.text), theme, cpm, width)
}

fn render_discovery<W: Write + ?Sized>(
    out: &mut W,
    discovery: &Discovery,
    theme: Theme,
    cpm: Option<u64>,
    width: usize,
) -> io::Result<()> {
    render_article(out, &discovery.article, theme, cpm, width)?;

    if !discovery.most_read.is_empty() {
        writeln!(out)?;
        writeln!(out, "{}", theme.paint(Role::Heading, "also today"))?;
        for title in &discovery.most_read {
            writeln!(out, "  {}", sanitize(title))?;
        }
    }
    if !discovery.did_you_know.is_empty() {
        writeln!(out)?;
        writeln!(out, "{}", theme.paint(Role::Heading, "did you know"))?;
        for fact in &discovery.did_you_know {
            for line in wrap_line(&sanitize(fact), width.saturating_sub(2)) {
                writeln!(out, "  {line}")?;
            }
        }
    }
    if !discovery.on_this_day.is_empty() {
        writeln!(out)?;
        writeln!(out, "{}", theme.paint(Role::Heading, "on this day"))?;
        for (year, event) in &discovery.on_this_day {
            for (index, line) in wrap_line(&sanitize(event), width.saturating_sub(8))
                .iter()
                .enumerate()
            {
                if index == 0 {
                    writeln!(out, "  {year}  {line}")?;
                } else {
                    writeln!(out, "         {line}")?;
                }
            }
        }
    }
    Ok(())
}

fn emit(args: &Args, render: impl Fn(&mut dyn Write, Theme, Option<u64>, usize) -> io::Result<()>) {
    let mode = output::Mode::resolve(args.no_pager, args.slow);
    let theme = if mode.decorated() {
        Theme::auto()
    } else {
        Theme::plain()
    };
    let width = if args.no_wrap { 0 } else { display_width() };

    let result = match mode {
        output::Mode::Pager => {
            let mut buffer = Vec::new();
            render(&mut buffer, theme, None, width).and_then(|()| {
                let text = String::from_utf8_lossy(&buffer);
                output::write(&text, mode)
            })
        }
        output::Mode::Stdout | output::Mode::Slow => {
            let stdout = io::stdout();
            let mut out = stdout.lock();
            let cpm = (mode == output::Mode::Slow).then_some(SLOW_CPM);
            render(&mut out, theme, cpm, width)
        }
    };

    finish_output(result);

    if args.speak {
        speak_article(&render);
    }
}

/// Speaks the text without terminal wrapping, so a visual line break does not
/// turn into a pause; Piper only pauses where the prose does.
fn speak_article(render: impl Fn(&mut dyn Write, Theme, Option<u64>, usize) -> io::Result<()>) {
    let mut buffer = Vec::new();
    if let Err(error) = render(&mut buffer, Theme::plain(), None, usize::MAX) {
        eprintln!("error: could not prepare the text for speech: {error}");
        process::exit(1);
    }
    if let Err(error) = speak::say(&String::from_utf8_lossy(&buffer)) {
        eprintln!("error: {error}");
        process::exit(1);
    }
}

fn emit_json(value: &serde_json::Value) {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let result = serde_json::to_writer_pretty(&mut out, value)
        .map_err(|error| match error.io_error_kind() {
            Some(kind) => io::Error::new(kind, error),
            None => io::Error::other(error),
        })
        .and_then(|()| writeln!(out));
    drop(out);
    finish_output(result);
}

fn language(args: &Args) -> Option<&str> {
    (args.source == Source::Wikipedia).then_some(args.lang.as_str())
}

fn finish_output(result: io::Result<()>) {
    if let Err(error) = result
        && error.kind() != io::ErrorKind::BrokenPipe
    {
        eprintln!("error: could not write output: {error}");
        process::exit(1);
    }
}

fn fail(message: String) -> ! {
    eprintln!("error: {message}");
    process::exit(1);
}

fn headings(text: &str) -> Vec<(usize, String)> {
    text.lines()
        .filter_map(|line| heading(line.trim()))
        .map(|(level, title)| (level, title.to_string()))
        .collect()
}

fn split_section(text: &str, name: &str) -> Result<(String, String), String> {
    let wanted = name.trim().to_lowercase();
    let mut heading_title = None;
    let mut level = 0;
    let mut body = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some((depth, title)) = heading(trimmed) {
            if heading_title.is_none() {
                if title.to_lowercase() == wanted {
                    heading_title = Some(title.to_string());
                    level = depth;
                }
                continue;
            }
            if depth <= level {
                break;
            }
        }
        if heading_title.is_some() {
            body.push(line);
        }
    }

    match heading_title {
        Some(title) => Ok((title, body.join("\n").trim().to_string())),
        None => Err(format!(
            "no section named \"{name}\"; try --sections to list them"
        )),
    }
}

fn main() {
    let mut args = parse_args();

    let mut exact_title = false;
    if args.source == Source::Wikipedia
        && let Some((lang, title)) = sources::wikipedia_url_target(&args.query)
    {
        args.lang = lang;
        args.query = title;
        exact_title = true;
    }

    // One English voice reading another language is noise, so refuse early.
    if args.speak && args.source == Source::Wikipedia && args.lang != "en" {
        eprintln!(
            "error: --speak only speaks English, but the language is '{}'",
            args.lang
        );
        usage(2);
    }

    let cache = Cache::from_env(!args.no_cache);

    if args.discover {
        match sources::discover(&args.lang, args.full, &cache) {
            Ok(discovery) => {
                if args.json {
                    let value = serde_json::json!({
                        "source": "discover",
                        "date": discovery.date,
                        "language": args.lang,
                        "title": discovery.article.title,
                        "text": discovery.article.text,
                        "url": discovery.article.url,
                        "most_read": discovery.most_read,
                        "did_you_know": discovery.did_you_know,
                        "on_this_day": discovery.on_this_day.iter().map(|(year, text)| {
                            serde_json::json!({"year": year, "text": text})
                        }).collect::<Vec<_>>(),
                    });
                    emit_json(&value);
                } else {
                    emit(&args, |out, theme, cpm, width| {
                        render_discovery(out, &discovery, theme, cpm, width)
                    });
                }
            }
            Err(message) => fail(message),
        }
        return;
    }

    if args.search {
        match sources::search(&args.query, &args.lang, args.limit, &cache) {
            Ok(hits) => {
                if args.json {
                    let results: Vec<_> = hits
                        .iter()
                        .map(|hit| {
                            serde_json::json!({
                                "title": hit.title,
                                "description": hit.description,
                                "url": hit.url,
                            })
                        })
                        .collect();
                    let value = serde_json::json!({
                        "source": "wikipedia",
                        "query": args.query,
                        "language": args.lang,
                        "results": results,
                    });
                    emit_json(&value);
                } else {
                    emit(&args, |out, _, _, width| {
                        for (index, hit) in hits.iter().enumerate() {
                            writeln!(out, "{}. {}", index + 1, sanitize(&hit.title))?;
                            if !hit.description.is_empty() {
                                for line in
                                    wrap_line(&sanitize(&hit.description), width.saturating_sub(3))
                                {
                                    writeln!(out, "   {line}")?;
                                }
                            }
                            if !hit.url.is_empty() {
                                writeln!(out, "   {}", sanitize(&hit.url))?;
                            }
                        }
                        Ok(())
                    });
                }
            }
            Err(message) => fail(message),
        }
        return;
    }

    let article = match if exact_title {
        sources::article_by_title(&args.lang, &args.query, args.full, &cache)
    } else {
        fetch(args.source, &args.query, &args.lang, args.full, &cache)
    } {
        Ok(article) => article,
        Err(message) => fail(message),
    };

    if args.sections {
        let sections = headings(&article.text);
        if args.json {
            let value = serde_json::json!({
                "source": args.source.name(),
                "query": args.query,
                "language": language(&args),
                "title": article.title,
                "url": article.url,
                "sections": sections.iter().map(|(level, title)| {
                    serde_json::json!({"level": level, "title": title})
                }).collect::<Vec<_>>(),
            });
            emit_json(&value);
        } else {
            emit(&args, |out, theme, _, _| {
                writeln!(
                    out,
                    "{}",
                    theme.paint(Role::Heading, &sanitize(&article.title))
                )?;
                writeln!(out)?;
                for (level, title) in &sections {
                    writeln!(
                        out,
                        "{}{}",
                        "  ".repeat(level.saturating_sub(2)),
                        sanitize(title)
                    )?;
                }
                Ok(())
            });
        }
        return;
    }

    if let Some(name) = &args.section {
        let (title, text) = match split_section(&article.text, name) {
            Ok(section) => section,
            Err(message) => fail(message),
        };
        let section = Article {
            title,
            text,
            url: article.url.clone(),
        };
        if args.json {
            let value = serde_json::json!({
                "source": args.source.name(),
                "query": args.query,
                "language": language(&args),
                "title": article.title,
                "section": section.title,
                "text": section.text,
                "url": section.url,
            });
            emit_json(&value);
        } else {
            emit(&args, |out, theme, cpm, width| {
                render_article(out, &section, theme, cpm, width)
            });
        }
        return;
    }

    if args.json {
        let value = serde_json::json!({
            "source": args.source.name(),
            "query": args.query,
            "language": language(&args),
            "title": article.title,
            "text": article.text,
            "url": article.url,
        });
        emit_json(&value);
        return;
    }

    emit(&args, |out, theme, cpm, width| {
        render_article(out, &article, theme, cpm, width)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_control_characters_but_keeps_newlines() {
        assert_eq!(sanitize("a\u{1b}[31mred\nnext\ttab"), "a [31mred\nnext tab");
    }

    #[test]
    fn wraps_text_and_hard_breaks_long_words() {
        assert_eq!(wrap_line("one two three", 7), vec!["one two", "three"]);
        assert_eq!(wrap_line("abcdefgh", 4), vec!["abcd", "efgh"]);
        assert_eq!(wrap_line("", 10), Vec::<String>::new());
        assert_eq!(
            wrap_line("one two three", 0),
            vec!["one two three".to_string()]
        );
    }

    #[test]
    fn wraps_by_terminal_cells_not_chars() {
        // Each CJK character occupies two columns, so a width of four holds two
        // of them, not four.
        assert_eq!(wrap_line("你好世界", 4), vec!["你好", "世界"]);
        assert_eq!(wrap_line("你好 世界", 4), vec!["你好", "世界"]);
        assert_eq!(wrap_line("ab 你好", 4), vec!["ab", "你好"]);
        assert_eq!(wrap_line("你好你好", 3), vec!["你", "好", "你", "好"]);
        // Combining marks add no width.
        assert_eq!(wrap_line("e\u{301}x", 3), vec!["e\u{301}x"]);
    }

    #[test]
    fn detects_wiki_headings() {
        assert_eq!(heading("== History =="), Some((2, "History")));
        assert_eq!(heading("=== Early ===  "), Some((3, "Early")));
        assert_eq!(heading("= ="), None);
        assert_eq!(heading("not a heading"), None);
        assert_eq!(heading("== =="), None);
        assert_eq!(heading("=="), None);
        assert_eq!(heading("==="), None);
    }

    #[test]
    fn prints_paragraphs_and_propagates_success() {
        let mut output = Vec::new();
        render_text(
            &mut output,
            "one two\n\n== Head ==\nthree",
            Theme::plain(),
            None,
            80,
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "one two\n\nHead\nthree\n"
        );
    }

    #[test]
    fn slow_reading_matches_plain_output() {
        let mut plain = Vec::new();
        render_text(&mut plain, "one two\n\nthree", Theme::plain(), None, 80).unwrap();
        let mut slow = Vec::new();
        render_text(
            &mut slow,
            "one two\n\nthree",
            Theme::plain(),
            Some(100_000),
            80,
        )
        .unwrap();
        assert_eq!(plain, slow);
    }

    #[test]
    fn extracts_sections() {
        let text = "Intro\n\n== History ==\nOld\n\n=== 1900s ===\nOlder\n\n== See also ==\nLinks";
        let (title, body) = split_section(text, "history").unwrap();
        assert_eq!(title, "History");
        assert_eq!(body, "Old\n\n=== 1900s ===\nOlder");
        assert!(split_section(text, "missing").is_err());
    }

    #[test]
    fn lists_headings_in_order() {
        let text = "== A ==\n=== B ===\n== C ==";
        assert_eq!(
            headings(text),
            vec![
                (2, "A".to_string()),
                (3, "B".to_string()),
                (2, "C".to_string())
            ]
        );
    }

    #[test]
    fn broken_pipes_are_not_output_errors() {
        finish_output(Err(io::Error::new(io::ErrorKind::BrokenPipe, "closed")));
    }
}
