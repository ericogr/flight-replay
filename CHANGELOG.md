# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Sound before takeoff, where the video was silent: from the start until the motor first runs, a breeze (the default),
  birds, crickets, the beeps of the ESC, or nothing, with a volume of its own. It is on for existing settings too.
- A video with the OSD already in the picture and no `.osd` file (a Caddx Ascent, for one) can be read: you mark the
  values on a frame and type what they show, and the telemetry read drives the motor sound. Layouts that change during
  the flight are marked as separate layouts. The video is read 5 times a second unless another rate is chosen (1, 2,
  3, 5 or 8), and the choice is remembered.
- For a video with no `.osd` file the Input step asks where the OSD is (already in the picture, in an `.osd` file, or
  nowhere), waits for the answer, and the wizard shows only the steps that such a video needs. With the OSD in the picture there is no step
  to draw it, no font to choose and no warning about missing files; **Read the OSD** is a step of its own, which lists
  the values the motor sound follows and which of them are marked, and the button that goes on is the one that reads the
  video, so it cannot be forgotten (going on without the sound has its own button). The answer and what was
  marked are kept for the next flight. A flight with its `.osd` has the same steps as before.
- Profiles for reading the OSD from the picture: besides the default one, as many as you want, each with its own marks,
  empty or copied from another. The one used last is remembered. What was marked before is the default profile.
- **Flight data**: statistics, graphs, the GPS track and a CSV export, from an `.osd` file or from the picture, with no
  render. The GPS positions can be left out of the CSV.

### Changed

- On the last step, **Start the render**, **Start the queue**, **Try again** and the progress with **Cancel** are where
  Next is on the other steps, always in view, and no longer in the page.

### Fixed

- An `.osd` file that could not be read was shown as "None found next to the video", with no way to take it out. It is
  named now, and can be changed or removed.
- The flight mode and the status messages of an `.osd` file were never read by the application: the line under the
  picture of the sound step did not show them. They are read now, and are in the flight data and in the CSV.
- A value of a burned-in OSD with a box of the goggles behind it could be read as the same wrong number for the whole
  video. Such cells are now read with what was learned on clear ones, and left out when in doubt.
- A GPS position was shown with three decimals on the screens. It is shown with all of them.
- With the telemetry read from the picture, the sound step spoke only of the `.osd` file and of recording again when a
  value was missing. It now also says to mark it on the picture.

## [0.4.0] - 2026-12-19

### Added

- The diagnostic SRT of newer Walksnail firmware (`CH:3 MCS:4 ... GSNR:22.0 SSNR:10.0 Gtemp:71 Stemp:53 Delay:37ms
  ...`) is read: its latency can be drawn, and three new fields on the SRT step show the temperature of the VTX, the
  temperature of the goggles and the signal to noise ratio (goggles / aircraft), off by default. The plain format still
  reads as before, and a field the file does not hold is left out instead of drawn as zero.
- The Input step says when an `.srt` has no line Flight Replay can read.
- On the SRT step, a field the `.srt` file does not hold (the distance in a diagnostic file, a temperature in a plain
  one) is greyed out with "(not in this SRT file)", unticked, instead of being tickable and showing nothing. The choice is kept
  for the next file.
- Closing the window while a render or an install of FFmpeg runs, stopping a render, and stopping an install now ask
  first, and say what is lost. The question covers the window until it is answered: Escape or a click beside it keeps
  working, Enter says yes. "Reset all settings…" asks in the same way.

### Changed

- The SRT fields are one type, `SrtField`, with its label and whether a line holds it, in place of ten messages and ten
  checkboxes written one by one.
- Internal cleanups from a review of the whole code, with no change for the user: `ffmpeg` no longer imports `config`
  (the folders of the application are in `paths`) and `font` no longer imports `osd` (`BundledFont::firmware_code`
  replaces `BundledFont::firmware`), which had left cycles between modules; the default sound columns and the default
  probe columns use the keys of the telemetry catalog instead of copies of the strings; the SRT field `channel`, which
  was read and never used, is gone, and so are ten INAV glyph constants no rule reads (their names stay); a warning
  list in the views is drawn by one helper (`widgets::bullet`); the "larger than expected" error of the unpacking is
  written once; `video_md5` of the integration tests is in `tests/common`; two links in the documentation that
  `cargo doc` rejected are fixed; `deny.toml` no longer lists an advisory and two licenses that are not in the tree.

