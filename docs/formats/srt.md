# Walksnail SRT files

The goggles write an SRT subtitle file next to each video. Each cue holds the link data for its moment:

```text
1
00:00:00,000 --> 00:00:00,150
Signal:4 CH:7 FlightTime:0 SBat:15.9V GBat:7.8V Delay:37ms Bitrate:25.0Mbps Distance:2m
```

| Field | Meaning | Unit in the text |
|-------|---------|------------------|
| `Signal` | Signal level | none |
| `FlightTime` | Flight time | seconds |
| `SBat` | Aircraft battery voltage | V |
| `GBat` | Goggles battery voltage | V |
| `Delay` | Video latency | ms |
| `Bitrate` | Video bitrate | Mbps |
| `Distance` | Distance from the goggles | m |

Newer firmware writes a second kind of line, the diagnostic one, and some files hold nothing else:

```text
CH:3 MCS:4 SP[ 38 152  37 145] GP[ 51  49  62  49] GTP:29 ... GSNR:22.0 SSNR:10.0 Gtemp:71 Stemp:53 Delay:37ms Frame:58  Gerr:0 SErr:0 10, ...
```

| Field | Meaning | Unit in the text |
|-------|---------|------------------|
| `Delay` | Video latency | ms |
| `GSNR`, `SSNR` | Signal to noise ratio at the goggles (`G`, ground) and at the aircraft (`S`, sky) | dB, none in the text |
| `Gtemp`, `Stemp` | Temperature of the goggles and of the video transmitter | degrees Celsius, none in the text |

`CH` (the video channel) is in both kinds of line and is not read: nothing draws it.

The prefix `G` or `S` is the same one the other fields use (`GBat`, `SBat`), and the readings agree with it (`Stemp`
falls from 53 to about 40 once the aircraft flies and is cooled by the air, `Gtemp` stays near 72). Walksnail does not
document the format, so this is read from recordings. The other fields of the line (`SP`, `GP`, `MCS`, the frequencies)
are not read, and neither is the bare number after `SErr`, which may be the bitrate.

A line is data when it holds at least one of the fields above, so a file may use either kind or both. Lines are read
with the units removed. A field the line does not hold, or that cannot be read, is absent (`None`), and it is left out
of the picture: the diagnostic line has no signal, battery, bitrate or distance, and the plain line has no temperature
or signal to noise ratio. Files may use Windows line endings.
