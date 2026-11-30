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
on and off. Under the toolbar, pick the format and press **Export this model** or **Export the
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
(`oxiii pose`) within a thousandth of a millimetre. In BVH only the root moves and the other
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
