# Flight Replay

Flight Replay renders the flight controller OSD and the SRT data onto a Walksnail Avatar recording, and adds a
synthesized motor and propeller sound that follows the telemetry stored in the `.osd` file. It is a step-by-step
wizard for Linux, Windows and macOS.

![The icon of Flight Replay](assets/icon/flight-replay-128.png)

## What it does

- **The OSD on the picture.** The glyphs of the `.osd` file are drawn with a font that comes with the program (INAV,
  Betaflight) or with the font file of your goggles, at any position, with elements you can mask by clicking them.
  Fonts of 2 and 4 colours, 256 and 512 glyphs.
- **The SRT data on the picture.** Signal, latency, bitrate, distance, battery and time, where you want them. The
  newer firmware writes a diagnostic SRT instead (latency, signal to noise ratio, temperatures of the VTX and of the
  goggles); both kinds are read, and a field the file does not hold is left out.
- **A motor sound.** The telemetry is read from the OSD screens (throttle, current, battery voltage, and the speed,
  roll and pitch when the OSD shows them), and drives a synthesized motor, propeller and wind sound. Every parameter
  can be changed, listened to, and saved as a preset. You choose a fixed wing or a drone, and then one of the
  ready-made sounds for that aircraft (eight for planes, three for drones with four motors that beat against one
  another) as the starting point. Before takeoff, where the video would be silent, a breeze is heard, or birds,
  crickets or the beeps of the ESC, if you prefer. See [docs/audio-model.md](docs/audio-model.md).
- **Encoding.** libx264, libx265 and the hardware encoders FFmpeg has on your machine (NVENC, QSV, AMF,
  VideoToolbox, VAAPI), found by a test encode. Optional 1440p scaling, and a green background for compositing in an
  editor. With only the sound, the picture is copied as it is.
- **A video with the OSD already in the picture** (such as one of a Caddx Ascent, which writes no `.osd`). You mark
  the values on a frame and type what they show; the program learns the characters and reads the whole video. What it
  reads drives the motor sound, the statistics and the CSV.
- **Flight statistics and CSV.** Distance, altitude, speeds, consumption, graphs, the GPS track and every value in a
  spreadsheet file, from an `.osd` file or from the picture, without rendering anything.
- **Several videos.** A queue renders many videos with the same settings, or all the videos of a folder. A video made
  of several recordings takes several `.osd` files, which are put one after the other.
- **A flight in several files.** When the goggles split a flight into files, choose or drop all of them together, each
  with its own `.osd` and `.srt`: they are drawn on and joined into one video in one run, with one continuous motor
  sound, so there is nothing to join by hand before or after.
- **Checks.** The result is checked after the render: the length of the picture and of the sound, and how well the OSD
  covers the video.

Support: the overlay and the SRT work with INAV and Betaflight OSD files. The sound is read from INAV OSDs. Betaflight
files get the overlay and no sound until the rules for its screens are written (see [PLAN.md](PLAN.md), phase P4b).

**You get what the files give.** Each part needs its own files, and a part that lacks them is switched off, with the
reason on its step, while the rest goes on: the OSD needs the `.osd` file and the font, the SRT data need the `.srt`
file, and the sound needs an INAV `.osd` that shows the throttle. A video with only an `.srt` still gets the SRT data.
When the OSD does not show something the sound needs, the sound step says which element to turn on in the INAV
Configurator (OSD tab), such as "Throttle Position", to get it on the next flight. The same is done, video by video,
for a folder.

## Where it has been tested

| System | Built, and automated tests pass (CI) | Run by hand, from the files to the finished video |
|---|:---:|:---:|
| Linux, 64-bit Intel/AMD | ✅ | ✅ works |
| Windows, 64-bit Intel/AMD | ✅ | ❌ not tested |
| macOS, Apple Silicon | ✅ | ❌ not tested |

