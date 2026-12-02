# Making levels with XIIIEd: OXKit and XIIISoundBank

XIIIEd, the level editor that came with XIII, can make levels for OpenXIII. Two small tools
help with that:

- **OXKit** (`OXKit.u`): new objects for XIIIEd. A level made with them plays in the original
  XIII **and** in OpenXIII, so you can share it with everyone. You only fill in fields in the
  actor properties window: no code.
- **XIIISoundBank** (`XIIISoundBank.exe`): puts your own WAV or OGG sounds into your level's
  sound bank, so that XIIIEd can pick them like the game's own sounds, in both games.

In OpenXIII, levels and sounds of the kit work in the **improved build** (the one with mods).
The example mod `Mods/_Examples/my-oxkit-level` shows the layout of such a mod. The kit's
UnrealScript sources are in [xiiied-kit/](xiiied-kit/README.md).

## Installing

1. Copy `OXKit.u` into your XIII `System` folder (the one with `XIIIEd.exe`). The file is in
   `Mods/_Examples/my-oxkit-level/maps`.
2. In `XIII.ini` (or the ini XIIIEd uses), section `[Editor.EditorEngine]`, add a line
   `EditPackages=OXKit` after the other `EditPackages` lines.
3. Start XIIIEd. In the Actor Class browser you now find `OXSequence` and `OXSound`.

Note: the XIIIEd that comes with the Steam and GOG versions of XIII does not start (an
error about `GCurrentCDInd` in `Core.dll`). It starts once the unofficial XIII patch 1.5 is
installed, which brings a matching `Core.dll` and `XIIIEd.exe`.

## OXSequence: a list of steps played in order

Place an `OXSequence` anywhere in the level (it is invisible in the game).

Fields (category **OXSequence**):

| Field | What to put |
|---|---|
| `Tag` (Events) | The event that starts the sequence, e.g. `IntroStart`. Fire it from a trigger's `Event`. |
| `Steps` | The list of steps (see below). |
| `PlayCount` | How many times the list is played when started. 1 = once. **0 = again and again** (a loop). |
| `bStartAtLevelStart` | True: starts by itself when the level begins (no trigger needed). |
| `bOnlyOnce` | True: once it has played, later triggers are ignored. |

While a sequence is playing, triggering it again does nothing.

### Adding a step

In `Steps`, click **Add**: a new line `[0]` appears. Click the `+` in front of it to open it,
then click `Kind` and pick the kind of step in the drop-down list (`Step_Wait`,
`Step_Message`...). Fill only the fields of that Kind (table below); the other fields of the
line are ignored. `Insert` adds a line before this one, `Delete` removes it.

The fields are listed in alphabetical order. A number field left at 0 takes the default given
in the table.

### The kinds of steps

| Kind | What it does | Fields it reads |
|---|---|---|
| `Step_Wait` | Pause the sequence. | `Seconds`: how long (0.5 = half a second). |
| `Step_TriggerEvent` | Fire an event, like a trigger's `Event`. | `EventName`: the `Tag` of the actors that must react (doors, movers, Cine2 characters, another OXSequence...). |
| `Step_Message` | Show a text on screen, exactly like the game's MessageTrigger. The sequence does not wait for it. | `Text`: the text. `Duration`: seconds on screen (0 = 5). |
| `Step_PlaySound` | Play a sound, heard from an actor's position. | `GameSound`: a sound picked in the Sound browser (a sound of the game, or your own one made with XIIISoundBank); works in both games. `FromActorTag`: `Tag` of the actor the sound comes from (empty: the OXSequence). `WaveFile` (**OpenXIII only**): a `.wav`/`.ogg` in the mod's `sounds` folder, played instead of `GameSound`. `bWaveLoop`, `WaveVolume` (OpenXIII only): repeat the WAV; its volume from 0 to 1 (0 = 1). |
| `Step_MoveTo` | A character walks in a straight line to a place. | `CharacterTag`: `Tag` of the character (unique). `DestinationTag`: `Tag` of the actor to walk to (a PathNode, a Keypoint...). `Speed`: walking speed (0 = the character's own). `StopDistance`: stops this close (0 = 40). `bWaitUntilArrived`: True = the sequence waits until the character is there. `WalkAnim`, `StopAnim`: animations while walking and once there (empty: the Cine2's `WalkAnim` and `WaitAnim`). `TimeLimit`: gives up after this many seconds (0 = 30). |
| `Step_PlayAnim` | A character plays one of its animations. | `CharacterTag`. `AnimName`: the animation (see the mesh in the Animation browser). `Rate`: speed (0 = 1). `BlendTime`: seconds to blend from the previous animation. `bLoop`: plays again and again. `bWaitUntilEnd`: the sequence waits until it is over (not with `bLoop`). |
| `Step_WaitForEvent` | Pause the sequence until an event happens (a trigger touched, an enemy killed with this `Event`...). | `EventName`: the event to wait for. |
| `Step_Objective` | Complete an objective of the level, exactly like the game's XIIIGoalTrigger (only main objectives count; when all are done the level ends as usual). | `GoalNumber`: number in MapInfo > Objectifs (0 = the first one). |

