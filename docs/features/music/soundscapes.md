# Soundscapes

**Implemented on desktop and Android.** A soundscape is a named mix of non-music layers that a native audio engine plays alongside Music. Platforms without the engine omit these controls.

The UI uses only two words: Soundscapes (Paisajes sonoros) for the mixes that play, and Layers (Capas) for their parts. It never says "background sound", because music plays in the background too. It has no separate preset, sound, or group concepts.

## Playback

Only soundscapes play, one at a time. A soundscape has no volume of its own: it plays at the Music volume times the soundscape level, even while Music is paused or empty. Muting Music silences both.

- The soundscape level is a slider from -100% to +100%, a multiplier from 0 to 2 where 0% matches Music. Output never exceeds full scale.
- A level change saves into the soundscape, so it starts at the same level next time.
- New soundscapes start at 0%. Seeded soundscapes start at levels that make them about equally loud, except that a heavier rain stays louder than a softer one.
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

The app generates almost all of its layers while they play, so they need no audio files and never repeat like a recorded loop:

- Distant rain, Nearby rain, and Downpour are the rain itself. Distant rain is a dark hush, Nearby rain has clear drops, and Downpour is full and heavy.
- Drops on leaves, Drops on glass, and Drips on pavement are only the drops that hit that surface.
- Thunder, Wind, Running water, and Breaking waves are other weather and water.
- Birdsong, Crickets, and Owl are animals.
- Burning wood is a fire.
- Room ventilation is the air of a quiet room.
- Train wheels is the ride as heard from a seat.
- Noise (brown), Noise (pink), and Noise (white) are plain noise, named for what they are.

Two layers are recordings of real places that ship with the app: People in a café and Reading room.

- Generated voices, cups, and paper sound artificial and even disturbing, so a place with people is always a recording.
- Each recording is public domain, and a loop of about two minutes with no audible seam. The [recordings README](../../../crates/ganbaru-music-services/assets/soundscapes/README.md) names the source and the requirements for a new one.
- A recording starts at a random moment each time, so that it does not always open the same way.
- A device with an older version of the app shows a newer recording as unavailable and plays the rest of the soundscape.

A layer is one thing or one place that the listener can point at, and a soundscape is a scene made of layers.

- A layer never has the name of a soundscape, because the same name for both is confusing.
- No two layers sound alike. A surface layer never contains the rain around it, because the mix adds that rain.
- In the window soundscape, the glass is in the foreground and the rain behind it is quieter. In the forest, the rain leads and the leaves are a quiet detail, as in real life.

Rain is never only noise. Plain noise sounds like frying, because real rain is thousands of separate impacts over a low, steady body. Each rain layer therefore combines a rolled-off body with random drops of different size, pitch, distance, and direction.

A drop must sound like the material that it hits. No drop has a note, because a drop with a note sounds like plastic or metal.

- Pavement gives a flat, bright smack with fine spatter.
- Glass moves as a whole pane, with hundreds of small resonances and no single note.
- Leaves give a soft tick that stays under the rain.
- Many small drops always fall between the clear ones, because drops out of silence sound artificial.

Thunder is built from the shape of a lightning channel, because that shape makes the claps and the rolls. Every strike is different, gets duller as it rolls away, and rests in silence before the next one. Strikes stay kilometers away and swell from a murmur, so that thunder never startles a person who works or sleeps.

The other sounds also exist to help a person concentrate, so none of them asks for attention.

- No word of the people in a recording is understandable, because speech is what distracts most.
- Animals sing at different distances, and no phrase repeats exactly.
- Snaps of a fire and rail joints stay close to the level of the sound around them.
- Keyboard typing and clocks are not included, because many people find them irritating.

Users can add their own local audio loops as layers, with a chosen name and icon from the playlist icon picker.

- On desktop, original files stay in place.
- Android copies the picked file, up to 256 MiB, into app-private storage. A copy that is gone reads as a missing file.
- The user repairs a missing file by choosing a new location on the current device.
- Editing a layer's name or icon never requires the file.

The builder alone manages layers, in one list with the layers of the app first. Pressing a layer there plays it on its own, outside every soundscape, and pressing it again stops it.

- A layer playing on its own replaces the playing soundscape, which stays chosen but silent.
- A layer playing on its own is never saved, so it does not come back after a restart. Pausing it stops it.
- The soundscape level is in standby while a layer plays on its own.
- A layer never becomes a soundscape. Only New soundscape creates soundscapes.

## Mixing

A soundscape mixes up to 16 layers. Each layer has a level and a variation from 0% to 100% within the mix, and the soundscape has its overall level relative to Music.

Variation makes a layer drift, swell, and calm down by itself at random moments while it plays.

- It works on every layer, including the user's own files, and each layer moves independently of the others.
- 0% keeps the layer steady, and a layer that the user adds starts there.
- A generated layer also changes character with it: a stronger moment of rain has more drops, not only more volume.
- A recording or a layer from a file changes only in volume, and never beyond full scale.
- A layer that plays on its own from the builder has no variation, so the user hears the plain layer.

Thunder and Owl come now and then, so they also have a usual pause, from 15 seconds to 30 minutes. The pause is an average, and each rest is random around it, so the next sound is never predictable. A layer that the user adds starts at 30 seconds.

New vaults start with fifteen soundscapes with some variation. Coffee shop is one recording, and each of the others is a mix of two to five layers:

- Rain: Rain (soft), Rain (moderate), Rain (heavy), Rain (window), Rain (forest), and Thunderstorm.
- Water: Stream and Ocean waves.
- Outdoors: Forest morning, Summer night, and Campfire.
- Indoors: Fireplace, Coffee shop, Library, and Night train.

Thunder in the forest is quiet and very rare, with a usual pause of ten minutes, and thunder in the thunderstorm rests about half a minute.

The builder creates and edits soundscapes in a modal editor, which asks before it discards unsaved changes.

- While the editor is open, Music and the soundscape pause and the draft plays as an isolated preview. The user can turn the preview off.
- Adding or removing a layer in the draft never restarts the layers it keeps, and level, variation, and pause changes are heard at once.
- The preview never changes what is playing. Saving or leaving brings back exactly what was playing.
- While the preview plays, nothing behind the editor shows as playing.

Projects and events choose a soundscape for any phase.

## Storage

The vault stores layer definitions, soundscapes with their level and ordered layers with levels, variations, and pauses, and the active soundscape with whether it should play. Internal names call soundscapes presets and layers soundscape definitions.

- Local file locations stay in device-local app state, never in the vault. A copied vault, or another device in sync, shows another device's local layers as missing until a file is chosen here.
- Soundscapes, their layers, levels, variations, and pauses replicate between devices. A level, a variation, and a pause changed on different devices all survive.
- Concurrent edits to one soundscape can merge to more than 16 layers. All of them stay and remain editable, and the first 16 available in order play. No edit adds a layer past 16.
- Deleting a layer removes it from every soundscape on every device. It never deletes the layer's file.
- A soundscape left without layers stays, so phases that use it report it as unavailable instead of silently changing meaning.
- Removing a soundscape leaves the phases that used it unavailable until another one is chosen.

## Automation

Phase automation replaces what the listener was playing with one specified soundscape. [Music automation](automation.md) owns these rules, and [Playback](playback.md) owns how startup treats saved automatic intent.