Nobody has yet run the program on a real Windows or macOS system, so expect rough edges there (the window, the install
of FFmpeg, the hardware encoders). [Reports](https://github.com/ericogr/flight-replay/issues) are welcome.

## Install

Download the archive of your system from the [releases page](https://github.com/ericogr/flight-replay/releases).
Each release (`X.Y.Z` is the version) has:

| System | File |
|---|---|
| Linux, 64-bit Intel/AMD | `flight-replay-X.Y.Z-linux-x86_64.tar.gz` |
| Windows, 64-bit Intel/AMD | `flight-replay-X.Y.Z-windows-x86_64.zip` |
| macOS, Apple Silicon (M1 and later) | `flight-replay-X.Y.Z-macos-aarch64.zip` |
| Source code (GPL-3.0) | `flight-replay-X.Y.Z-source.tar.gz` |
| Checksums of all of the above | `SHA256SUMS` |

There is no release for Windows or Linux on ARM, nor for Intel Macs: [build from source](docs/build.md) there.

**1. Check the download** (optional). Put `SHA256SUMS` in the same folder as the archive.

```sh
# Linux
sha256sum --check --ignore-missing SHA256SUMS
# macOS
grep macos SHA256SUMS | shasum -a 256 --check
```

```powershell
# Windows (PowerShell): the hash must be the one on the "windows" line of SHA256SUMS
Get-FileHash .\flight-replay-X.Y.Z-windows-x86_64.zip -Algorithm SHA256
```

**2. Install FFmpeg 6 or newer** (`ffmpeg` and `ffprobe`). Flight Replay needs it and does not include it
([why](docs/build.md#ffmpeg-is-not-bundled)).

```sh
sudo apt install ffmpeg      # Linux: Debian, Ubuntu (dnf, pacman and the others work too)
brew install ffmpeg          # macOS (https://brew.sh)
```

```powershell
winget install Gyan.FFmpeg   # Windows
```

Or skip this step: the first time you open Flight Replay and it finds no FFmpeg (or one older than 6), it opens its
**Settings**, where **Install FFmpeg** downloads a copy for you. It happens only when you click the button, with `curl`
(which Windows 10 and later, macOS and most Linux desktops have), from the provider's page: a GPL build, fixed in the
program and checked against its SHA-256 (50 to 150 MB, shown on the button). It is kept in
the data folder of the program, and an FFmpeg of your own is always used first. Settings can remove it again.

**3. Install Flight Replay.** The releases are not signed, so Windows and macOS warn the first time you open the
program. This is expected; the steps below get past it.

### Linux

```sh
tar -xzf flight-replay-X.Y.Z-linux-x86_64.tar.gz
cd flight-replay-X.Y.Z-linux-x86_64
./install.sh                 # installs in ~/.local; pass another prefix to change it, e.g. ./install.sh /usr/local
```

This puts `flight-replay` in `~/.local/bin` (add that folder to your `PATH` if the shell does not find it), and the
entry and icons in the application menu. To remove it: `./install.sh --uninstall`. You can also run `./flight-replay`
straight from the unpacked folder, without installing.

The window needs a Vulkan or OpenGL driver, `xdg-desktop-portal` with a back end for your desktop (it opens the file
dialogs), and ALSA or PipeWire for the sound preview. A normal desktop has all of them.

### Windows

1. Unzip `flight-replay-X.Y.Z-windows-x86_64.zip` (right-click, "Extract All…") to a folder of your choice.
2. Open `flight-replay.exe`.
3. SmartScreen says "Windows protected your PC" because the publisher is unknown. Choose **More info**, then
   **Run anyway**. It asks only the first time.

To remove it, delete the folder. The settings are kept apart, in your user profile.

### macOS

Apple Silicon only (M1 and later).

1. Unzip `flight-replay-X.Y.Z-macos-aarch64.zip` (double-click it) and move `Flight Replay.app` to `Applications`.
2. Gatekeeper refuses an application that is not signed. The first time, **right-click** `Flight Replay.app`, choose
   **Open**, then **Open** again. Or remove the quarantine mark once from the terminal:

   ```sh
   xattr -dr com.apple.quarantine "/Applications/Flight Replay.app"
   ```

To remove it, drag `Flight Replay.app` to the Bin.

When FFmpeg is installed in a place the program does not look in, choose its folder in Settings (the button at the
top right). The search order is in [docs/build.md](docs/build.md).

## Use

1. **Welcome.** A summary: the version of the program, where FFmpeg was found and its version, which encoders work,
   the colour scheme, the free disk space and the settings file. **Settings** (the button at the top right, there on
   every step; Escape closes it) is where you install FFmpeg or choose its folder, choose the colour scheme, and
   "Reset all settings…", which brings every setting back to the default after asking you to confirm. What cannot be
   undone always asks first, over the whole window: resetting, stopping a render or an install, and closing the window
   while one runs (Escape keeps working, Enter says yes). It opens by
   itself, once, when FFmpeg is missing.
2. **Input.** Drop the video on the window, or choose it. The `.osd` and `.srt` with the same name next to it are
   opened by themselves. When the goggles recorded the flight in several files, choose or drop all the videos
   together (several files at once, in the dialog or on the window): they are one flight, in the order of their names,
   and the first one names the video that is written. **Add the next video…**, **Move up** and **Remove** change the
   list; each video has its own `.osd` and `.srt`, found by name or chosen with the buttons of its line. The videos must
   have the same picture size. If they also have the same codec and rate and only the sound is added, they are joined
   without being encoded again; if the OSD or the SRT data are drawn, they are decoded and drawn one after the other
   and encoded as one video. The OSD of each video is timed against its own recording, so the speed of each is
   corrected on its own. What you ask for needs the file of **every** video: if one lacks its `.osd` or its `.srt`,
   the step names the video and says what is left out of the render (the OSD and the sound need the `.osd`, the SRT
   data need the `.srt`), and the steps of the OSD, the SRT data and the sound and the summary of the render say it
   again. Choose the missing file on its line to put it back. Choose the OSD font: one of the list ("Built in"), or the file for your firmware, a
   `WS_..._24.png` sheet such as `WS_INAV_Europa_24.png`. The program carries the default font of INAV and a Betaflight
   font, each for 720p and 1080p videos; the one that suits the video is used. The step warns when the font is for
   another firmware than the `.osd` file. The fonts of the goggles' makers and of other designers are not included,
   as their licenses do not allow it, so use the file for those. What you choose is remembered.
3. **OSD.** Check the position on the preview, centre it, mask elements by clicking them, and correct the timing. Play
   ten seconds of the video to see the OSD in motion.
4. **SRT data.** Choose the fields and where they go. Play ten seconds of the video to see them in motion.
5. **Motor sound.** See what the recording gives the sound, choose the kind of motor and propeller, change the
   parameters, choose what is heard before takeoff, and listen to a moment of the flight: the picture and the OSD follow the sound, so you can check the
   timing by eye.
6. **Output.** Encoder, bitrate, 1440p, file name. You can render only a stretch first, as a quick test.
7. **Render.** The summary and the progress. The queue is here too. Tick "Show the FFmpeg command before rendering"
   to see, and copy, the commands that will run; it is off until you ask for it. **Start the render** is where Next is on
   the other steps (with videos waiting in the queue, **Start the queue** is beside it). In the same place you see the
   progress with **Cancel**, and, when the render has ended well and no queue is being worked through, **Close**, which
   closes the program.

**Flight data** (the button at the top, once there is telemetry) shows the statistics of the flight, a graph of each
value and the track flown, and **Export as CSV…** saves one row for each instant and one column for each value. A
value that was not read is left empty. You can leave the GPS positions out, which show where you fly.

**A video with no `.osd` file.** The Input step asks where the OSD is, and the wizard then shows only the steps that
this video needs, so it waits for the answer. The answer is remembered for the next one.

- **Already in the picture** (a Caddx Ascent, for one): the steps are Welcome, Input, **Read the OSD**, Motor sound,
  Output and Render. There is no OSD to draw and no font to choose.
- **In an .osd file**: choose the file; the steps are the seven above.
- **There is no OSD**: the motor sound has nothing to follow, and only the data of an `.srt` file can be added.

The SRT data have their step whenever there is an `.srt` file. **Read the OSD** goes like this:

1. Move to a moment that shows the layout you use in flight.
2. The list at the top has the values the motor sound follows; only the throttle is needed. Choose **Mark it**, click
   the value on the picture (or drag over it), type exactly what it shows, and **Add this value**. Any other value can
   be marked for the flight data, those of the goggles too (voltages, bitrate, latency, distance), typed with their
   unit.
3. The program warns of digits it has not seen yet, for the OSD and for the goggles. Go to a moment that shows them and
   add the value again: a digit that was never taught may be left out or read wrong.
4. If you change the layout during the flight, choose **New layout from this time** and mark the values that moved.
5. **Read the video and continue**, which stands where Next is on the other steps, reads the whole video, at the
   number of readings a second you chose (5 unless you change it; the choice is remembered), and goes on to the next
   step. **Skip, no motor sound** goes on without reading. If you change what is marked, the video is read again
   before you go on. What was marked is kept for the next video of the same size: check the values on the picture, and
   read it.

If you fly with more than one OSD, keep a **profile** for each, at the top of the step. There is always the one called
Default. Type a name and choose **New, empty** (it keeps the characters learned, not the positions) or **Copy this
one**. What you mark is saved in the profile in use as you mark it, and the one used last is offered the next time. The
profiles are files beside the settings, and belong to videos of one size.

The program reads what it is sure of and leaves the rest empty. It is only as good as what you type: compare a few
values with the picture before trusting them. This was tried on recordings of one Ascent only.

While a preview plays, the picture is shown at reduced quality (smaller, at most 30 frames per second) so that it keeps
up. The video you render is not affected.

The preview of steps 3, 4 and 5 shows the OSD and the SRT data together, as the render will draw them. To see only
the layer of the step, untick "Also show the SRT data in the preview" (step 3) or "Also show the OSD in the preview"
(step 4); in step 5, "Also show the SRT and OSD data in the preview" adds or removes both. It only changes the preview.
With the OSD in the picture the option is there only for the SRT data, if there are any.

A video can also be given on the command line: `flight-replay video.mp4`.

**What is remembered.** Every choice on the screens is saved as soon as you make it, and is there the next time you
open the program: the colour scheme, the folder of FFmpeg if you chose one, the OSD font, what to draw, the position
and the hidden elements, the timing of the OSD, the SRT fields, the sound (the parameters, the format, the saved
sounds and the one chosen), the encoder and the bitrates, the other options of the output, "Replace the file if it
exists", the start and the length of the stretch, and the options of the previews. Not remembered, on purpose: the
video and the files that go with it, the name of the output file (it follows the video), "Render only a stretch"
(it is off whenever the program opens, so that nothing is rendered short by mistake), the mode for hiding elements
by clicking, and the name typed to save a sound before you press Save.

Nothing leaves your computer. The application makes no network requests.

## Build from source

```sh
make build      # debug build
make run        # run the application
make check      # formatting, lints, tests and the dependency policy
make dist       # the archive of this system
```

The requirements for each system, the targets, the tests and the releases are in [docs/build.md](docs/build.md).
How the code is organised is in [docs/architecture.md](docs/architecture.md). The plan and the state of the work are
in [PLAN.md](PLAN.md). The formats are described in [docs/formats](docs/formats).

## License

Flight Replay is free software, licensed under the GNU General Public License, version 3 (GPL-3.0-only).
See [LICENSE](LICENSE). The notices for the code it adapts from other projects are in [NOTICE](NOTICE), and those of
the libraries it uses are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The OSD fonts that come with the program
keep their own licenses (GPL-3.0 for the INAV font, CC BY-SA 4.0 for the Betaflight one): see
[assets/osd-fonts/README.md](assets/osd-fonts/README.md).

## Disclaimer

This project is not affiliated with Walksnail or Caddx.
