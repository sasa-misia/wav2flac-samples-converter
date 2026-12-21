# Contributing

## Set up

You need [Rust](https://rustup.rs) (the right version installs itself) and, on Windows, the C++ build
tools that its installer proposes.

```bash
cargo run -- "path/to/a/copy/of/samples"    # terminal program, preview only
cargo run --bin wav2flac-gui                # window
bash scripts/check.sh                       # format, lints, tests, agent files: must pass
```

You changed only manuals? `python scripts/agents.py check` is enough.

No Rust on the computer? Docker is enough for the check:

```bash
docker run --rm -v "${PWD}:/project" -w /project -e CARGO_TARGET_DIR=/tmp/target rust:1.100.1-bookworm bash scripts/check.sh
```

Try new code on a **copy** of your samples.

## How to change something

1. Read [How it works](docs/how-it-works.md): it says which module does what.
2. Write a test that fails. `tests/round_trip.rs` holds the promise of identical files,
   `tests/library.rs` runs on a whole folder, `src/classify.rs` has the recognition tests at its end.
3. Change the code. Extensions, folder names and limits are all in `src/parameters.rs`.
4. Add a line to *Unreleased* in the [changelog](CHANGELOG.md), and update the guide if users see a difference.
5. Open a pull request against `main`. GitHub runs the check on Windows, macOS and Linux.

### To recognise a new kind of preset

Take a real file and look at its first bytes. A signature goes to `from_signature` in `src/classify.rs`; an
extension to `BANKS` or `PRESETS`, the root of an XML to `PRESET_WORDS` in `src/parameters.rs`. Add the
test. If the extension is also used by other programs, prefer the content.

Commits follow [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `docs:`…).
Rules shared with AI assistants are in [AGENTS.md](AGENTS.md); releases in [Releasing](docs/releasing.md).
