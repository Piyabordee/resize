# Encode benchmark

Reference: 20 s, 1920x1080, 30 fps, testsrc2 + noise. Target: 18.2 MB -> 7326 kbps video + 128 kbps audio.

| Path | Time | Speed vs medium | fps | Size | VMAF (8 s) | Note |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| x264 medium (old default) | 9.8 s | 1.00x | 61.0 | 17.75 MB | 81.72 | baseline |
| x264 fast | 8.6 s | 1.14x | 69.6 | 17.63 MB | 80.76 |  |
| x264 faster (current default) | 8.0 s | 1.23x | 75.4 | 17.37 MB | 82.80 |  |
| x264 veryfast | 5.6 s | 1.75x | 106.8 | 17.44 MB | 79.50 |  |
| x264 superfast | 4.6 s | 2.14x | 130.8 | 17.71 MB | 89.81 |  |
| x264 ultrafast | 3.3 s | 3.02x | 184.0 | 17.81 MB | 95.37 |  |
| x264 medium @ 720p | 8.7 s | 1.13x | 69.2 | 17.92 MB | 86.89 | lower resolution |
| NVENC p7 (best quality) | 3.4 s | 2.93x | 178.6 | 18.75 MB | 97.84 | GTX 1650 |
| NVENC p5 (balanced) | 3.4 s | 2.93x | 178.8 | 18.57 MB | 97.45 | GTX 1650 |
| NVENC p1 (fastest) | 3.1 s | 3.21x | 196.3 | 17.90 MB | 97.97 | GTX 1650 |
| NVENC p5 @ 720p | 3.3 s | 2.97x | 181.2 | 18.78 MB | 90.32 | GTX 1650 + lower resolution |
| stream copy (input already < 20MB) | 0.1 s | 196.60x | - | 0.74 MB | 100.00 | no quality loss, size unchanged |

VMAF is computed on the first 8 seconds against the uncompressed-quality reference.
Stream copy is only valid when the source already fits under Discord's limit;
it does not reduce the file size.
