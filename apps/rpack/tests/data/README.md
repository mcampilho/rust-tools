# Test archives

Small archives read by `src/archive/more_tests.rs`. Their contents (`text.txt`, `code.bin`, `docs/`) are
generated: `sources()` in that file makes the same bytes. They were written with NanaZip (7z, lz5, liz, lz4,
br, wim), Windows (`makecab`, `tar`, the disc image and compression APIs) and GNU `ar`.

`license1.ace`, `method1.arj`, `crunch.arc` and `default.zoo` come from the tests of
[unarc-rs](https://github.com/mkrueger/unarc-rs) (MIT or Apache-2.0) and hold its licence.

The `password*` ones were written with 7-Zip ZS; their password is `secret`.

The LZMS ones were compressed by Windows' own Compression API. `sets/` holds archives in several files:
the cabinets were made with `makecab`; `test_file.*` comes from the tests of unarc-rs too.

`zpaq/` was written with zpaq 7.15; the password of `password.zpaq` is `secret`.

`hfs.dmg` and `volumes.dmg` were made by a script written for this, from Apple's descriptions of the
formats, and checked with 7-Zip: none came from a Mac.
