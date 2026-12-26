# Encode benchmark

Reference: 20 s, 1920x1080, 30 fps, testsrc2 + noise. Target: 8.2 MB -> 3230 kbps video + 128 kbps audio.

| Path | Time | Speed vs medium | fps | Size | VMAF (8 s) | Note |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| x264 medium (old default) | 7.7 s | 1.00x | 77.5 | 8.09 MB | 92.93 | baseline |
| x264 fast | 6.5 s | 1.18x | 91.6 | 8.08 MB | 92.05 |  |
| x264 faster (current default) | 6.0 s | 1.30x | 100.7 | 8.10 MB | 92.83 |  |
| x264 veryfast | 4.7 s | 1.64x | 127.2 | 8.11 MB | 91.67 |  |
| x264 superfast | 4.1 s | 1.89x | 146.2 | 8.15 MB | 91.08 |  |
| x264 ultrafast | 3.4 s | 2.29x | 177.5 | 8.12 MB | 90.41 |  |
| x264 medium @ 720p | 6.6 s | 1.17x | 90.3 | 8.03 MB | 88.06 | lower resolution |
| NVENC p7 (best quality) | 3.2 s | 2.41x | 187.0 | 8.62 MB | 94.15 | GTX 1650 |
| NVENC p5 (balanced) | 2.9 s | 2.71x | 209.5 | 8.91 MB | 93.18 | GTX 1650 |
| NVENC p1 (fastest) | 2.9 s | 2.64x | 204.8 | 8.48 MB | 93.97 | GTX 1650 |
| NVENC p5 @ 720p | 2.9 s | 2.67x | 207.1 | 8.71 MB | 89.14 | GTX 1650 + lower resolution |
| stream copy (input already < 10MB) | 0.0 s | 193.50x | - | 0.74 MB | 100.00 | no quality loss, size unchanged |

VMAF is computed on the first 8 seconds against the uncompressed-quality reference.
Stream copy is only valid when the source already fits under Discord's limit;
it does not reduce the file size.