### Fixed

- A video whose `.srt` is in the diagnostic format of newer firmware got no SRT data on the picture: every line was
  dropped because it had no `Signal` field, and nothing said so.
- Closing the window during a render or an install of FFmpeg closed it at once, which left the `.partial` video, the
  sound file or the folder of the download behind, and FFmpeg or curl running. Once the user confirms, the window now
  stops the work and closes when it has cleaned up (at most ten seconds later; closing it again then does not wait).
- A render or an install that failed unexpectedly (an internal error) left the window waiting forever, with a
  **Cancel** that did nothing. It now ends as a failure, with a message.
- An `.osd` or `.srt` file that could not be read left the file read before it in use: the preview and the render drew
  a file that was no longer chosen. Now nothing is drawn from it, and the error says why.
- Taking out an `.osd` file while its telemetry was being read left the sound step saying "Reading the telemetry…".
- The sound of the preview played from the time the slider was at when it was ready, and at the sample rate chosen
  then, instead of those it was made for. A sound asked for before the user left the sound step and came back was
  played on return.
- A clock in a message could read `0:60.0` for a time just under a minute.
- A settings file with a `[osd]` or `[srt]` table that lacks a key (an older file, or one edited by hand) was refused
  and reset. The missing keys now take their defaults.
- A typed time or scale of `inf` or `NaN` was taken as a number.
- A font that was taken out, or replaced by another, while it was still being read came back when the read ended.
- The file dialog for the videos did not list `.MKV` files on systems where its filter tells the cases apart.

### Changed

- The message about the free space a render needs gives the sizes as the rest of the program does (`1.2 GB`).
- FFmpeg is looked for once in each folder: a folder that is both on `PATH` and a usual one is no longer tried twice.
- The queue gives the time a video took as the rest of the program does (`0:42.5`).
- Dependencies updated within their versions.

## [0.3.0] - 2026-11-23

### Added

- **A flight in several files.** Choose or drop all the videos of a flight together (the goggles split a long
  recording into files), each with its own `.osd` and `.srt`, and they are rendered as one video in one run. With the
  OSD or the SRT data drawn, the videos are decoded and drawn one after the other and encoded as one; with only the
  sound, they are copied one after the other, without being encoded again, when they have the same codec and rate.
  The motor sound is one continuous sound over the whole flight, and the OSD of each video is timed against its own
  recording (each has the speed of its own). The Input step has the list of the videos (**Add the next video…**,
  **Move up**, **Remove**) and the files of each; the preview, its slider and the play of ten seconds go through the
  joins. Videos with a picture of another size are refused, saying which.
- A video without its `.osd` or its `.srt` is flagged on the Input step, by name, with what is left out of the render
  (the OSD and the sound need the `.osd`, the SRT data need the `.srt`), when the user asked for it. The steps of the
  OSD, the SRT data and the sound and the summary of the render name the videos too.

### Fixed

- A late answer of reading the `.osd` or `.srt` files could be taken for the current one after the files had changed
  (a file taken out while it was being read came back). Each read now has a number, and an answer that is not for the
  last read is ignored.

### Security

- Updated `url` to 2.5.9, which fixes RUSTSEC-2026-0592 (a stack overflow in `Url::origin()` on nested `blob:` URLs).
  The program reaches it only through `opener`, which opens a file or a folder for the user.

### Changed

- A dialog for choosing a video lets you choose several. Several videos dropped together are one flight, in the order
  of their names; a video dropped by itself replaces what was open, as before.
- When a video that is drawn on ends one frame short of the length it was asked for, the last picture is held for the
  missing frame, so the sound and what follows (the next video of a flight) keep their place. Before, the render
  stopped a frame short.

## [0.2.0] - 2026-11-08

### Added

- A **Close** button on the last step, where Next is on the others, once a render has ended well and no queue is being
  worked through. It closes the program, saving the settings as the close button of the window does.
- A settings screen, reached by a button at the top right of every step (Escape closes it). It has FFmpeg, the colour
  scheme, the reset of the settings and an About. It opens by itself, once, when FFmpeg is missing or too old.
- **Install FFmpeg** in the settings: downloads one fixed GPL build for the system (Windows x86-64, macOS Apple
  Silicon, Linux x86-64) with `curl`, only when the button is clicked, checks its SHA-256, runs it once and keeps it in
  the data folder of the program. It shows the progress, can be cancelled, leaves the previous copy as it was when it
  fails, and can be removed from the settings. An FFmpeg of the user is always used before it.

