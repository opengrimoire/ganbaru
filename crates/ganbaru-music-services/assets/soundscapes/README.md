# Soundscape recordings

These are the soundscape layers that ship as recordings. All other built-in layers are generated in `ganbaru-soundscape-synthesis`. People in a room do not sound real when code generates them, so the two rooms with people are real places.

Both recordings come from the radio aporee collection on archive.org. They are published there with the [Public Domain Mark 1.0](https://creativecommons.org/publicdomain/mark/1.0/), so the app can ship and change them.

| File | Place | Author and date | Source |
| --- | --- | --- | --- |
| `cafe.ogg` | Restaurant Bella Paulista, São Paulo | Felix Blume, March 2018 | <https://archive.org/details/aporee_39392_45021> |
| `reading-room.ogg` | National Art Library reading room, Victoria and Albert Museum, London | yankrticka, 20 October 2012 | <https://archive.org/details/aporee_15093_17609> |

## Processing

Each file is a seamless stereo loop at 48 kHz in Ogg Vorbis, quality 3. The sample rate is the rate of the generated layers.

- `cafe.ogg` is 150 s from 200 s into the recording, with a crossfade of 6 s at the seam. Filters remove the rumble below 80 Hz, and a limiter holds sudden clatter near the level of the room.
- `reading-room.ogg` is 114 s from 12.6 s into the recording, with a crossfade of 5 s at the seam. Filters remove the rumble below 90 Hz, the stereo image is wider, and gentle compression with a limiter keeps coughs and chairs soft.
- Both target a loudness of -24 LUFS.

## Requirements for a new recording

- The license permits redistribution and changes, and this file and `third-party-notices/other.txt` name the source.
- No word is understandable, because speech is what distracts most.
- Nothing stands out: no sudden hit, no close voice, and no music.
- The loop is longer than a minute and has no audible seam.
