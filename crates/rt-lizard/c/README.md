# Block compressors in C

Unchanged copies, each under its own `LICENSE` (BSD 2-Clause):

- `lz5/`: LZ5 1.5, by Yann Collet and Przemyslaw Skibinski, from `C/lz5` of
  <https://github.com/mcmilk/7-Zip-zstd> (commit f18acd22, 2026-12-19).
- `lizard/`: Lizard 2.2, by the same authors, from `lib` of <https://github.com/inikep/lizard>
  (commit 87e9a2a7, 2026-12-03); its entropy coder is zstd's. `rename.h` is ours.

Only the block compressors are used: the frames are written by this crate, and read by rpack.
