# Izel Playground (WASM Browser REPL)

This directory contains the browser playground that runs the Izel frontend pipeline in WebAssembly.

## Components

- `wasm/`: Rust-to-WASM bridge module exposed to JavaScript.
- `index.html`, `main.js`, `styles.css`: browser REPL host UI.
- `pkg/`: generated wasm-bindgen browser package output (created by build scripts).

## Build

```bash
cd tools/playground
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --locked
npm run build:wasm
```

## Run Locally

```bash
cd tools/playground
npm run serve
```

Then open http://localhost:4173.

The Run action (or Cmd/Ctrl+Enter) executes directly in-browser via the WASM playground runtime (`wasm.run_playground`), which runs tokenization, parsing, lowering, typechecking, and AST interpretation locally with no server round-trip.

When serving locally with `npm run serve`, `server.js` also exposes a `POST /api/run` endpoint backed by `izel_driver --run` for optional native execution outside the default browser UI path.

The runtime path supports string literals, so `println("hello")` style examples execute end-to-end.
Escape sequences in string literals are normalized during codegen (for example `\n`, `\t`, `\x41`, `\u{1F600}`).
`eprintln("...")` output is emitted on stderr and shown in the runtime stderr section.

If you want frontend-only behavior, use:

```bash
cd tools/playground
npm run serve:static
```
