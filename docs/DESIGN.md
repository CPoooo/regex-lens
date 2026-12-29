# How regex-lens is put together

```mermaid
flowchart LR
    pattern([pattern]) --> parser
    parser -- "Ast" --> compile
    unicode[unicode + charset] --> parser
    compile -- "Program (forward)" --> dfa
    compile -- "Program (reverse)" --> dfa
    compile -- "Program (forward)" --> pike
    text([text]) --> dfa
    dfa -- "where a match ends, then where it starts" --> regex
    pike -- "what each group matched" --> regex
    regex[Regex] --> cli[lens, the command]
    regex --> wasm
    dfa -. "DfaTrace" .-> wasm
    pike -. "PikeTrace" .-> wasm
    wasm -- "JSON" --> page
    regex --> proof
    others([Rust regex crate, its test suite, other engines]) --> proof
```

## The blocks

| Block | File | Owns | Judged by |
| --- | --- | --- | --- |
| Shared types | `ast` `charset` `unicode` `look` `alphabet` `input` `program` `trace` `error` | the seams below | exhaustive checks against the regex crate's Unicode tables |
| Parser | `parser` | syntax, flags, error messages | `contract_parser`, `regex-syntax` |
| Compiler | `compile` | tree to machine, both directions, size limit | `contract_compile`: the regex crate |
| NFA simulation | `pike` | captures, the NFA trace | `contract_pike`: the slow matcher in `testkit` |
| Lazy DFA | `dfa` | match ends, bounded memory, the DFA trace | `contract_dfa`: the slow matcher in `testkit` |
| Front door | `regex` | which engine answers, stepping from match to match | `proof` |
| Proof | `crates/proof` | differential fuzzing, the regex crate's suite, timing | finds planted bugs |
| Command | `crates/cli` | files, lines, colour, `explain` | `grep` |
| Page | `crates/wasm`, `web` | drawing the traces | a real browser |

## The seams

**`Ast`** has flags already applied. `(?i)k` arrives as a set of three characters
and `^` as the exact assertion it stands for, so nothing after the parser knows
that flags exist. Every node keeps the span of pattern it came from.

**`Program`** is a list of states: consume a character from a set, consume
anything, choose, assert, record a position, or match. It prints as text and the
text reads back, so the matchers can be tested on machines written by hand or
wired at random, without a parser or a compiler. Order in a `union` is
preference: that is the whole of the greedy and lazy story.

**`Alphabet`** comes with the program. It sorts characters into classes the
program can't tell apart, plus one class for a broken byte and one for the edge
of the text. Matchers only ever see class numbers.

**`Input`** reads text one symbol at a time in either direction, and splits
broken UTF-8 the same way both ways. Matches stay inside its span. Assertions
look past it.

**Searches** answer different questions. `dfa::search` says how far a match
reaches: forward for the leftmost, most preferred end, in reverse for the
furthest start. `pike::search` says where every group went. The DFA may give up;
the simulation never does.

**Traces** are recorded by the same code that searches. The page and `lens explain`
draw them and never decide for themselves what matches. A trace doesn't say which
thread a new one split from, so `web/run.js` reads that off the order states were
visited in.

## Rules that hold everywhere

- No recursion on the length of the text or on unchecked pattern depth.
- No `unsafe`, except to pass strings in and out of the WebAssembly module.
- Text is bytes. A byte that isn't valid UTF-8 matches no character set.
- Preference follows Perl: the leftmost match, then the first alternative that
  works. This is what the regex crate does too.
- One search takes time proportional to text length times program size, and finding
  the groups up to that times the number of groups. Finding *every* match can take
  that once per match.

## Followed

- Ken Thompson, "Regular Expression Search Algorithm", CACM 11(6), 1968.
- Rob Pike's virtual machine for captures, as described by Russ Cox in "Regular
  Expression Matching: the Virtual Machine Approach", 2009.
- Russ Cox, "Regular Expression Matching in the Wild", 2010, for running a
  reversed pattern to find where a match starts.
- Unicode 16.0.0, and UTS #18 for `\w`, `\d` and `\s`.