### Fixed

- A second click on a button that opens a file dialog no longer opens a second dialog. The dialog of the system is a
  window of its own and the window of the program is not frozen under it, so the buttons could be clicked again and
  again. Now only one is open at a time, and the buttons that open one wait until it is closed.
- Looking for FFmpeg again (choosing its folder, "Check again", or the end of an install) no longer opens again the
  video given on the command line or the font used last, over what you have opened since.
- The check of free space before a render also works when the folder of the output does not exist yet.

### Changed

- The welcome step is a summary: the version of the program, FFmpeg (version and where it came from), the encoders
  that work, the colour scheme, the free disk space and the settings file. The colour scheme, the FFmpeg folder and the
  reset moved to the settings.

- An FFmpeg older than version 6 is skipped, and the search goes on to the next one, instead of the first FFmpeg that
  runs being taken. When every copy found is too old, step 1 now says so, with the version, instead of saying that
  FFmpeg was not found. Builds made from git, whose version cannot be read, are still accepted.
- The search looks last in the `ffmpeg` folder of the application's data folder, so an FFmpeg of the user always
  wins over a copy the application keeps.
- A new icon: a three-blade propeller whose hub is a play button, inside a replay ring that thickens into an
  arrowhead. It replaces the blue propeller over sound bars, which read as a stick and said nothing about replay. A
  propeller fits a plane and a drone alike. The SVG is plain (paths and one gradient), and the PNG sizes and the `.ico`
  were drawn from it again.
- The welcome step shows the icon beside the introduction, which now wraps instead of running past the edge of a
  narrow window. The window and the welcome step share one decoded copy of the icon.

## [0.1.0] - 2026-11-07

First release. The archives are for Linux (x86_64), Windows (x86_64) and macOS (Apple Silicon), and are not signed.

### Added

- The wizard: seven steps from the video to the render, with the settings saved between runs, a frame preview, a
  sound preview, drag and drop, and light, dark and system colour schemes.
- The OSD and the SRT data drawn on the picture, with the font of the goggles, masks, centring and timing.
- A synthesized motor, propeller and wind sound driven by the INAV telemetry in the `.osd` file, with presets.
- Encoding with libx264, libx265 and the hardware encoders FFmpeg offers, 1440p scaling, a chroma-key background,
  cancelling without leaving a file behind, and a check of the output.
- A queue of videos, with every video of a folder, and videos made of several `.osd` files.
- Archives for Linux, Windows and macOS (`make dist`), a Linux desktop entry and icons, and `Flight Replay.app`.
- `docs/architecture.md`.
- Ready-made motor sounds for different electric motors and propellers (small park flyer, small high-KV motor, three
  blades, aerobatic power, large slow propeller, pusher, ducted fan), next to the default. They are a starting point:
  every value can still be changed, and the sound list says "Custom" when one was. Two more sliders, the whine pitch
  and the sharpness of the propeller noise.
- A choice of aircraft in the sound step, a fixed wing or a drone. A drone has its own sounds (5-inch freestyle, 7-inch
  long range, ducted cinewhoop) and its own settings: four motors that run at slightly different speeds and beat
  against one another, that never stop while it is armed (they idle where INAV shows `IDLE`, and are silent for `STOP`
  and `DARM`), and a current for full volume of 60 A. A section "Several motors" sets how many, how much they differ,
  how much they drift, and how much they follow the roll and pitch. A fixed wing sounds exactly as before, and settings
  files from before read as a fixed wing.
- An option to show the FFmpeg command before rendering.
- "Reset all settings…" in the welcome step. It asks for a confirmation, and then brings every setting and preference
  back to the default: the colour scheme, the FFmpeg folder, the OSD font, the saved sounds and the choices of every
  step. The video and the files that are open stay open.
- Play and Stop in the OSD step and in the SRT data step: ten seconds of the video from the time on the slider, with
  the OSD or the SRT data drawn on it, to check the layer in motion. It has no sound; the motor sound keeps its own
  step.
