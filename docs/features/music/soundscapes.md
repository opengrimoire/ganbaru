# Soundscapes

**Implemented on desktop and Android.** A soundscape is a named mix of non-music layers that a native audio engine plays alongside Music. Platforms without the engine omit these controls.

The UI uses only two words: Soundscapes (Paisajes sonoros) for the mixes that play, and Layers (Capas) for their parts. It never says "background sound", because music plays in the background too. It has no separate preset, sound, or group concepts.

## Playback

Only soundscapes play, one at a time. A soundscape has no volume of its own: it plays at the Music volume times the soundscape level, even while Music is paused or empty. Muting Music silences both.

- The soundscape level is a slider from -100% to +100%, a multiplier from 0 to 2 where 0% matches Music. Output never exceeds full scale.
- A level change saves into the soundscape, so it starts at the same level next time.
- New soundscapes start at 0%. The seeded rains start at -50% (Rain (heavy)), -25% (Rain (moderate)), and +25% (Rain (soft)).
- Layers share the soundscape's output in proportion to their levels, so a mix never clips and a quiet layer takes little from the others.
- Like Music, a soundscape never resumes on its own after an app launch or vault switch. The last soundscape stays selected until it plays again.
- On Android, the phone's media volume is the Music volume, so the soundscape plays at its level beneath it. Mute still silences both.

The preference `Pause if music is paused` (on by default) links the soundscape to Music pauses in one direction.

- Any Music pause pauses a playing soundscape.
- Resuming Music resumes the soundscape only if that pause paused it. A soundscape the listener paused stays paused.
- Pausing or resuming the soundscape alone never affects Music.
- A soundscape paused with Music is not recovered as interrupted output.
- Queue end, errors, and stopping Music are not pauses.

On Android, a soundscape keeps playing with the screen off and the app in the background. It has its own notification to pause, resume, or stop it. It follows audio focus like Music: another app taking audio pauses it, a short interruption silences it until the interruption ends, and unplugging headphones pauses it.

One volume control and soundscape-only playback are deliberate. Listeners never balance two absolute volumes or rebuild a layered selection by hand.

## Layers

Three generated layers are named for what they are: Noise (brown), Noise (pink), and Noise (white), so they stay together when layers sort by name. The seeded rain soundscapes give them their rain character, from soft (brown) to heavy (white).

Users can add their own local audio loops as layers, with a chosen name and icon from the playlist icon picker.

- On desktop, original files stay in place.
- Android copies the picked file, up to 256 MiB, into app-private storage. A copy that is gone reads as a missing file.
- The user repairs a missing file by choosing a new location on the current device.
- Editing a layer's name or icon never requires the file.

The builder alone manages layers, in one list with generated layers first. Pressing a layer there plays it on its own, outside every soundscape, and pressing it again stops it.

- A layer playing on its own replaces the playing soundscape, which stays chosen but silent.
- A layer playing on its own is never saved, so it does not come back after a restart. Pausing it stops it.
- The soundscape level is in standby while a layer plays on its own.
- A layer never becomes a soundscape. Only New soundscape creates soundscapes.

## Mixing

A soundscape mixes up to 16 layers. Each layer has a level from 0 to 100 within the mix, and the soundscape has its overall level relative to Music. Each generated layer starts with a one-layer rain soundscape, so the soundscape controls are never empty.

The builder creates and edits soundscapes in a modal editor, which asks before it discards unsaved changes.

- While the editor is open, Music and the soundscape pause and the draft plays as an isolated preview. The user can turn the preview off.
- Adding or removing a layer in the draft never restarts the layers it keeps.
- The preview never changes what is playing. Saving or leaving brings back exactly what was playing.
- While the preview plays, nothing behind the editor shows as playing.

Projects and events choose a soundscape for any phase.

## Storage

The vault stores layer definitions, soundscapes with their level and ordered layers with levels, and the active soundscape with whether it should play. Internal names call soundscapes presets and layers soundscape definitions.

- Local file locations stay in device-local app state, never in the vault. A copied vault, or another device in sync, shows another device's local layers as missing until a file is chosen here.
- Soundscapes, their layers, and levels replicate between devices.
- Concurrent edits to one soundscape can merge to more than 16 layers. All of them stay and remain editable, and the first 16 available in order play. No edit adds a layer past 16.
- Deleting a layer removes it from every soundscape on every device. It never deletes the layer's file.
- A soundscape left without layers stays, so phases that use it report it as unavailable instead of silently changing meaning.
- Removing a soundscape leaves the phases that used it unavailable until another one is chosen.

## Automation

Phase automation replaces what the listener was playing with one specified soundscape. [Music automation](automation.md) owns these rules, and [Playback](playback.md) owns how startup treats saved automatic intent.
