# Install, uninstall, and disk cleanup

This document covers:

1. what was installed for `pixel-alarm`,
2. how to build and install it,
3. how to uninstall it,
4. how to reclaim the disk space used while developing it.

All commands assume the project is at:

```sh
PROJECT="$HOME/Projects/_My-projects/Larj-Project/AAlarm/pixel-alarm"
cd "$PROJECT"
```

## TL;DR — reclaim the space now

If you only want your disk space back and do not need the build artifacts:

```sh
cd "$PROJECT"

# Remove debug/release build artifacts (the big one).
cargo clean

# Remove temporary test files created during development.
rm -rf /tmp/opencode

# Optional: remove downloaded Rust crate sources.
# Skip this if you have other Rust projects or want offline builds.
rm -rf "$HOME/.cargo/registry"

df -h /
```

If you want to keep using the application after deleting the build directory,
install it first:

```sh
cd "$PROJECT"
PREFIX="$HOME/.local" ./packaging/install.sh
cargo clean
```

Then launch `~/.local/bin/pixel-alarm`.

Measured on this machine, that reclaims roughly **7.4 GB**:

| Item | Path | Size |
| --- | --- | ---: |
| Debug + release build artifacts | `pixel-alarm/target` | 6.8 GB |
| Downloaded crate sources/cache | `~/.cargo/registry` | 615 MB |
| Temporary test files | `/tmp/opencode` | 17 MB |

Your free space went from **137.2 GB to 129.7 GB**, a difference of **7.5 GB**. The project’s `target/` directory plus Cargo’s downloaded crate cache account for almost all of it.

## What was installed for this project?

`pixel-alarm` is not a distro package. There is no `apt remove pixel-alarm`.
It is built from source and, if installed, copied into place by
`packaging/install.sh`.

### System packages (apt)

**No apt packages were installed for this project on this machine.**
`/var/log/apt/history.log` shows the last package operations on 27 November
before the project was created; no `apt install` was run for `pixel-alarm`.

The build used the Rust toolchain and system runtime libraries that were already present. Because the ALSA development headers were missing, a temporary `pkg-config` shim was created under `/tmp/opencode/alsa` instead of installing `libasound2-dev`. That shim is removed with:

```sh
rm -rf /tmp/opencode
```

The project dynamically links normal system runtime libraries such as `libasound.so.2`, X11, Wayland, `libxkbcommon` and Mesa. **Do not remove those**; other desktop applications need them.

The packages listed in the README (`libasound2-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libx11-dev`, `libgl1-mesa-dev`) are only needed to build from source on a fresh machine. If you installed them specifically for this project and no longer build Rust GUI/audio applications, you can remove them with apt:

```sh
sudo apt remove libasound2-dev libxkbcommon-dev libwayland-dev \
    libx11-dev libgl1-mesa-dev
sudo apt autoremove
```

Check that no other project needs them first. They were **not** installed here.

### Rust toolchain

The Rust toolchain lives in:

```text
~/.rustup         1.5 GB
~/.cargo/bin       21 MB
```

On this machine `~/.rustup` was created on **22 November**, before this project started on **27 November**, so it is probably not part of the 7.5 GB difference. Keep it if you use Rust for anything else.

If you installed Rust only for this project and do not need it at all:

```sh
rustup self uninstall
```

That removes the toolchains and Cargo binaries. It does not necessarily remove `~/.cargo/registry`; delete that separately if you want the last 615 MB.

### Cargo crate cache

Cargo downloaded the project’s dependencies into:

```text
~/.cargo/registry/src      524 MB
~/.cargo/registry/cache     63 MB
~/.cargo/registry/index     29 MB
~/.cargo/registry          615 MB total
```

This cache is shared by all Rust projects. Removing it is safe, but the next `cargo build` will download the crates again. If you want to keep offline builds, leave it alone.

### Project source and assets

The source, README, screenshots, font and sounds are only about **780 KB**:

```sh
du -sh --exclude=target "$PROJECT"
# 780K
```

Deleting the source saves almost nothing compared with `target/`.

## Build from source

Prerequisites on a fresh Debian/Ubuntu machine:

```sh
sudo apt install build-essential pkg-config libasound2-dev \
    libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev
```

Build:

```sh
cd "$PROJECT"
cargo build --release --workspace
```

The binaries are written to:

```text
target/release/pixel-alarm
target/release/pixel-alarmd
target/release/pixel-ring
```

## Run without installing

```sh
cd "$PROJECT"
./target/release/pixel-alarmd &
./target/release/pixel-alarm
```

`pixel-ring` is started automatically by the daemon.

## Install the application

### User-local install (no sudo)

```sh
cd "$PROJECT"
PREFIX="$HOME/.local" ./packaging/install.sh
systemctl --user daemon-reload
systemctl --user enable --now pixel-alarmd
```

### System-wide install

```sh
cd "$PROJECT"
sudo ./packaging/install.sh
systemctl --user daemon-reload
systemctl --user enable --now pixel-alarmd
```

The installer copies:

