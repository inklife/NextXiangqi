# Sound Effects

Place sound effect files here:

| File | Event |
|------|-------|
| `move.mp3` | Regular piece move |
| `capture.mp3` | Piece capture |
| `check.mp3` | Check (jiang jun) |
| `start.mp3` | Game / linker started |
| `stop.mp3` | Game / linker stopped |

Recommended format: MP3, 16-bit, 44100 Hz, mono, < 100KB each.

Files are bundled via the `res/` directory and served at `/sounds/<file>`.
If a file is missing, the corresponding sound is silently skipped.