- "Also show the SRT data in the preview" in the step of the OSD, "Also show the OSD in the preview" in the step of
  the SRT data and "Also show the SRT and OSD data in the preview" in the step of the sound. It is on, so every
  preview shows all the layers as the render will draw them. Switched off, each step shows only its own layer (the
  OSD, or the SRT data) and the step of the sound shows none, in the picture and when it plays. The choice is
  remembered. It does not change what is rendered.

### Changed

- Every choice on the screens is saved as soon as it is made, and not only when the user moves to another step or
  closes the window, so nothing is lost if the program is killed. Several things were not saved at all and now are:
  the speed and the delay of the OSD, "Replace the file if it exists", "Replace it with the new sound", the start and
  the length of the stretch, and the saved sound that was chosen. A stretch is still off whenever the program opens.
  When the settings cannot be written (a folder that is read-only, a full disk) the window says so, once.
- A part of the output that the files cannot give is switched off, with the reason on its step, instead of holding
  the user at that step: a video with only an `.srt` file gets the SRT data, an `.osd` of Betaflight gets the OSD and
  no sound, and an OSD that does not show the throttle gets everything but the sound. The summary before the render
  lists what is left out. A folder is planned the same way, video by video, and a video is left out only when nothing
  is left to add. What the user asked for is kept for the next video.
- When the OSD lacks something the sound needs, the sound step names the element to turn on in the INAV Configurator
  (OSD tab), such as "Throttle Position" or "Current Draw".
- The FFmpeg command is no longer shown before the render unless "Show the FFmpeg command before rendering" is
  ticked. It is off by default.
- The picture and the OSD follow the sound while the sound preview plays, and the preview stops at the end of the
  video. It used to stay on one frame, and play past the end.
- The picture of the sound preview plays as a stream instead of being asked for four times a second: one FFmpeg
  process decodes the stretch already shrunk to the size of the preview, and each frame is shown when the sound gets
  to it, at up to 30 frames per second. It used to start FFmpeg for every picture, so it looked slow. The preview
  says that its quality is reduced, under the picture and in the sound step; the render is not affected.
- A preview that plays stops when the user moves to another step, and the sound no longer goes on in the steps after
  the sound step. A change made while it plays (a position, a field, the timing) shows after a short moment, when
  the picture starts again from where it is.
- The colour scheme and the last folder are kept by the window and not by the core library. The same
  `settings.toml` is used, and files written by earlier versions are read as before.

### Fixed

- A noise seed above 2^61 in `settings.toml` made a debug build stop with an arithmetic overflow, and a release build
  silently wrap the number. The seed is now any 64-bit number, and the sound is the same in both builds.
- The wind blew hard at the end of the video, with the aircraft already stopped. The statistics screen that INAV shows
  after disarming was not recognised on INAV 7 and earlier (its title is `--- STATS ---`, and only `*** STATS`, the
  title of INAV 8, was looked for), so its numbers were read as readings of the flight: the average speed (72 km/h)
  became the speed of the aircraft until the last frame. The same happened to the other totals on that screen (the
  maximum current, say). Both titles are known now. On a recording with no other ground speed the wind used to blow at
  the average speed over the whole video; there is now no wind, and the sound step says so.
- The motor sounded while it was stopped. The decoder read only a number after the throttle icon, so a recording that
  shows `STOP`, `IDLE` or `DARM` there (or a negative percentage) had no reading for those frames, and the sound held
  the last throttle through them. The frames before the first reading were also given the first reading. A
  recording that began with `STOP` on the screen had the motor at the first percentage seen for those seconds, and a
  flight whose throttle shows ` -1` while gliding had it at the last positive value. The words are now read as a
  throttle of 0, a negative percentage as shown, and the throttle is 0 until its first reading.
- The grid of the OSD cells (the one for hiding elements by clicking) stayed on the previews of the SRT data step and
  of the sound step when the choice of hiding elements was left on. It is on the picture of the OSD step only.
- A motor sound that finished being made after the user had moved to another step started playing there. It is
  not played.
- A video with no `.osd` file, or with an OSD of a firmware without telemetry, could not go past the sound step: the
  sound was on by default and its box could not be unticked.
- A picture could not be made at the very end of the video, so dragging the preview slider there showed an error.
- A second run over a folder tried to render the videos that the first run had written.
- The tests of the window crashed one run in five with the GPU renderer; they use the software renderer now.

- Project skeleton: Cargo workspace with `flight-replay-core` and `flight-replay`, Makefile, license files,
  dependency policy and continuous integration.
