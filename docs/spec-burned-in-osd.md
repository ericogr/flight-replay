# Spec: telemetry from the picture, statistics and CSV export

Status: **implemented, first version** (2026-12-23). The boxes of section 12 say what is done and verified.

## 1. Problem

Flight Replay takes its telemetry from the `.osd` file that Walksnail Avatar records next to the video. The Caddx
Ascent writes one video file with the OSD already in the picture, and no `.osd` or `.srt`. For such a video the
program cannot make the motor sound today.

## 2. Goals

1. Read **everything that can be read**, from the `.osd` or from the picture: the flight controller OSD and what the
   goggles draw themselves.
2. Use it for the motor sound, as the telemetry of an `.osd` file is used.
3. Show **statistics** of the flight.
4. Export the data as **CSV**.

Statistics and CSV work with both sources, and do not need a render.

The program is used by different people: nothing may assume a position, a set of elements, a resolution or a font.

## 3. The source is chosen by the files, not by the brand

| What the user loads | Telemetry comes from | OSD layer | Identification screen |
|---|---|---|---|
| Video with `.osd` | the `.osd` (as today) | drawn by the program | not shown |
| Video without `.osd`, OSD in the picture | the picture | already there, not drawn | shown |
| Video without `.osd`, no OSD in the picture | nothing | not available | says that no OSD was found |

The `.srt` is independent: without it the SRT layer is left out, as today.

## 4. User flow (video without `.osd`)

1. **Input.** The user loads the video. The program says there is no `.osd` and asks where the OSD is: in the picture,
   in a file, or nowhere. The steps of the wizard follow the answer, which is kept for the next such video. It is asked
   and not detected: a wrong guess would confuse the users who do have an `.osd`.
2. **Reference frame.** The user moves along the video and chooses a frame where the OSD shows the layout used in
   flight. The program suggests one, taken from the middle of the flight rather than from its start.
3. **Identification screen (new).** The chosen frame with a box around each element found, labelled with what it is
   and the value read. The user:
   - confirms or changes what an element is;
   - marks an element that was not found, and says what it is, or names it if the program has no such column;
   - ignores an element;
   - moves along the video to check the values at other moments.
4. **Teaching characters** (only when the font is unknown): the user types what a marked element shows, and the
   program keeps the pictures of those characters as models.
5. **Reading.** The whole video is read once, with progress and cancel.
6. **Review.** For each element: a graph over time and the share of samples read. Doubtful stretches are marked. The
   user can go back.

### Layout changes

Most pilots keep one OSD layout. Some change it when the flight starts (the case of the first user), and a change in
the middle of a flight is rare but possible. A flight therefore has one or more **layout segments**, each with its
reference frame and its elements. One segment, and two with a change at the start, are the cases to make easy; the
start is still read, because the sound needs it.

- While reading, the program notices that the elements stopped being where they were and marks where that happens.
- For each new segment it detects the elements again and asks the user only about what it cannot tell.
- The user can also choose more reference frames by hand, and adjust where a segment starts.

The result is saved as a **profile** (the layouts, the meaning of each element, the font) and offered for the next
video that matches it.

## 5. Design

```text
video -> FFmpeg (grayscale, sampled) -> grid calibration -> glyph matching -> glyph grid --> existing decoder --+
                                                                 \--> fields assigned by the user -------------+--> Table
```

- **Grid calibration:** cell size and origin, for each video.
- **Glyph matching:** each cell is compared with models of the characters, using the glyph and its dark outline.
  Each reading has a score.
- **Automatic elements:** the matched characters are mapped to INAV glyph codes, so the existing decoder can
  recognize fields by icon and unit, wherever they are.
- **Assigned fields:** an element the user marked is read by its position and type (number, time, text) and goes
  straight to its telemetry column. It wins over the automatic reading. It does not need a readable icon.
- **Goggles' own elements:** they are not on the OSD grid and use another font. They are read as fields of their own,
  with their own models.
- **Something behind a value:** the goggles draw boxes under some values of the OSD. A cell with much more bright in
  it than a character has is compared only over the characters learned on clear cells: nothing is learned from it (a
  sample of it would make anything there look like its character, and those already saved are dropped), a lower score
  is accepted if it is clearly above the next character's, no decimal point is looked for in a whole number, and an
  unreadable cell after a digit leaves the value out. The lower score holds only for numbers and times, and only when
  all ten digits are known: without one of them it is read as another (tried on the real recordings: a 0 as an 8, a 6 as
  a 5). The digits have to be shown by other values on a clear background.
- **Output:** a `telemetry::Table`, the same that `.osd` decoding gives. The sound, the statistics and the CSV only
  see the table.
- **Sampling:** 5 readings a second by default, chosen by the user among 1, 2, 3, 5 and 8, and remembered. It was 2,
  which missed a short burst of throttle. A rate need not divide the frame rate of the video: the frame nearest to each
  instant is taken.
- **Fonts:** models come with the program for the fonts it can get, and the user teaches an unknown one. The license
  is checked before pictures of the Ascent font are distributed.