- the three binaries,
- the built-in tones,
- the Silkscreen font and OFL license,
- the SVG icon,
- the desktop entry,
- the systemd user unit.

It does **not** copy `alarms.toml` or any personal settings.

## Uninstall the application

### 1. Stop and disable the daemon

```sh
systemctl --user disable --now pixel-alarmd 2>/dev/null || true
```

### 2. Remove installed files

For a system-wide install:

```sh
cd "$PROJECT"
sudo ./packaging/install.sh uninstall
```

For a user-local install:

```sh
cd "$PROJECT"
PREFIX="$HOME/.local" ./packaging/install.sh uninstall
```

The uninstaller removes the binaries, sounds, font, icon, desktop entry and
systemd unit. The three binaries total about 14 MB; the sounds, font and icon
add less than 300 KB. The uninstaller deliberately leaves your configuration
and custom tones.

### 3. Remove personal configuration (optional)

```sh
rm -rf "${XDG_CONFIG_HOME:-$HOME/.config}/pixel-alarm"
rm -rf "${XDG_DATA_HOME:-$HOME/.local/share}/pixel-alarm"
rm -f "${XDG_RUNTIME_DIR:-/tmp}/pixel-alarm.sock"
```

This deletes your alarms, settings and any custom tones. Back them up first if
you might reinstall.

### 4. Remove the build artifacts

```sh
cd "$PROJECT"
cargo clean
```

## Clean up disk space step by step

### Step 1 — remove build artifacts (about 6.8 GB)

```sh
cd "$PROJECT"
cargo clean
```

This removes `target/debug` (5.5 GB) and `target/release` (1.3 GB). It does not
touch the source code, `Cargo.toml`, `Cargo.lock`, assets, or your installed
application.

If you want to keep the release binaries before cleaning, copy them somewhere
first:

```sh
mkdir -p "$HOME/bin"
cp target/release/pixel-alarm \
   target/release/pixel-alarmd \
   target/release/pixel-ring \
   "$HOME/bin/"
```

Remember that a copied `pixel-alarm` still needs the assets/font/sounds unless
you use `packaging/install.sh`.

### Step 2 — remove temporary development files (about 17 MB)

```sh
rm -rf /tmp/opencode
```

This contains the temporary ALSA `pkg-config` shim, test screenshots, test
configs and the `DESTDIR` install test.

### Step 3 — remove the Cargo crate cache (about 615 MB, optional)

Only do this if you do not need offline builds and do not mind re-downloading
dependencies later:

```sh
rm -rf "$HOME/.cargo/registry"
```

If you have other Rust projects, this cache is shared. Leaving it in place does
not affect the installed application.

### Step 4 — remove the Rust toolchain (about 1.5 GB, optional)

Only if you do not use Rust at all:

```sh
rustup self uninstall
```

This was present before this project, so it is not required to recover the
7.5 GB difference.

### Other caches (optional, small)

Running the GUI and ring window may also populate Mesa’s shader cache:

```sh
rm -rf "$HOME/.cache/mesa_shader_cache"
```

On this machine that cache was about 116 MB. It is shared by other OpenGL
applications and is regenerated automatically, so this is safe but not needed
to recover the main 7.5 GB.

### Step 5 — remove the project itself (optional)

If you want to delete the source entirely:

```sh
rm -rf "$PROJECT"
```

Run `cargo clean` and uninstall the application first. Deleting the source
without cleaning `target/` still leaves the 6.8 GB of build artifacts behind.

### Step 6 — verify

```sh
df -h /
du -sh "$PROJECT" "$HOME/.cargo/registry" "$HOME/.rustup" /tmp/opencode 2>/dev/null
```

Expected after the full cleanup:

- `target/`: gone
- `~/.cargo/registry`: gone if you chose step 3
- `/tmp/opencode`: gone
- project source: about 780 KB if you kept it
- `~/.rustup`: 1.5 GB only if you kept Rust

## What not to remove

- `libasound2t64`, `libx11-6`, `libwayland-client0`, `libxkbcommon0`, Mesa and
  the rest of the desktop stack: these are normal system libraries used by many
  applications.
- `~/.cargo/registry` if you build other Rust projects or need offline builds.
- `~/.rustup` if you use Rust for anything else.
- `~/.config/pixel-alarm` unless you want to lose your alarms and settings.

## Quick reference

| Goal | Command |
| --- | --- |
| Rebuild later | `cd "$PROJECT" && cargo build --release --workspace` |
| Remove build output | `cargo clean` |
| Remove crate cache | `rm -rf ~/.cargo/registry` |
| Remove temp files | `rm -rf /tmp/opencode` |
| Uninstall app | `sudo ./packaging/install.sh uninstall` or `PREFIX="$HOME/.local" ./packaging/install.sh uninstall` |
| Remove config | `rm -rf ~/.config/pixel-alarm` |
| Remove custom tones | `rm -rf ~/.local/share/pixel-alarm` |
| Remove Rust | `rustup self uninstall` |
| Check free space | `df -h /` |
