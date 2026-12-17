# makepad-draw

The `draw` crate of [Makepad](https://github.com/makepad/makepad) at the revision this workspace
pins (`1aa19396cc42763865deecbe8b5de2b5ddabc67a`, from `github.com/wyeworks/makepad`), under its
MIT license in `LICENSE`. The workspace `[patch]` in `Cargo.toml` builds it in place of the git
copy. Its dependencies are the same pinned git crates.

Changes from upstream:

- `src/text/rasterizer.rs`: every outline glyph is rasterized into a signed distance field of
  64 device pixels per em. Upstream uses 128 once text reaches 32 device pixels per em, which on
  phones is all body text. That made each new CJK glyph four times as expensive to rasterize on
  the UI thread, and filled the 4096² atlas after about 900 of them, when every glyph on screen
  had to be rasterized again. A field of 64 pixels per em still renders body text sharp, because
  it is sampled at a smaller size.
- `src/text/layouter.rs` breaks lines the CJK way: word bounds split every CJK character and
  punctuation mark apart, so upstream could start a line with "，" or end one with "（". Closing
  punctuation now joins the segment before it and opening punctuation the one after
  (`word_lens`), also when a word too wide for a line is cut between its graphemes
  (`grapheme_lens`); a glued run no line can hold is cut between its graphemes after all
  instead of running past the edge. Both are tested in `arco_tests`. Run with
  `cargo test -p makepad-draw --lib arco_tests`.
- `src/text/mod.rs` leaves out upstream's test module, which no longer compiles, so the tests
  above build.
- `src/text/font_atlas.rs` adds `FontAtlas::filled` and `FontAtlas::resets`, so the app can
  rasterize glyphs ahead without filling the atlas, and can tell when a reset dropped them.
- `src/lib.rs` allows warnings and Clippy lints. Cargo shows them for a path dependency, where it
  caps them for the git copy.
- The copy leaves out `src/text/builtins.rs`, which upstream no longer compiles and which embeds
  fonts from outside this crate. Line endings are LF, as in the upstream repository.

To move to another Makepad revision, copy its `draw/src` and `draw/Cargo.toml` here again, point
the dependencies at the new revision and reapply the changes above.
