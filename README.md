# regex-lens

A regular expression engine written from scratch in Rust, with a page that teaches regex from
zero, puts any pattern into plain words, and draws the machine as it reads your text. The time a search takes grows with the length of the text,
never exponentially, whatever the pattern.

![The page in the middle of a search: the text runs across the top, each way of matching is a line, and the set of live states is a numbered box](docs/pictures/page.png)

## Run it

You need Rust 1.85 or later. The tests need the latest stable Rust.

```sh
cargo install --path crates/cli       # installs the `lens` command
lens -n 'fn \w+_iter' crates/core/src # search files, like grep
lens explain '(\w+)@(\w+)\.com' 'mail ada@lovelace.com now'
```

`explain` prints the pattern as a tree, the machine it compiles to, and the run:

```text
  text         mail ada@lovelace.com now┤
  first match       ^^^^^^^^^^^^^^^^

  1 \w         1111111112333333332222
  4 @           2222 222 44444444 333
  6 \w                  111111111
  9 \.                   22222222
  10 c                           1
  11 o                            1
  12 m                             1
  13 match                          *

  DFA state    0111101112333333334567
  DFA move     ++..++..++++...+.+++++
```

The digits are the ways of matching that are still open, 1 being preferred. `+` is a DFA
move that had to be worked out, `.` one that was already in the table.

The page is a folder of static files that needs no server code. Serve it with anything:

```sh
python3 -m http.server -d web
```

It has three tabs:

- **Learn** is Regex 101 in 13 short lessons. Each has a guess to make before the answer, and
  most have a pattern to change until it finds the right thing.
- **Explain** takes any pattern and says what each piece means, what it found, and how to write
  it in TypeScript.
- **Watch it run** draws the search letter by letter. It also has a race: your browser's own
  `RegExp` against this engine on `(a+)+$`, timed on your device.

<img src="docs/pictures/page-phone.png" width="300" alt="The Learn tab on a phone: a small pattern, a guess between three answers, and the matches marked in the text">

As a library:

```rust
use regex_lens::Regex;

let date = Regex::new(r"(?<year>\d{4})-(\d\d)").unwrap();
let slots = date.captures(b"due 2026-12").unwrap();
assert_eq!(&slots[..4], &[Some(4), Some(11), Some(4), Some(8)]);
```

## How it's tested

| Against | Result | Command |
| --- | --- | --- |
| The Rust `regex` crate's own test suite | 763 pass, 0 fail, 444 skipped | `cargo run --release -p proof -- suite` |
| The `regex` crate on random patterns and texts, 60 s | 403,529 patterns compared on 3,877,489 texts, 0 differences | `cargo run --release -p proof -- fuzz --seconds 60 --seed 3 --threads 4` |
| The `regex` crate's Unicode 16 tables | all 1,112,064 characters the same | `cargo test -p regex-lens --test unicode_tables` |
| GNU `grep` | 26 patterns with 16 sets of options, same output | `cargo test -p regex-lens-cli` |
| The page in Chromium, at desktop and phone size | 223 checks pass | `node web/tests/page.mjs` |

Each skipped test is counted under a reason: most need syntax this engine turns down, sets
of patterns, or a kind of search it doesn't have. The fuzzer sets aside texts where the two
are known to differ. With broken UTF-8, the byte version of the `regex` crate can match an
empty string inside a character, and finds `\b` after a stray byte that follows a letter.

How far the fuzzer gets in 60 seconds depends on the machine. It tried 584,234 patterns in that
run. The rest were turned down by both engines, or use syntax only the `regex` crate has.

The page test needs a browser. Before the first run:

```sh
cd web/tests && npm install && npx playwright-core install chromium
```

### Patterns that hang other engines

`(a+)+$` on a row of `a`s and a `!`, on a 2.1 GHz Xeon. `proof hang` runs this and five more.

