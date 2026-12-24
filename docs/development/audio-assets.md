# Packaged audio assets

Ganbaru packages short sounds for Calendar reminders, Pomodoro attention and completion states, and future response-completion cues. This document gives the format, conversion, and playback rules for those assets.

## Packaged format

Files under `apps/client/static/sfx/` use:

- WAV container.
- Signed 16-bit little-endian PCM.
- Stereo channels.
- 48 kHz sample rate.

Source material that you download or record can use another format. Convert it before packaging.

The fixed format avoids inconsistent runtime decoding and needless low-quality resampling on the normal desktop output path. This rule does not apply to user-owned Music files, which keep their own source format.

## Conversion

1. Convert the file with FFmpeg and the high-quality `soxr` resampler:

   ```bash
   ffmpeg -y -hide_banner -loglevel error -i input.ext -af aresample=resampler=soxr:precision=28:dither_method=triangular_hp -ar 48000 -ac 2 -c:a pcm_s16le apps/client/static/sfx/name.wav
   ```

2. Verify the result:

   ```bash
   file apps/client/static/sfx/*
   ```

   The expected shape is:

   ```text
   RIFF (little-endian) data, WAVE audio, Microsoft PCM, 16 bit, stereo 48000 Hz
   ```

## Playback boundary

A dedicated Rust app-sound service plays packaged attention sounds. It is separate from the user's Music player, and it recovers from output-device errors.
Notification sounds do not change the Music source, queue, pause, seek, rate, mute, or saved volume.

Pomodoro terminal completion can temporarily duck and pause active Music, because the completion cue is the primary signal that the event ended. It restores the prior playback and volume only when that orchestration still owns the temporary change. The ducked value never replaces the saved user volume.

## Maintenance

- Keep all packaged attention sounds in the declared format.
- Validate new assets through the actual app-sound path, not only an external player.
- Keep source attribution and licensing in sync with the user-visible credits.
- Do not replace packaged attention sounds with browser-generated notification sounds.
- When you change the sound service, test output-device recovery and Music ducking.
