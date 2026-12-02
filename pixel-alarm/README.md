# pixel-alarm

A complete, offline, pixel-art alarm clock for Linux, written in Rust. It has a
live clock, repeating and one-time alarms, snooze, per-alarm notes, a
daemon-backed countdown timer, world clocks from the system IANA time-zone
database, and a small always-on-top ring window.

There is no account, no network access, no telemetry, no async runtime and no
database. Configuration is a human-editable TOML file, and the scheduler is a
tiny headless daemon that keeps running when the GUI is closed.

![Alarm list](assets/screenshots/alarms.png)

## Features

- **Pixel UI** — Silkscreen font, hard 2 px borders, a deliberately small
  dark/light palette, and one repaint per second instead of a busy render loop.
- **Repeating alarms** — any combination of weekdays, with per-alarm tone,
  note, snooze duration and an on/off switch.
- **One-time alarms** — a date picked in the Calendar tab, or a plain "once"
  alarm that fires at the next occurrence of its time.
- **Snooze** — the ring window asks the daemon for a fresh deadline. Snoozes
  survive after a one-time alarm has disabled itself.
- **Countdown timer** — presets and a custom duration. The deadline lives in
  the daemon, so the timer still rings if the GUI is closed.
- **Per-alarm notes** — shown in the ring window and editable in the Notes tab.
- **World clocks** — IANA zones read from `/usr/share/zoneinfo` through Jiff.
  DST, offsets and dates are shown per city.
- **Custom tones** — drop `.ogg` or `.wav` files into the user sounds folder.
- **Safe persistence** — atomic writes, permission `0600`, corrupt files are
  backed up rather than destroyed, and every field is validated on load.
- **Headless daemon** — no GUI or audio crates in `pixel-alarmd`; it sleeps in
  chunks of at most 30 seconds and spawns `pixel-ring` when something is due.

![Clock](assets/screenshots/clock.png)

## Architecture

The workspace is split so that responsibilities cannot leak:

| Binary / crate | Role | Notable dependencies |
| --- | --- | --- |
| `pixel-alarmd` | Headless scheduler, IPC server, one-shot state, timer deadline | `pixel-alarm-core`, `jiff` |
| `pixel-ring` | Audio playback and always-on-top popup | `rodio`, `eframe`/`egui` |
| `pixel-alarm` | Main egui GUI | `eframe`/`egui`, `egui_extras`, `jiff` |
| `pixel-alarm-core` | Model, TOML storage, scheduling, IPC, time-zone helpers | `serde`, `toml`, `jiff`, `directories` |
| `pixel-alarm-workspace` | Empty root package so `tests/` runs under `cargo test --workspace` | — |

`pixel-alarmd` never links a GUI or audio crate. `pixel-ring` is the only crate
that links `rodio`. The GUI never talks to audio or the scheduler internals; it
saves TOML and sends newline-delimited requests over a Unix socket on a
background worker thread.

## Build

### Prerequisites

- Linux (X11 or Wayland for the GUI and ring window; the daemon is headless)
- Rust 1.85 or newer
- ALSA development headers and `pkg-config`
- The usual winit/eframe build packages for your distribution

Debian/Ubuntu:

```sh
sudo apt install build-essential pkg-config libasound2-dev \
  libxkbcommon-dev libwayland-dev libx11-dev libgl1-mesa-dev
```

Fedora:

```sh
sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel \
  libxkbcommon-devel wayland-devel libX11-devel mesa-libGL-devel
```

Arch Linux:

```sh
sudo pacman -S base-devel pkgconf alsa-lib libxkbcommon wayland libx11 mesa
```

A system time-zone database (`/usr/share/zoneinfo`) is required for world
clocks and DST-aware scheduling. It is present on normal Linux installs.

### Build and test

```sh
cargo build --release --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

The release profile uses `opt-level = "z"`, full LTO, one codegen unit,
`panic = "abort"` and stripped binaries. A release build takes noticeably
longer than a debug build because of LTO.

## Run

Start the daemon in one terminal:

```sh
./target/release/pixel-alarmd
```

Then launch the GUI:

```sh
./target/release/pixel-alarm
```

The daemon finds `pixel-ring` next to itself, in `../lib/pixel-alarm/`, or on
`PATH`. `PIXEL_RING=/path/to/pixel-ring` overrides the lookup, which is useful
for development. The GUI and ring window use the system theme preference from
`alarms.toml`.

### Install

See [`install.md`](install.md) for detailed install, uninstall and disk-cleanup
instructions, including what was downloaded during development and how to
reclaim it.

```sh
sudo ./packaging/install.sh            # /usr/local (needs root)
PREFIX="$HOME/.local" ./packaging/install.sh
DESTDIR=/tmp/pkg PREFIX=/usr ./packaging/install.sh   # packaging
```

The installer copies the three binaries, sounds, font, license, desktop entry,
SVG icon and a systemd user unit. It does not enable the unit automatically:

```sh
systemctl --user daemon-reload
systemctl --user enable --now pixel-alarmd
```

Uninstall only removes installed files; your `alarms.toml` and custom sounds are
left alone:

```sh
sudo ./packaging/install.sh uninstall            # /usr/local install
PREFIX="$HOME/.local" ./packaging/install.sh uninstall
```

## Configuration

The default configuration path is:

```text
${XDG_CONFIG_HOME:-$HOME/.config}/pixel-alarm/alarms.toml
```

The daemon creates it on first start. The GUI also creates it and reloads the
daemon after saving. Writes go to a temporary file in the same directory, are
fsynced, then renamed over the old file. If the TOML cannot be parsed, it is
moved to `alarms.toml.corrupt-<timestamp>` and a fresh default file is created;
the GUI shows a warning in the status bar.

Example:

```toml
version = 1