- **Cleaning:** readings under the score threshold are absent, never zero. Values that are impossible for their type,
  or jump more than the signal can, are dropped. The throttle is the exception to the jumps: it does go up and back
  between two readings, so it is kept as read.
- **Cache:** the readings are stored, so the video is not read again when the program is opened.

Everything except the screen goes in `crates/core`. No new program or network use; FFmpeg stays a separate program.

## 6. Data

**Flight controller OSD:** every column of `telemetry::catalog` that the screen shows (battery, current, consumption,
throttle, attitude, G-force, altitude, speeds, distances, wind, GPS, link, times, flight mode, messages). An element
the program does not know can be named by the user and becomes a column too.

**Goggles and air unit**, from the status line and the corner of the picture:

| Seen on the test recording | Meaning | Column (proposed) |
|---|---|---|
| 7.6V | voltage measured by the VTX, on the aircraft | `vtx_voltage_v` |
| 12.0V | voltage of the VRX or goggles | `vrx_voltage_v` |
| 418m | distance from the base to the aircraft | `link_dist_m` |
| 25.0Mbps | video bitrate | `link_bitrate_mbps` |
| 61ms | latency | `link_latency_ms` |
| free space of the card | status of the card in the receiver | `vrx_sd_free_gb` |
| two blocks with channel and RSSI | not known | **left out** |

