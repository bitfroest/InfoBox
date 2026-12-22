# InfoBox

InfoBox is a small Windows desktop tool that shows file information for EXE and DLL files. It is written in Rust with [egui](https://github.com/emilk/egui). The user interface is in German.

## Features

- Accepts files and folders via drag & drop, or a folder via the file dialog
- Scans folders recursively for `.exe` and `.dll` files; individually dropped files of any type are accepted
- Lists file name, file version and size, sortable by each column
- Shows full path, file version, product version, size, MD5 hash and modification date of the selected file, each with a copy button
- Reads files in a background thread and shows the progress

Files without version information are shown with version `0`. The MD5 hash is meant for identifying files, not as a security check.

## Build

Building requires Windows and a current stable [Rust toolchain](https://rustup.rs/).

```
cargo build --release
```

The executable is written to `target/release/infobox.exe`. If no Windows resource compiler is available, the build still completes, but the executable has no embedded icon.

## License

InfoBox is released under the [MIT License](LICENSE).