Every line also has a `Note` field: free text for you, the game ignores it.

`Step_MoveTo` is for characters that are not busy: a Cine2 that is not playing its own script,
or a character without AI orders. Make sure nothing blocks the straight line, and try the walk
in the game: a slow walker can drop through small gaps of the floor that a fast one steps over
(the original game does the same). A Cine2's own speed, once the level has a player, is its
`InitialSpeed` times 600 (often slow: 0.15 gives 90); set `Speed` for another one. (A Cine2 that
plays its own script moves with its `MovSeq` lines; to start such a script, use
`Step_TriggerEvent`.)

## OXSound: a sound placed in the level, switched on and off

Place an `OXSound` where the sound must come from (category **OXSound**):

| Field | What to put |
|---|---|
| `GameSound` | A sound of the game, or your own one made with XIIISoundBank. Works in both games. |
| `WaveFile` | **OpenXIII only**: your `.wav`/`.ogg` in the mod's `sounds` folder; plays instead of `GameSound`. |
| `bLoop` | OpenXIII only: the WAV plays again and again. (A game sound loops if the game made it so.) |
| `Volume` | OpenXIII only: volume of the WAV, 0 to 1. |
| `bInitiallyOn` | Playing when the level starts. |
| `Tag` (Events) | Each time this event is fired, the sound switches: on → off, off → on. |

How far it is heard: the **RollOff** fields every actor has. `SaturationDistance`: full volume
up to this distance; `StabilisationDistance`: from this distance on, the sound stays at
`StabilisationVolume` (in dB, -40 by default).

## Your own sounds in both games (XIIISoundBank)

`GameSound` can be **your own sound**, heard in the original XIII and in OpenXIII. The tool
`XIIISoundBank.exe` puts your WAV or OGG files into your level's sound bank and makes a sound
package you open in XIIIEd. You write no code: one small text file.

How it works, in short: every level loads the sound bank named after its **Title**
(`Sounds\PC\<Title>.hxc`). The tool copies the bank of a game level of your choice (so you keep
its music, ambience and effects) and adds your sounds to the copy, under your level's Title.

The tool is built from the crate `crates/openxiii-soundbank` of this repository
(`cargo build --release -p openxiii-soundbank` gives `XIIISoundBank.exe`).

### 1. Give your level its own Title

In XIIIEd: **View > Level Properties** (LevelInfo) > **LevelInfo > Title**: a new name, for
example `MyMap` (letters and digits). It must not be the title of a level of the game.

### 2. Make a sound kit folder

1. Make a new folder **outside** the XIII folder, for example `Documents\MyMapSounds`.
2. Put `XIIISoundBank.exe` and your sound files (`.wav` or `.ogg`) in it.
3. Double-click `XIIISoundBank.exe` once: it writes an example `soundbank.txt` and stops.
4. Open `soundbank.txt` with Notepad and fill it in:

```
Title = MyMap
BaseBank = Plage01
Package = MyMapSounds

alarm.wav  loop  volume=80
radio.ogg  2d
door_creak.wav
```

| Line | What it means |
|---|---|
| `Title` | Your level's Title (step 1). |
| `BaseBank` | The game level whose sounds your level keeps (music, ambience, effects): `Plage01`, `Banque01`... (a file name of `XIII\Sounds\PC` without `.hxc`). |
| `Package` | The name of the sound package you will open in XIIIEd. |
| `Game` | Only if the tool says it cannot find your XIII folder: `Game = C:\...\XIII`. |
| one line per sound | The file name, then any of: `loop` (repeats until stopped), `2d` (not heard from a place in the level: same volume everywhere, like music or a radio message), `volume=50` (percent, 100 = as recorded). |

The name of each sound in XIIIEd is its file name without `.wav`/`.ogg` (`alarm`,
`radio`, `door_creak`). Sounds heard from a place in the level are made mono automatically.

