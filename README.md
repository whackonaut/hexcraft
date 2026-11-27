<p align="center">
  <img src="docs/images/hexcraft-logo.png" width="200" height="200" alt="Hexcraft logo: a purple wizard's hat with yellow stars">
</p>

<h1 align="center">Hexcraft</h1>

<p align="center">
  <b>An image editor with a curse on it.</b><br>
  Layers, masks, adjustment layers, layer styles, type, vectors, brushes and PSD files,<br>
  in a dark purple-and-gold native app written in Rust.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/built%20with-Rust-8f3cf5?style=flat-square&logo=rust">
  <img alt="Windows · macOS · Linux · Android" src="https://img.shields.io/badge/Windows%20%C2%B7%20macOS%20%C2%B7%20Linux%20%C2%B7%20Android-native-ffd60a?style=flat-square">
  <img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-211a2d?style=flat-square">
</p>

## The hex

Every bit of magic has a price. Hexcraft works differently from other editors on purpose:

- **Undo never runs out.** Ctrl+Z walks back every step, all the way to the start of the image.
  Ctrl+Y walks forward again, all the way to the present. Nothing is ever dropped from the
  history, so a long session costs memory.
- **It saves on its own.** Once a document has been saved to a file, Hexcraft saves it again in
  the background every three minutes, without asking and without interrupting you.

## Features

- Layers, groups, masks, clipping, blend modes and adjustment layers
- Layer styles, type, vector shapes and paths
- Brushes, healing, clone stamp, dodge and burn, and the usual painting tools
- Opens and saves PSD/PSB, PNG, JPEG, TIFF, WebP and more
- A dark theme in the hat's purple and yellow
- Android build: the full desktop interface on a phone or tablet. Touch works as the mouse, and
  a Bluetooth keyboard gets the same shortcuts as on Windows.

## Building

Install Rust (the version is pinned in `rust-toolchain.toml`), then:

```sh
cargo run --release -p photocraft
```

See `docs/development.md` for platform libraries and details, and `packaging/android/README.md`
for the Android APK.

## License

MIT OR Apache-2.0, at your option (`LICENSE-MIT`, `LICENSE-APACHE`). Hexcraft is a fork of
PhotoCraft; the original copyright notices are kept in the license files and `NOTICE`.
