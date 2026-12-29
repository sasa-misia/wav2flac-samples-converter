<img src="assets/icon.png" alt="" width="96">

# wav2flac

Turns your WAV and AIFF samples into FLAC **without losing a single byte**, tidies up the rest of the
folder, and can put everything back as it was.

- **Safe**: each FLAC must give back the original file, byte by byte, before the original is touched.
- **Nothing is lost**: loop points, markers and every other piece of metadata go into the FLAC and
  come back with it.
- **A preview first**: you see what will happen, then you decide. One click undoes a whole run.
- **Ready to use**: one file for Windows or Linux, no ffmpeg and nothing else to install. The one for macOS is
  added after the others and nobody has tried it by hand on a Mac yet.

On 280 real samples it saved 44% of the space of the files it converted.

## Use it

1. Download the file for your system from the
   [latest release](https://github.com/sasa-misia/wav2flac-samples-converter/releases/latest).
   On Windows, the one with `gui` in its name opens a window and the other is for the terminal; on macOS
   and Linux one archive holds both.
2. Open it, choose the folder of your samples and look at the preview.
3. Press **Start**.

From the terminal:

```bash
wav2flac "D:/Samples"            # only the preview
wav2flac "D:/Samples" --apply    # do it
wav2flac undo "D:/Samples"       # put everything back
```

The first time, Windows and macOS may warn you that the program is not signed: see the
[user guide](docs/user-guide.md#the-first-time-you-open-it).

## Learn more

| I want to… | Read |
| --- | --- |
| Use every option, go back to WAV, understand the report | [User guide](docs/user-guide.md) |
| Know how it works and why it is safe | [How it works](docs/how-it-works.md) |
| Change the code | [Contributing](CONTRIBUTING.md) |
| See what changed | [Changelog](CHANGELOG.md) |

Free to use, change and share: [MIT licence](LICENSE).

If you like it, let me know, or have a look at my studio:
[2Musicians Studio](https://2musicians-studio.com/). Cheers ✌🏻
