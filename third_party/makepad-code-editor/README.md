# makepad-code-editor

The `code_editor` crate of [Makepad](https://github.com/makepad/makepad) at the revision this
workspace pins (`1aa19396cc42763865deecbe8b5de2b5ddabc67a`, from `github.com/wyeworks/makepad`),
under its MIT license in `LICENSE`. The workspace `[patch]` in `Cargo.toml` builds it in place of
the git copy. Its dependency is the same pinned git crate.

The app shows the code blocks of messages with its `CodeView`.

Changes from upstream:

- `src/char.rs`: a wide character takes two cells of the editor's monospace grid
  (`CharExt::column_count`). Upstream gives every character one cell, so the CJK and emoji
  glyphs that the fallback fonts draw about twice as wide as a cell overlapped each other, and
  Chinese in a code block or a comment came out unreadable. Wide characters are Unicode's East
  Asian Wide and Fullwidth ones and the emoji drawn wide by default; ambiguous ones, such as
  arrows and box drawing, keep one cell, as the monospace font draws them. Tested in
  `arco_tests`; run with `cargo test -p makepad-code-editor --lib arco_tests`.
- `src/lib.rs` allows warnings and Clippy lints. Cargo shows them for a path dependency, where it
  caps them for the git copy.
- The copy leaves out `src/app.rs` and `src/test.rs`, which `src/lib.rs` does not build, and
  `TODO.md`. Line endings are LF, as in the upstream repository.
