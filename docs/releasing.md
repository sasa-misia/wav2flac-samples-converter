# Releasing

Versions follow [semantic versioning](https://semver.org): patch for fixes, minor for new features,
major when users must relearn something. Executables are never committed: `target/` holds what Cargo
builds, `dist/` the files ready to publish, and git ignores both.

## Before

1. Set the version in `Cargo.toml` and run `cargo check`, which updates `Cargo.lock`.
2. In `CHANGELOG.md` move *Unreleased* under `## [X.Y.Z] - YYYY-MM-DD`: it becomes the text of the release.
3. Merge the pull request.

## Way 1: GitHub builds everything

```bash
git switch main && git pull
git tag v2.0.0
git push origin v2.0.0
```

The [release workflow](../.github/workflows/release.yml) checks that the versions agree, builds for
Windows and Linux (x64 and arm64), and publishes the files with
their checksums and a proof of origin.

## Way 2: your computer builds Windows and Linux

It needs only Docker:

```bash
rm -rf dist    # or the files of the last release would be published again
docker build -f docker/release.Dockerfile --output dist .
bash scripts/release-notes.sh 2.0.0 > dist/notes.md
gh release create v2.0.0 dist/*.exe dist/*.tar.gz dist/THIRD_PARTY_LICENSES.txt dist/SHA256SUMS --target main --title v2.0.0 --notes-file dist/notes.md
```

The workflow sees that the release already exists and builds nothing. It does not build Linux arm64.

## macOS

The workflow builds it after the release is out, when GitHub finds a free Mac, and marks it *not tested on a Mac*.
When it finds none, use *Re-run failed jobs* on the page of that run, or a Mac with [Rust](https://rustup.rs) and
[gh](https://cli.github.com), which can also try it:

```bash
git switch --detach vX.Y.Z && rm -rf dist
bash scripts/check.sh                 # do not publish if it fails; it needs Python 3 too
bash scripts/package.sh macos         # Apple Silicon and Intel together
gh release download vX.Y.Z --pattern SHA256SUMS --dir dist    # remove its macOS line, if there is one
(cd dist && shasum -a 256 wav2flac-*-macos.tar.gz >> SHA256SUMS)
gh release upload vX.Y.Z dist/wav2flac-*-macos.tar.gz dist/SHA256SUMS --clobber
```

## Files

| File | For |
| --- | --- |
| `wav2flac-X.Y.Z-windows-x64.exe`, `wav2flac-gui-X.Y.Z-windows-x64.exe` | Windows, terminal and window |
| `wav2flac-X.Y.Z-macos.tar.gz` | macOS 11 or later: the terminal program and the app. Added after the others |
| `wav2flac-X.Y.Z-linux-x64.tar.gz`, `…-linux-arm64.tar.gz` | Linux, terminal and window |
| `THIRD_PARTY_LICENSES.txt` | Licences of the crates and fonts inside the programs; the `.tar.gz` files hold a copy |
| `SHA256SUMS` | Checksums of all of them |

## The icon

Drawn by hand, with fewer strokes at small sizes: change the drawings together, never shrink the large one.

| File in `assets/` | For |
| --- | --- |
| `icon.ico` | Windows programs, 16 to 256 pixels, three levels of detail |
| `icon-mid.png` | Window and taskbar on Windows and Linux; the top of the page on every system |
| `icon.png` | README, the Dock while the macOS app runs, and the empty page on every system |
| `icon.icns` | macOS app in the Finder: the images of `icon.ico` from 32 pixels up, and `icon.png` |

Linux on Wayland takes the icon from an installed `.desktop` file, which a program in a single file does not have.

## Licences of others

`scripts/package.sh` writes `THIRD_PARTY_LICENSES.txt` from `Cargo.lock` with `scripts/licenses.py`: nothing to do by hand.
It does not cover the Rust standard library, musl and the MinGW runtime. Crates used only to build or to test are
not in it, but their licences are checked too. Always publish it with the `.exe` files. The check fails when:

- a crate has a licence outside `ALLOWED` in `scripts/licenses.py`: read the licence, then add it or change crate;
- a crate comes without its licence text: copy it from its repository to `licenses/`, with the address in the first
  line (`Project: …`) and the commit it comes from;
- a file of `licenses/` is no longer needed: remove it.

Why not `cargo-about`: [decision 0002](decisions/0002-third-party-licences.md).
