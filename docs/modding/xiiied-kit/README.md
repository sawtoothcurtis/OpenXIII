# OXKit sources

The UnrealScript sources of `OXKit.u`, the XIIIEd kit described in
[../xiiied-kit.md](../xiiied-kit.md). The package is plain UnrealScript for the original XIII
engine: the same `OXKit.u` works in XIIIEd, in the original game and in OpenXIII (which loads it
from a mod's `maps` folder). A built copy comes with OpenXIII in
`Mods/_Examples/my-oxkit-level/maps/OXKit.u`.

| Class | What it is |
|---|---|
| `OXSequence` | Placeable: a list of steps (`OXStepLine` structs, picked by their `Kind`) played in order when its Tag is triggered or at level start. |
| `OXSound` | Placeable: a sound switched on and off by its Tag. `GameSound` in both games; `WaveFile` (a mod's WAV/OGG, looped and/or quieter) in OpenXIII. |
| `OXEventWaiter` | Not placeable: used by the `Step_WaitForEvent` step. |

Steps are an array of structs rather than `editinlinenew` objects because XIIIEd shows no
**New** button for inline objects; a struct line with a drop-down `Kind` can be filled in the
properties window.

## Building OXKit.u

With the original game's `UCC.exe`, in a **copy** of the XIII `System` folder (UCC writes
`.u` files and an ini there):

1. Put the `OXKit` folder (with its `Classes` subfolder) next to that `System` copy, beside the
   game's other package folders.
2. Make an ini for the build, for example `Kit.ini`, a copy of `XIII.ini` whose
   `[Editor.EditorEngine]` section ends with `EditPackages=OXKit`.
3. From the `System` copy: `UCC.exe make -ini=Kit.ini`. It must end with
   `Success - 0 error(s), 0 warnings` and write `OXKit.u`.

Delete the old `OXKit.u` of that folder before building again: UCC only builds packages that
are missing.

Script packages refer to their classes by name: once levels use `OXKit.OXSequence` and its
fields, keep the class names, field names and the order of the `EOXStepKind` values.

## How OpenXIII plays it

- A mod's `maps/*.u` files are loaded after the game's own script packages (improved build).
- `OXSound.FindWave` asks for `DynamicLoadObject("Mod.<file name>[#loop][#vol<percent>]",
  class'Sound')`. In OpenXIII every WAV or OGG file of a mod's `sounds` folder is the sound
  `Mod.<file name>`, and the suffixes give a looped and/or quieter copy of it. The original game
  has no such sound: the call returns None and `GameSound` plays instead.
- Lines starting with `OXKit t=` are written to the log in both games.