[[alarms]]
id = "morning-run"
label = "Morning run"
hour = 6
minute = 30
days = 31                 # Mon=1, Tue=2, Wed=4, Thu=8, Fri=16, Sat=32, Sun=64
enabled = true
tone = "chiptune"
note = "Stretch first, then 5 km easy."
snooze_minutes = 10

[[alarms]]
id = "dentist"
label = "Dentist"
hour = 9
minute = 15
days = 0                  # one-shot
date = "2026-12-01"       # optional exact civil date
enabled = true
tone = "bell"
note = "Bring the insurance card."
snooze_minutes = 5

[settings]
theme = "dark"            # "dark" or "light"
volume = 70               # 0..100, applied by pixel-ring
snooze_minutes = 5        # global default, 1..60
use_24h = true
show_seconds = true
default_tone = "beep"

[[world_clocks]]
id = "city-utc"
city = "UTC"
timezone = "UTC"

[[world_clocks]]
id = "city-tokyo"
city = "Tokyo"
timezone = "Asia/Tokyo"
```

### Alarm semantics

- `days != 0` is a weekly repeating alarm. Only the selected weekdays match.
- `date = "YYYY-MM-DD"` is a one-shot calendar alarm. It fires once and the
  daemon sets `enabled = false` after firing.
- `days == 0` and no `date` is a one-shot "next occurrence" alarm: today if the
  time is still in the future, otherwise tomorrow. It also disables itself
  after firing.
- A snooze is an absolute instant in the daemon. It remains valid even after a
  one-shot alarm has been auto-disabled.
- Spring-forward gaps follow Jiff/Temporal "compatible" rules: a non-existent
  02:30 becomes 03:30. Fall-back folds choose the earlier instant.

The daemon recalculates the next absolute deadline and wakes at least every 30
seconds. It also keeps the pending deadline across wake-ups, so a process that
wakes a second late still fires the alarm instead of silently skipping it.

### Custom tones

Put files here:

```text
${XDG_DATA_HOME:-$HOME/.local/share}/pixel-alarm/sounds/
```

The file stem is the tone name: `my-bell.ogg` appears as `my-bell`. `.ogg`
(Vorbis) and `.wav` are supported. Tone names cannot contain `/`, `\`, control
characters, or be `.`/`..`. Lookup order is user sounds, then
`/usr/share/pixel-alarm/sounds`, then development asset folders. If a file is
missing or cannot be decoded, `pixel-ring` falls back to a generated beep so an
alarm is never silent.

`PIXEL_ALARM_ASSETS=/path/to/assets` adds `<path>/sounds` to the development
lookup. This is useful for a portable checkout.

## Daemon IPC

The socket is `${XDG_RUNTIME_DIR}/pixel-alarm.sock` (mode `0600`), with a
per-user `/tmp/pixel-alarm-$USER.sock` fallback when `XDG_RUNTIME_DIR` is not
set. Requests and replies are one line each, tab-separated. You can inspect a
running daemon with `socat`:

```sh
SOCK="${XDG_RUNTIME_DIR}/pixel-alarm.sock"
socat - UNIX-CONNECT:"$SOCK" <<< "ping"
socat - UNIX-CONNECT:"$SOCK" <<< "status"
socat - UNIX-CONNECT:"$SOCK" <<< "reload"
socat - UNIX-CONNECT:"$SOCK" <<< $'snooze\tmorning-run\t10'
socat - UNIX-CONNECT:"$SOCK" <<< $'timer\t'$(( $(date +%s) + 300 ))$'\tbeep\tTea'
socat - UNIX-CONNECT:"$SOCK" <<< "timer-cancel"
```

Replies are `pong`, `ok`, `error\t<message>`, or:

```text
status\t<next-unix-second|->\t<enabled-alarms>\t<timers>
```

`reload` rereads `alarms.toml` immediately. This is what the GUI uses after an
autosave. A stale socket left by a crash is detected and replaced on the next
start; a non-socket file at that path is never deleted.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+1` … `Ctrl+6` | Clock, Alarms, Timer, Calendar, Notes, World |
| `Ctrl+N` | New alarm |
| `Ctrl+S` | Save now |
| `Space` | Start/pause timer (Timer tab, when no text field has focus) |
| `Esc` | Cancel the alarm editor |
| `S` | Snooze (ring window) |
| `Esc` | Dismiss (ring window) |

## Testing

Verified on this checkout:

