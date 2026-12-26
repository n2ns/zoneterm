# Synchronized update buffers and printable text

This directory contains the library source, original manifest, README and
licenses from vte 0.15.0 on crates.io (commit
3b3da71c34cc1256c7e20981cf03f8eb95e08ffc). The archive SHA-256 is
`a5924018406ce0063cd67f8e008104968b74b563ee1b85dde3ed1f7cb87d3dbd`.

In src/ansi.rs, plain terminal output no longer reserves
2 MiB per parser. Synchronized updates allocate on first payload, grow
in powers of two starting at 4 KiB, and reuse the allocation across frames.
The byte limit, timeout, and handling of partial escape sequences are unchanged.

In engine/src/lib.rs, the parser passes printable ASCII prefixes of at least eight
bytes to Perform::print_ascii. The ANSI handler forwards them to input_ascii
and remembers the last character for REP. Both traits default to the original
per-character callbacks. When a UTF-8 codepoint spans two reads, the parser
consumes only the bytes of the emitted character. The application test
`utf8_chunk_boundaries_preserve_intervening_ascii` checks every split point.

Run the library tests with the ansi feature when evaluating an upstream
replacement, including sync_buffer_is_lazy_and_reused.

The optional private OSC callbacks preserve raw ASCII separators and stream
order with titles, even during synchronized updates. The handler selects
codes and byte limits. Only BEL and complete ST terminate valid records.
Records can contain UTF-8, because the Command Prompt reports its folder as it is.
Run the application tests in engine/src/ai/protocol.rs when replacing this parser.
