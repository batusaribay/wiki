# wiki

A Rust CLI to read Wikipedia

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
steps, tips, and warnings.

Text prints immediately by default. `--pager` opens it in less, `--editor` opens
it in `$EDITOR`, and `--slow` prints at 1200 characters per minute, one character
every `60000 / 1200` milliseconds. The three flags are mutually exclusive. Lines
wrap to `COLUMNS`, or 80 when it is unset. `--json` returns the source, query,
title, and extracted text for scripts. TLS is handled by `rustls`, with a
10-second connect timeout, a 60-second overall timeout, and a 16 MiB response
cap.

## Usage

```text
wiki [OPTIONS] <QUERY>...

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
```

```bash
wiki rust programming language
wiki --slow alan turing
wiki --full history of the bicycle
wiki --lang tr kedi
wiki --source itsfoss linux mint
wiki --json --full history of the bicycle
COLUMNS=100 wiki serendipity
```

## Notes

`--full` applies only to Wikipedia. It's FOSS and wikiHow return their best
matching article, and wikiHow requires Chromium or Chrome.

## Config

Optional. Reads `~/.config/wiki/config.toml` if present, or
`%APPDATA%\wiki\config.toml` on Windows. Flags override the file; defaults
apply otherwise.

```toml
source = "wikipedia"
lang = "en"
```

## Installation

**Requirements:** Rust 1.88+, `git`, and Chromium or Chrome for
`--source wikihow`.

```bash
cargo install --git https://github.com/batusaribay/wiki.git --locked
```

## License

This project is licensed under the [MIT License](LICENSE).
