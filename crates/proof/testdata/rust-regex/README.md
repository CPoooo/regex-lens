The `.toml` files here are the test suite of the Rust
[regex crate](https://github.com/rust-lang/regex), version 1.13.2, copied from
its `testdata` directory and unmodified. They are under that project's own
licences, `LICENSE-MIT` and `LICENSE-APACHE`.

`proof suite` runs them. `regex-lite.toml` describes a sibling crate that reads
`\d`, `\w` and `\s` as ASCII; the regex crate doesn't run it against itself, and
neither does `proof`.
