# Browsing and exporting the game's models

OpenXIII reads XIII's own files, so its tools can show the 3D models of the game and save them
in common formats, without capturing anything from a running game. You need your own copy of
XIII. The models and textures belong to Ubisoft: use them for personal projects and mods only,
not for redistribution or commercial work.

## Model browser

Double-click `Browse models.cmd` (next to `oxiii.exe`), or run:

```
oxiii browse [XIII folder] [--out <folder>]
```

A page opens in your web browser. On the left, choose a category (objects, characters and
weapons, maps), a file and a model. The model is shown in 3D: left drag turns it, right drag
moves it, the wheel zooms, a double click recentres it. Textures and wireframe can be switched
on and off. **Axes + grid** draws the axes through the model's origin (X red, Y green, Z blue,
brighter on the positive side), a grid on the X-Y plane and a compass in the corner; the view list
offers Perspective and flat Top (X-Y), Front (X-Z) and Side (Y-Z) views, and the axes can be named
as in XIIIEd (the game's axes) or as in Blender after importing an OBJ, glTF or FBX export
(Blender's Y = the game's -Y). The list of animations to export has a search box; All and None
act on the animations it shows. Under the toolbar, pick the format and press **Export this model** or **Export the
whole file**. The files go to the `Exports` folder next to `oxiii.exe` (or `--out`).

The page is served by `oxiii` itself on 127.0.0.1 only, with a random key in its address; close
the console window to stop it. The game folder is the one OpenXIII remembers from its first
launch; otherwise `oxiii` asks for it.

## Formats

| Choice | Files |
|---|---|
| OBJ | `.obj` + `.mtl`, the textures as image files beside them |
| GLB | one `.glb` file with the textures inside (PNG) |
| glTF | `.gltf` + `.bin`, PNG images beside them |
| FBX | binary FBX 7.4, the textures as image files beside it |
| BVH | skeleton and motion only, one file per animation |

Textures: PNG, TGA (32-bit) or DDS (32-bit with every mip level). glTF and GLB only accept PNG.

- **Textured**: the models open with their textures applied.
- **Model + textures separate**: the models keep their material names but link no image; the
  images are in a `textures` folder, named after the materials.

Models open at their real size: OBJ and glTF are written in metres, FBX in centimetres (the
unit of the game, written in the file). `--scale` multiplies that size. OBJ has no skeleton: characters come in
their reference pose.

## Characters and animations

In GLB, glTF and FBX a SkeletalMesh comes with its skeleton (skin weights, bind pose) and its
animations: one glTF animation or one FBX take per sequence, which Blender imports as actions.
The browser plays each animation (play, pause, timeline) and exports all of them or the ticked
ones. Choices: model + skeleton + animations (default), skeleton + animations only
(`--skeleton-only`), model only (`--mesh-only`); `--animations all|none|<name,name…>`.
The poses are the game's: imported in Blender, the skinned mesh matches OpenXIII's own pose
(`oxiii pose`) within a thousandth of a millimetre. Each frame is sampled as the engine does
(`USkeletalMeshInstance::GetFrame`): a bone follows the animation bone of its name, its track is
read at frame / NumFrames × TrackTime, a bone without a track keeps its reference pose and a
bone flagged for it keeps its reference position (a character playing another one's animation
set keeps its own face). A PSA holds those keys in the ActorX form: an ActorX file is the
mirror image, across the XZ plane, of what the engine holds (the Unreal editors mirror it back
on import), so the PSK and the PSA are written mirrored, as the other Unreal exporters write
them. A PSA therefore fits the armature of its own PSK and the armature of the same mesh's PSK
made by another tool (import the PSK, then the PSA onto that armature), not the armature of a
GLB or FBX import, whose axes and bone directions differ. The engine keeps some bones (the face: blink, jaw, lips, eyebrows) at
the reference position of the mesh and takes only their rotation from the animation; a PSA key
always carries a position, so a `.config` file is written next to each PSA (the UE Viewer
layout, read by io_scene_psk_psa 6.2.1 and later) whose `[RemoveTracks]` section drops the
position track of those bones: the PSA of one character then plays on the armature of another
without pulling its face out of place. The rotations of those bones are another matter: each
animation set holds them where the face it was made on has them, which is not always where the
reference pose of the exported mesh has them (Jones's sets hold her jaw and lips 2.5° off her
reference pose, the common sets hold the eyebrows of another face). The game shows only the
animated face; beside the reference pose in an editor the difference reads as a defect. The PSA
therefore holds the face as the reference pose does: per set, the rotation that three quarters
of its sequences start from (failing that, the one nearest to the reference pose among those
two sequences share) is taken as the set's face at rest, and every key of the bone is turned by
what brings that rotation onto the reference one, so a blink or an open jaw stays as it is on
top of the rest face. When this changes anything, `<name>-game.psa` holds the keys exactly as
the game plays them. Those unchanged keys match the developers' own ActorX export of the beta
(`MigA.psa`, 57 sequences with the same frame count: every bone within 0.2° and 0.01 unit on
the median sequence). With `--all-animation-sets` the twin package is searched too
(xiiipersos / xiiipersosG). Checked in Blender with
io_scene_psk_psa 6.2.1, 7.1.0 and 9.1.3 and with the Befzz importer; io_scene_psk_psa 6.0.0 to
6.2.0 mis-orient any root bone that is turned in its reference pose (fixed in 6.2.1, which still
runs on Blender 4.0), whatever tool wrote the files. In BVH only the root moves and the other
bones only rotate, so bones whose offsets are animated can be off by a centimetre or two.

## Command line

```
oxiii export                                   asks its questions in the console
oxiii export <package|folder> <output> [options]
    --textured | --separate | --textures-only
    --format obj|gltf|glb|fbx    --images png|tga|dds
    --only <part of a name>      --static-only | --skeletal-only
    --scale <factor>             --game <XIII folder>
oxiii export-list <package|folder>             lists the models
```

Example: every object of the game as FBX with TGA textures:

```
oxiii export "C:\Games\XIII\StaticMeshes" Exports --format fbx --images tga
```

## Prototype builds

The browser and the exporter also read the prototype builds of XIII that were preserved: the
Xbox builds from December 2002 to September 2003, the PlayStation 2 builds from May to
September 2003, the PC multiplayer build of August 2003 and the PC level editor of July 2002.
Each build writes its files in the format it had at the time (the format changed several times
before the release): animations, objects and skeletons are read in every one of them, and the
PlayStation 2 objects and characters are read from the display lists the PS2 draws, with the
same points, faces, bones and weights as the Xbox builds of the same months.

The console builds keep their files in one archive (`xboxgame.umd`, `PSX2GAME.UMD`) on the
disc. Give that archive, or the disc image itself (`.iso`, `.bin`), to the browser (drop it on
the program, or paste its path in **Open a file or folder**): it is unpacked into
`Exports\Unpacked\<name>` and listed. From the command line:

```
oxiii unpack "<archive or disc image>" "<folder>"
oxiii browse "<folder>"
```

In the browser, the Up and Down arrows go to the previous or next model of the list.
