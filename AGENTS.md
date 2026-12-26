# AGENTS.md — Instructions for AI Agents

AHPL is a language built for you (AI) to write. Before editing:

1. Read `docs/LANG_CARD.md` (one page, the whole language) and `docs/CARD.md`.
2. Use the cell-form syntax (v2): `op dst a b`, one instruction per line,
   `@fn n` to declare, `@main 0` as entry, indentation for blocks, `;` for comments.
3. Compile and test every change:
   ```bash
   cargo build --release
   ./target/release/ahpl check <file.ahpl>
   ./target/release/ahpl run   <file.ahpl>
   cargo test
   ```
4. For compiler changes, run `./scripts/bootstrap.sh` and confirm
   `bootstrap ok: ahplc2 and ahplc3 are byte-identical`.
5. Prefer small, explicit, straight-line code over clever abstractions.
   No macros, generics, hidden state, or implicit conversions exist by design.
6. When reporting errors, include the exact `line:col` from the compiler.

Targets: ARM64 macOS (Mach-O) and ARM64 bare-metal (`examples/os/ahpl.ahpl`).
The Rust stage0 compiler is the seed; `compiler/ahplc.ahpl` is the real compiler.

For an LLM-readable overview, see `llms.txt`.
