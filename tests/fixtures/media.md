# Playback fixtures

The playback files contain synthetic video and silent audio, not recordings.
They were generated with GStreamer's test sources or FFmpeg's test filters:

- `playback.webm`: 5 seconds of the GStreamer ball test pattern, VP8.
- `playback.wav`: 1.2 seconds of 8 kHz mono PCM silence.
- `playback.mp4`: 4 seconds of FFmpeg's `testsrc2`, H.264 with silent AAC.

The Rust playback tests use a fake audio sink so they don't play sound or
require an audio device.