5. Double-click `XIIISoundBank.exe` again. It shows what it did (also saved in
   `Output\report.txt`) and writes:
   - `Output\Sounds\PC\MyMap.hxc` (the level's bank),
   - `Output\Sounds\MyMapSounds.uax` (the sound package).

The tool never writes in the XIII folder.

### 3. Copy the result into XIII

Copy the `Sounds` folder of `Output` into your XIII folder (the one with `System`, `Maps`,
`Sounds`): Windows merges it with XIII's own `Sounds` folder and adds the two files.
Both games use the same two files.

Each time you add or change a sound: edit `soundbank.txt`, run the tool, copy again.
A sound keeps the same name and label as long as its file name stays the same, so what you
already picked in XIIIEd stays right. (Renaming a file makes a new sound: pick it again.)

### 4. Pick your sounds in XIIIEd

1. Sound browser: **File > Open**, choose `XIII\Sounds\MyMapSounds.uax`. Your sounds are listed.
2. Select one, then in an `OXSound` or a `Step_PlaySound` line click `GameSound` and **Use**.
   Leave `WaveFile` empty.
3. Loop and volume come from `soundbank.txt`; how far it is heard comes from the actor's
   RollOff fields (see OXSound above).

Typing `Sound'MyMapSounds.alarm'` in `GameSound` also works once the package is open.

Good to know: the base level's spoken lines (dialogue) are tied to that level's name and may not
play under your new Title; music, ambience and effects stay.

## Your level in OpenXIII: a mod folder

In OpenXIII, a kit level is a mod (see [the modding guide](README.md)). The example
`Mods/_Examples/my-oxkit-level` shows the layout:

```
Mods/
  my-oxkit-level/
    mod.toml           the name of the mod (open it with Notepad and change the name)
    maps/OXKit.u       the kit (the same file you put in XIII\System for XIIIEd)
    maps/MyLevel.unr   your level saved from XIIIEd
    sounds/beep.wav    your WAV or OGG files, for the WaveFile fields
```

Copy the `my-oxkit-level` folder from `Mods/_Examples` into `Mods`, rename it if you like, then
put your files in it. In XIIIEd, type only the file name in `WaveFile`, for example `beep.wav`.
After adding or changing a WAV, start OpenXIII again. Sounds made with XIIISoundBank need
nothing more: OpenXIII reads them from the XIII folder, like the original.

## Testing your level

- In the original: as usual (Ctrl+P in XIIIEd). The `XIII.log` file shows one line per step
  (`OXKit t=... step N ...`), handy to find a mistake.
- In OpenXIII: first make a copy of `XIII\System\Default.ini`. Then, in `Default.ini`, section
  `[URL]`, set `EXEName=` to the full path of OpenXIII's exe, for example
  `EXEName=C:\Games\OpenXIII\XIII.exe`. Ctrl+P in XIIIEd now saves your level as
  `XIII\Maps\Autoplay.unr` (as before) and plays it in OpenXIII, with your mods. Put your backup
  `Default.ini` back (or `EXEName=XIII.exe`) to test in the original again.
- If something goes wrong in OpenXIII, `openxiii-log.txt` in OpenXIII's settings folder
  (`%APPDATA%\OpenXIII` on Windows) has the same `OXKit` lines.

## Sharing your level

- For players of the original: the `.unr` map (in `Maps`), `OXKit.u` (in `System`), and, if you
  made sounds with XIIISoundBank, `Sounds\PC\MyMap.hxc` and `Sounds\MyMapSounds.uax`.
- For players of OpenXIII: your mod folder (the map and `OXKit.u` in `maps`, your WAV files in
  `sounds`), plus the two XIIISoundBank files if you made some.

## Example: a small scene

1. A trigger near a door, `Event = DoorScene`.
2. An OXSequence with `Tag = DoorScene`, `bOnlyOnce = True`, and these lines in `Steps`:
   1. `Step_Message`, `Text = Someone is coming...`
   2. `Step_PlaySound`, `GameSound` = a footstep sound, `FromActorTag = Guard1`
   3. `Step_MoveTo`, `CharacterTag = Guard1`, `DestinationTag = DoorSpot`, `bWaitUntilArrived = True`
   4. `Step_PlayAnim`, `CharacterTag = Guard1`, `AnimName` = a "look around" animation
   5. `Step_Wait`, `Seconds = 2`
   6. `Step_TriggerEvent`, `EventName = OpenTheDoor` (the door's Tag)
   7. `Step_WaitForEvent`, `EventName = GuardDead` (the guard's `Event`)
   8. `Step_Objective`, `GoalNumber = 1`

## Not checked yet

The Sound browser's Play button (the editor may not load your level's bank).
