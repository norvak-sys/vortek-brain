# vortek-brain

The conversation core of [VORTEK](https://github.com/norvak-sys/vortek), a local-first voice assistant from the NORVAK project. The crate and binary are still called `ferrum-jarvis`.

**Status: source preview.** Source only: no executables and no models.

## What it does

- Decides whether a German utterance is conversation, a request for a local measurement or inventory value, or unclear, and asks back when it is unclear
- Streams answers from a local model (Ollama) with GPU use and CPU fallback
- Reads signed hardware telemetry from [NORVAK Core](https://github.com/norvak-sys/norvak-core), read only

The code still names an older online mode in its routing; the network client for it is not part of this repository, so nothing is sent.

Recognizing a request never grants permission to measure, act or send data. Intent recognition uses word rules; it does not cover every phrasing.

## Build and test (Windows)

```powershell
cargo build --release --locked
cargo test --locked -- --test-threads=1
```

Tested with Rust 1.100.1 on Windows 11. Stop any running VORTEK first; some tests use a single-instance lock. Running needs a local Ollama model named `ferrum-qwen:4b`, which is not published.

`native/worker.cpp` is an optional helper that loads a llama.cpp build at run time; llama.cpp is not included.

## About this snapshot

Published without the private development history. Personal names and machine paths were replaced by placeholders (`Robin`, `USERNAME`); internal reports, local tooling and the legacy online provider client are not included. It is a development source state, not byte identical to any signed release. Comments and user-facing text are mostly German.

## License

MIT ([LICENSE](LICENSE)). Dependencies keep their own licenses. To report a security issue see [SECURITY.md](SECURITY.md).