| Length | regex-lens | Python 3.13 `re` | Node 22 `RegExp` | Perl 5.38 |
| ---: | ---: | ---: | ---: | ---: |
| 15 | 0.6 µs | 2.5 ms | 2.6 ms | 12 µs |
| 20 | 0.5 µs | 83 ms | 77 ms | 48 µs |
| 25 | 0.5 µs | over 2 s | over 2 s | 13 µs |
| 10,000 | 6.0 µs | | | 570 ms |
| 100,000 | 54 µs | | | over 2 s |

Perl has shortcuts that save it on some of these patterns until the text is long. All six,
with every length tried, are in [docs/hang.json](docs/hang.json).

### Speed on ordinary patterns

Finding every match in 10 MB, in MB per second (`proof speed --megabytes 10`). The `regex` crate is
usually well ahead, most of all on plain words, where it skips through the text with vector
instructions. This engine looks at every byte.

| Looking for | Pattern | regex-lens | `regex` crate | Python `re` |
| --- | --- | ---: | ---: | ---: |
| a word | `timeout` | 450 | 13,153 | 805 |
| a word that isn't there | `zeppelin` | 1,119 | 26,512 | 3,030 |
| any of four words | `timeout\|refused\|denied\|expired` | 339 | 3,567 | 106 |
| a word in any case | `(?i)warning` | 709 | 5,048 | 169 |
| words ending in ing | `\b\w+ing\b` | 265 | 51 | 39 |
| every word | `\w+` | 90 | 157 | 30 |
| date | `\d{4}-\d{2}-\d{2}` | 568 | 2,611 | 92 |
| date, by parts | `(\d{4})-(\d{2})-(\d{2})` | 312 | 2,560 | 84 |
| IP address | `\b\d{1,3}(?:\.\d{1,3}){3}\b` | 316 | 265 | 54 |
| e-mail address | `[\w.+-]+@[\w-]+\.[a-z]{2,}` | 312 | 6,245 | 24 |
| web address | `https?://[^\s"]+` | 546 | 5,198 | 947 |
| quoted text | `"[^"\n]*"` | 1,004 | 9,669 | 1,923 |
| lines with ERROR | `(?m)^.*ERROR.*$` | 879 | 550 | 191 |

## How it's put together

```mermaid
flowchart LR
    pattern([pattern]) --> parser --> compile
    compile -- "machine, forwards and backwards" --> dfa
    compile -- "machine" --> pike
    text([text]) --> dfa
    dfa -- "where a match starts and ends" --> regex
    pike -- "what each group matched" --> regex
    regex --> lens[lens command]
    regex --> page
```

- **parser** reads the pattern into a tree with flags already applied.
- **compile** turns the tree into a small nondeterministic machine (Thompson, 1968).
- **dfa** runs the machine fast. Each set of states it meets becomes one numbered state in a
  table, built only when the text leads there. The table has a memory limit.
- **pike** runs the same machine with one thread per way of matching, and works out the groups.

A search runs the DFA forwards to find where the match ends, then runs the reversed pattern
backwards to find where it starts, then lets `pike` fill in the groups. [docs/DESIGN.md](docs/DESIGN.md)
has the interfaces between the parts and the papers followed.

## What it doesn't do

- Backreferences and lookaround. They don't fit in this kind of machine.
- `\p{...}` classes, `(?x)`, `(?R)`, `(?-u)` and half word boundaries. The error says so.
- Search for many patterns at once, or replace text.
- Skip ahead to a literal the pattern needs.
- Finding one match takes time proportional to text times pattern, and working out its groups up
  to that times the number of groups. Finding *every* match can take that once per match, which
  adds up on patterns like `.*[^A-Z]|[A-Z]`.
- Patterns that would need more than 50,000 states or very large tables are refused. The page
  stops at 1,000 states.
- `lens` reads each file into memory, and piped input to its end before it prints, so it can't
  follow a growing log.

## Licence

MIT. The files in `crates/proof/testdata/rust-regex` come from the Rust `regex` crate under
its own licences, and the fonts in `web/fonts` are under the SIL Open Font License.

Built by Cameron Pool with Claude.