The manual of the Ascent VRX Pro
([V1.1](https://cdn.shopify.com/s/files/1/0036/3921/4169/files/Ascent_VRX_Pro_User_manual_V1.1.pdf?v=1786962258),
"On-Screen Interface Introduction") agrees on the voltages, bitrate and latency, and adds:

- the distance is **estimated from the transmission delay** and is wrong under interference. It is shown and exported
  as an estimate;
- there is also a text of status warnings;
- the positions of these elements can be moved by the user ("OSD Positioning"), and the OSD font can be replaced
  ("Custom Font Import"). Neither may be assumed.

It is the manual of one receiver, and its picture of the corner does not match the test recording.

These are never mixed with an OSD value of the same kind (battery voltage, distance to home). The link distance and
the distance to home are close on the frames looked at, which can serve as a check of the reading.

**Not read:** graphic elements with no value (crosshair, horizon).

## 7. Statistics and CSV

### Statistics

A new screen, reachable as soon as there is data, without rendering:

- per signal: minimum, maximum, mean and coverage (`telemetry::Stats` has these);
- of the flight: duration, distance flown, farthest from home, highest altitude, top speeds, consumption (mAh and
  mAh/km), lowest voltage, peak current, peak G, time in each flight mode, worst link quality;
- graphs over time;
- the track from the GPS positions, drawn without map tiles (the program uses no network, `D11`, `D13`);
- of the link: bitrate, latency and RSSI over time and against the distance.

A statistic whose data is missing is not shown as zero: it says why it is missing. One taken from a signal with low
coverage says so.

### CSV

- One row for each instant read, one column for each signal, plus the time from the start of the flight in seconds.
  A flight of several videos is one file, on one timeline.
- A value that was not read is empty, never zero or the previous value.
- UTF-8, comma as separator, point as decimal mark, names of `telemetry::catalog`.
- From the picture only: the user may ask for a column with the reading score of each value.
- The file holds the GPS positions, which show where the pilot flies: the user can leave them out.

## 8. What varies

| Variation | Handling |
|---|---|
| Position and set of elements | Found on each video; a missing element leaves its signal out, with the reason |
| Layout changed during the flight | Layout segments (section 4) |
| Elements of the goggles drawn over the OSD | Read what is visible; the user assigns the field; low coverage is shown, with the advice to move them apart before the next flight |
| Elements of the goggles in another place | Found on each video, as the OSD ones |
| Resolution, aspect | Grid calibration for each video |
| Compression | Score threshold; coverage in the review step |
| OSD font | A set of models for each known font; teaching for an unknown one |
| Units (metric, imperial) | From the unit glyph, or chosen by the user for an assigned field |

## 9. Out of scope for now

- Removing or redrawing the burned-in OSD.
- General OCR of arbitrary text.

## 10. Verified

On an Ascent recording (1280x720, H.264, 60 fps, 14.5 min, INAV), with the program, the values marked by hand:

- The grid is 24x36 pixel cells, origin (6, 6), found by itself, and the same on two compressed recordings.
- The font bundled for INAV does not match the Ascent font, so elements are **not** recognised by themselves. The user
  marks them.
- 30 instants spread over the flight were compared with the picture, at 1 and at 2 readings a second: **no value read
  was wrong**. What was not read was left empty. This needed the two points below.
- A character never taught is taken for a similar one (a 9 of the goggles for a 0 or an 8, a U for an O). A high
  likeness is asked for, and the digits not learned are listed.
- A typing mistake spoils what is learned. It is refused when it contradicts a character already known; a mistake about
  a character not yet known cannot be caught.
- Read in (1 reading a second): OSD numbers 96 to 99 % of the frames; goggles elements 25 to 85 %.
- The throttle, partly behind a box of the goggles, was first read wrong: the same number for most of the flight,
  whatever the picture showed, because samples of it had been learned over the box. Comparing only what was read with
  itself did not show it. With the rule for something behind a value, three recordings (9827 frames at 2 a second)
  agree, wherever both read, with a second method (digit shapes averaged from the GPS digits), whose reads were checked
  by eye on 180 frames picked at random; 17 frames are not read. Not tried: a throttle of 100, resolutions other than
  720p.
- A bright sky behind a value counts as something behind it: 3 readings of the consumption were lost that way.
- 2 readings a second of the whole 14.5 min took 17 s. A second recording (32 min, compressed) read with the same
  marks had the OSD in 89 to 99 % of the frames and its goggles elements in much fewer (10 to 75 %); its values were
  spot-checked (distance, consumption, highest altitude), not compared over 30 instants.

**Not verified:** recordings of other people, other resolutions, fonts and firmwares, a real change of layout during a
flight (tested on drawn pictures only), Windows and macOS.

**Not done:** elements recognised without being marked; new layouts found by themselves (the stretches where the
values were lost are listed); moving the start of a layout; a column with the score of each reading in the CSV;
statistics of the link against the distance; a column of its own for the free space of the card.

## 11. Risks

- One recording is all the evidence. Recordings from other people are needed before general support is claimed.
- An icon covered by the goggles may defeat automatic detection (the throttle of the test recording seems to be).
- Marking and teaching may be too much work for a first use. Profiles and bundled models reduce it.

## 12. Phases and tasks

A box is ticked only for what was verified. Every phase also ends as `CONTRIBUTING.md` says (review, `make check`,
documentation). Phases 1 and 2 do not depend on each other.

**Test material.** A real recording shows the GPS positions and the surroundings of the pilot in the picture, so it is
not committed. Committed tests use a clip the program renders itself from a fixture `.osd` with faked positions
(`D7`). Real recordings are checked locally, with the variables of `docs/build.md`, as the reference checks are.

### Phase 1: statistics and CSV from an `.osd`

- [x] Core: statistics of a flight from a `Table`. Done when unit tests cover each statistic, a missing signal and a
      low coverage.
- [ ] Core: CSV export. Done when tests cover empty values, several videos on one timeline and leaving GPS out.
- [x] Screen: statistics, graphs, track, export button, reachable without a render. Done when the wizard tests reach
      it and export a file, and its pictures were looked at.

### Phase 2: proof of the reading (throwaway code)

- [x] Find the grid with no fixed origin or size. Done when it is right on every local Ascent recording.
- [x] Read whole frames: digits, decimals, icons and units. Done when the values of at least 30 frames spread over a
      flight were compared with what is seen, and the errors and unread fields are listed.
- [x] Try the compressed copies and more than one reading rate, and measure the time of a whole video.
- [x] Decide, with those numbers, whether the design of section 5 holds. Update this spec.

### Phase 3: core reading

- [x] Grid calibration and glyph matching, with scores. Done when tests on the synthetic clip read every value put
      into it.
- [ ] Automatic elements through the existing decoder, and assigned fields, into a `Table`.
- [ ] Layout segments. Done when a synthetic clip that changes layout at the start and in the middle is split at the
      right places.
- [x] Cleaning and cache, with progress and cancel.
- [x] Availability and sound from this source. Done when a video with no `.osd` renders with sound.

### Phase 4: identification screen

- [x] Choice of the reference frame, boxes on the elements, confirm, change, mark and name.
- [x] Teaching characters.
- [ ] Segments: add a reference frame, move where one starts.
- [x] Review with graphs and coverage.
- [x] Profiles: saved and offered again. Done when a second video of the same setup needs no marking.

### Phase 5: goggles and fonts

- [ ] Status line of the goggles, in any position.
- [ ] Check the license of the Ascent font, then bundle it or leave it to teaching.
- [ ] Recordings from other people: other layouts, resolutions and fonts.

## 13. Questions

None open.

### Answered

- **Q1.** Statistics and CSV export are part of the work, with all the data that can be read.
- **Q2.** No identification screen when there is an `.osd`.
- **Q3.** Yes, the layout can change: usually at the start if at all, rarely in the middle of a flight.
- **Q4.** Both: models bundled where possible, taught by the user otherwise.
- **Q5.** The first version reads INAV only from the picture: there is no Betaflight recording of an Ascent to test.
- **Q6.** Sharing profiles is left for later. One user can keep several, chosen by name: nothing picks one by itself.
- **Q7.** 7.6V is the VTX, 12.0V the VRX or goggles, 418m the distance from the base to the aircraft.
- **Q8.** CSV is enough for now; no GPX or KML.
- **Q9.** 2 rows a second by default when reading the picture; with an `.osd`, one row for each of its screens.
- **Q10.** The channel and RSSI blocks are not understood, so they are left out.