```text
cargo test --workspace
  31 core unit tests
   3 IPC integration tests
   5 schedule integration tests
   3 storage integration tests
  = 42 tests, all passing

cargo clippy --workspace --all-targets -- -D warnings   # clean
cargo fmt --all -- --check                              # clean
```

Manual checks performed with a real X11 session:

- daemon ping/status/reload/snooze/timer over the Unix socket
- timer ring window launched by the daemon, audio loop and dismiss
- one-time calendar alarm fired, ring popup showed the note, `S` snoozed it
- one-shot alarm persisted as `enabled = false`; snooze remained scheduled
- GUI tabs rendered with the daemon online and offline
- calendar date-picker popup rendered using only the embedded pixel font
- ring window raised/focused itself and kept Snooze/Dismiss visible with a
  long scrolling note
- custom tone decoding and fallback beep path
- corrupt TOML backup/recovery

## Measured release output

Built with the release profile in this repository on x86-64 Linux (Intel HD
530, Mesa 25.2, X11):

| Binary | Size | Idle RSS | Idle CPU |
| --- | --- | --- | --- |
| `pixel-alarmd` | 0.83 MiB (867,072 B) | 2.7 MiB | 0.0% |
| `pixel-alarm` | 5.88 MiB (6,167,256 B) | 84.6 MiB | 0.5% |
| `pixel-ring` | 6.61 MiB (6,931,608 B) | 88.3 MiB | 15% while ringing |

Sizes are stripped ELF files. RSS is `VmRSS` from `/proc/<pid>/status` after a
few seconds of idle; CPU is sampled over a 10-second window from
`/proc/<pid>/stat`. The GUI and ring numbers are dominated by the GL/window
stack and its driver, not by application heap. `pixel-ring` only exists while
an alarm is ringing, so its CPU cost is not an idle cost.

### Footprint against the original targets

- **GUI binary under 8 MiB** — met: 5.88 MiB. The GUI uses only the `glow`,
  `x11` and `wayland` eframe features, embeds Silkscreen, and does not link
  default fonts, accessibility, clipboard or link-opening support.
- **GUI under 60 MiB RSS** — not met on this Mesa/X11 machine (84.6 MiB).
  Nearly all of that is the OpenGL driver's texture/state memory; the
  application itself allocates only a few MiB.
- **Daemon under 600 KiB and 2 MiB RSS** — not met (0.83 MiB / 2.7 MiB).
  The mandated `jiff` (system tzdb + TZif parser), `serde` and `toml` stack,
  plus Rust's standard panic/backtrace machinery, account for the floor.
  Reaching 600 KiB on stable would mean dropping TOML or `jiff`, or building
  `std` with nightly `panic_immediate_abort`; both conflict with the required
  stack. Correctness was preferred over shaving the last ~270 KiB.
- **Ring binary** — 6.61 MiB; audio decoding and the same GL stack are linked
  only into `pixel-ring`, never into the daemon.

## Project layout

```text
pixel-alarm/
├── Cargo.toml                 # workspace, dependencies, release profile
├── Cargo.lock
├── LICENSE
├── README.md
├── install.md                 # install, uninstall and disk-cleanup guide
├── src/lib.rs                 # empty test harness package
├── tests/                     # root integration tests
│   ├── ipc_test.rs
│   ├── schedule_test.rs
│   └── storage_test.rs
├── crates/
│   ├── core/                  # model, storage, schedule, worldtime, ipc
│   ├── daemon/                # pixel-alarmd
│   ├── ring/                  # pixel-ring
│   └── gui/                   # pixel-alarm
│       └── src/tabs/          # clock, alarms, timer, calendar, notes, world
├── assets/
│   ├── fonts/                 # Silkscreen + OFL license
│   ├── icons/                 # pixel-alarm.svg
│   ├── screenshots/
│   └── sounds/                # beep, chiptune, bell, rooster (.ogg)
└── packaging/
    ├── install.sh
    ├── pixel-alarm.desktop
    └── pixel-alarmd.service
```

## Design notes and limitations

- Linux only by design: Unix sockets, XDG paths and `/usr/share/zoneinfo`.
- No async runtime, no database, no HTTP, no `unsafe` code (`forbid` in every
  crate).
- The GUI and ring window need a graphical session. The daemon does not.
- Audio uses the default ALSA device through `rodio`. If no device is
  available, the ring window still opens and displays the error.
- Desktop notifications use `notify-send` when present. Failure is ignored;
  the ring popup is the required notification path.
- The daemon owns the timer deadline, but a GUI restart cannot recover the
  visual countdown of an already-running timer. The daemon still fires it.
- One-shot alarms are disabled by the daemon and persisted immediately. If a
  GUI had a stale unsaved copy of the config, a later save could re-enable the
  alarm; the normal autosave/reload flow avoids this.

## License

MIT. See [`LICENSE`](LICENSE).

The Silkscreen font is distributed under the SIL Open Font License; see
[`assets/fonts/OFL.txt`](assets/fonts/OFL.txt). The built-in OGG tones are
synthesised for this project and may be used under the same MIT terms.
