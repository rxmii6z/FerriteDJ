# Contributing to FerriteDJ

Thanks for your interest! Issues, ideas and pull requests are all welcome.

## Before you open a PR

1. Pick something from the [roadmap](ROADMAP.md) or an open issue, and say in
   the issue that you are working on it.
2. Keep changes focused: one feature or fix per pull request.
3. Make sure these pass locally:

   ```sh
   cargo fmt --all
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

## Ground rules for the audio engine

Code that runs on the audio thread (`Deck::render_add`, `Mixer::render`,
`Processor::process` and anything they call) must **never**:

- allocate or free memory,
- take a lock or block on a channel,
- do file or network I/O, or log.

Heavy work (decoding, analysis) belongs on background threads; results reach
the audio thread through `Command`s.

Engine logic should live in `ferrite-core` with unit tests that do not need a
sound card. The UI crate should stay a thin layer on top.

## License

By contributing, you agree that your contributions are dual-licensed under
MIT and Apache-2.0, like the rest of the project.
