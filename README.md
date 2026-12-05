# wiki

A Rust CLI to read Wikipedia, It's FOSS, and wikiHow

![wiki in a terminal](preview.png)

## Why this exists

Reading an article should not cost a browser tab and a page of layout. This
tool fetches a source, reduces it to text, and prints it with the terminal width
as the only formatting decision.

## How it works

The query is joined from the arguments, URL-encoded, and sent to the selected
source. Wikipedia is queried through its API with `generator=search`,
`prop=extracts`, and `explaintext=1`. The intro is requested with `exintro=1`,
and `--full` asks for the complete article. It's FOSS is searched through its
Ghost content API: the index is downloaded, scored locally, and the best post is
fetched as plain text. wikiHow is loaded in a local headless Chromium or Chrome
because the site blocks plain automated requests, then reduced to its intro,
steps, tips, and warnings. `--full`, `--lang`, `--search`, `--sections`,
`--section`, and `--discover` apply only to Wikipedia; It's FOSS and wikiHow
return their best matching article.

Text prints immediately by default. `--pager` uses `$PAGER`, or less when it is
unset, and `--slow` prints at 1200 characters per minute, one character every
`60000 / 1200` milliseconds. The two flags are mutually exclusive, and
`--pager` needs a terminal: it exits 2 when stdout is a pipe.

`--speak` reads the article text aloud through a local Piper voice
(`en_GB-jenny_dioco-medium` by default). It runs in the foreground, so Ctrl-C
stops the voice, and it rejects `--pager`, `--slow`, `--json`, `--search`, and
`--sections`. It speaks English only, so a Wikipedia language other than `en`
exits 2.

`--search` lists matching Wikipedia articles with a one-line extract and URL
instead of opening the first hit; `--limit` sets how many, from 1 to 50. A
Wikipedia article URL works as the query, so a link from a browser can be
pasted as is, and the language comes from the URL. `--sections` lists the
headings of an article, and `--section NAME` prints one of them.

`--discover` prints today's featured Wikipedia article plus the day's most-read
titles and historical events, for when there is no query in mind.

Responses are cached under `$XDG_CACHE_HOME/wiki` (or the platform cache
directory) for an hour; `--no-cache` fetches fresh data.

Lines wrap to `COLUMNS`, or 80 when it is unset. Most shells keep `COLUMNS` as a
private variable instead of exporting it, so pass it explicitly, as in
`COLUMNS=100 wiki serendipity`. `--no-wrap` keeps prose as authored. `--json` returns the source, query, language,
title, text, and URL for scripts. TLS is handled by `rustls`, with a 10-second
connect timeout, a 60-second overall timeout, and a 16 MiB response cap.

## Usage

```text
wiki [OPTIONS] <QUERY>...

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
      --pager          Page output through $PAGER, or less
      --slow           Print output at 1200 characters per minute
      --no-wrap        Do not wrap prose to the terminal width
      --speak          Read the article aloud with Piper
      --no-cache       Fetch fresh responses instead of using the cache
  -h, --help           Print help
  -V, --version        Print version
```

```bash
wiki rust programming language
wiki --search rust
wiki --sections "history of the bicycle"
wiki --section history "history of the bicycle"
wiki --discover
wiki 'https://en.wikipedia.org/wiki/Rust_(programming_language)'
wiki --slow alan turing
wiki --speak alan turing
wiki --full history of the bicycle
wiki --lang tr kedi
wiki --source itsfoss linux mint
wiki --json --full history of the bicycle
COLUMNS=100 wiki serendipity
```

## Config

`~/.config/wiki/config.toml`

```toml
source = "wikipedia"
lang = "en"

# Set to false to keep prose on one line.
# wrap = false
```

## Installation

**Requirements:** Rust 1.88+, `git`,
[Piper 1.9+ with an English voice](https://github.com/batusaribay/tools#speech-setup)
for `--speak`, and Chromium or Chrome for `--source wikihow`.

```bash
cargo install --git https://github.com/batusaribay/wiki.git --locked
```

## License

This project is licensed under the [MIT License](LICENSE).
