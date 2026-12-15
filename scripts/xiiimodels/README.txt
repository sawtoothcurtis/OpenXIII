XIII Models - browse and export the 3D models of XIII
======================================================

A small tool from the OpenXIII project. It reads the files of your own
copy of XIII (Steam or GOG) and saves its models and textures in common formats. Nothing is
installed and the game is never modified.

The models and textures belong to Ubisoft. Use them for personal projects and mods only, not
for redistribution or commercial work.

Browse
------
Double-click XIIIModels.exe. The first time, it asks for your XIII folder (drag the folder
into the window, then press Enter); if you already use OpenXIII it finds the game by itself.
A page opens in your web browser:

  - on the left, choose a category (objects, characters and weapons, maps), a file and a model;
  - the model is shown in 3D: left drag turns it, right drag moves it, the wheel zooms,
    double click recentres it; Textures and Wireframe switch on and off;
  - characters: pick an animation in the list to play it (Play/Pause, timeline), and tick
    the animations to export with "Animations to export"; its search box shows only the
    animations whose name holds the words typed ("walk", "jones walk"...), and All / None
    tick or untick only the animations shown;
  - "Axes + grid" shows the axes through the model's origin, X red, Y green, Z blue (brighter
    on the positive side), a grid on the X-Y plane (the ground) and a small compass in the
    corner. The view list switches between Perspective and flat Top (X-Y), Front (X-Z) and
    Side (Y-Z) views. "XIIIEd axes" names the axes as the game and XIIIEd have them; "Blender
    axes" as Blender shows an OBJ, GLB, glTF or FBX exported here (Blender's Y is the game's
    Y the other way round; X and Z are the same);
  - choose the format, then "Export this model" or "Export the whole file".

The files go to the "Exports" folder next to XIIIModels.exe. Keep the black window open while
you use the page; close it when you are done.

Formats
-------
  OBJ   .obj + .mtl, textures as images beside them
  GLB   one file with the textures inside
  glTF  .gltf + .bin + PNG images
  FBX   binary FBX 7.4 (Blender, Unity, Unreal, 3ds Max, Maya)
  BVH   skeleton and motion only, one file per animation
  PSK + PSA   Unreal ActorX: model and skeleton (.psk), animations (.psa), in game units
              (Blender add-on io_scene_psk_psa, UnrealEd)
  ASE   static meshes for XIIIEd (Static Mesh browser > File > Import), in game units
Textures: PNG, TGA or DDS (glTF and GLB use PNG).

Characters and animations
-------------------------
In GLB, glTF and FBX, a character comes with its skeleton and its animations (one Blender
action, or one FBX take, per animation). The second list chooses:
  "Model + skeleton + animations" (default), "Skeleton + animations only", or "Model only".
In BVH only the root bone moves; the other bones rotate (BVH keeps their lengths fixed), so a
few bones can be up to about 2 cm off. GLB, glTF and FBX give exactly the game's poses.
The animation list also holds the other animation sets that fit the skeleton, named
"Set.Animation" (JonesSpeA.xxx, KKKspeA.xxx...): tick the ones you want. Only the character's
own animations are ticked at first; "Export the whole file" takes only those.
In Blender: open the Action Editor (Dope Sheet > Action Editor) to pick an animation.
Every frame is read the way the game's engine reads it (same keys, same timing, face bones that
keep their own place), also when a character plays the animation set of another one.

PSK + PSA in Blender: import the .psk first (it makes the armature), select that armature, then
import the .psa onto it. A .psa only fits the armature of the .psk exported with it: on the
armature of a GLB, glTF or FBX import (other axes and bone directions) the same keys give
twisted poses. GLB, glTF and FBX already carry the same animations as actions.
The .psk and .psa follow the usual ActorX layout, so a .psa from here also fits the armature of
the same character's .psk made by another Unreal export tool, and the other way round. Files
exported by an earlier XIIIModels were mirrored left to right: export the .psk and the .psa
again together, do not mix old and new ones.
Each .psa comes with a .config file of the same name: keep the two together. It tells the
add-on to leave the face bones (blink, jaw, lips, eyebrows) where the model has them and to take
only their rotation from the animation, as the game does. With it, a .psa exported from one
character can be played on another character's armature; without it, the other face is pulled
to the first character's proportions (open mouth, sunken eyes). "Use Config File" must stay
ticked in the import panel (it is by default).
Faces: in the game's data, the animations do not always hold the face bones where the model's
rest pose has them (all of Jones's animations hold her jaw and lips 2.5 degrees off her rest
pose; most characters' eyebrows differ a little). The game only ever shows the animated face, but
next to the rest pose in Blender it looks like a defect. So in the .psa a face at rest is the
model's rest face, and what an animation really adds (a blink, an open jaw, a grimace) is kept
on top of it. When that changes anything, the keys exactly as the game plays them are written
too, as "<name>-game.psa" (with its own .config): use that one to get the game's exact values.
With "all the animation sets", every character now gets all the sets that fit its skeleton,
also the characters of xiiipersosG (Mig, Major Jones): export the character's own .psa rather
than playing another character's .psa on it.
Blender add-on io_scene_psk_psa: use 6.2.1 or later (6.2.1 runs on Blender 4.0). Versions 6.0.0
to 6.2.0 turn the root bone the wrong way and twist every animation, with any tool's files.

"Textured": the models open with their textures applied.
"Model + textures separate": no texture link in the models; the images are in a "textures"
folder, named after the materials.

Size: "Real size (metres)" makes a character about 1.6 m tall in Blender. "Game units (for
XIIIEd)" keeps 1 unit of the game = 1 unit in the file and in Blender, like Ninja Ripper:
choose it to bring a model back into XIIIEd at its original size.
Your own maps or another copy of the game: paste the path of a file or a folder in "Open a
file or folder" (on the left), then press Enter; textures and meshes next to it are found too.
Models open at their real size by default (a character is about 1.6 m). OBJ has no skeleton: characters
come in their reference pose.

Prototype builds (Xbox, PlayStation 2, early PC)
-------------------------------------------------
The prototype builds of XIII can be opened too: the Xbox ones from December 2002 to September
2003, the PlayStation 2 ones from May to September 2003, the PC multiplayer build of August 2003
and the PC level editor of July 2002. Their models, characters, animations and textures are read
in the format each build has, which changed several times before the release.
The Xbox and PS2 builds keep all their files in one archive (xboxgame.umd, PSX2GAME.UMD) on the
disc. Paste the path of that archive, or of the disc image itself (.iso, .bin), in "Open a file
or folder": XIIIModels unpacks it into "Exports\Unpacked\<name>" and lists it. To browse a
build on its own, start XIIIModels with that unpacked folder (or the build's own folder, for the
PC ones) as the XIII folder, or drop the archive or disc image on XIIIModels.exe:
  XIIIModels.exe "Exports\Unpacked\<name>"
  XIIIModels.exe "<archive or disc image>"
or unpack once from a command window (copy XIIIModels.exe to oxiii.exe for the commands):
  oxiii unpack "<archive or disc image>" "<folder>"
The PlayStation 2 characters and first-person weapons are read from their PS2 display lists
(same points, faces, bones and weights as the Xbox builds of the same months).

Editing animations for XIIIEd (PSK + PSA)
-----------------------------------------
Each set of animations of the game lists its own bones, in its own order, and XIIIEd appends a
PSA to a set by that list. Many sets have bones the mesh does not, such as a held object or
face bones, or list the bones in another order.
A PSA with other bones, or the same bones in another order, makes XIIIEd crash when the
animation plays.
So, in PSK + PSA, every set whose bones differ from the mesh also gets its own pair:
  <Mesh>.<Set>.psk   the mesh on the set's skeleton (import this one in Blender)
  <Mesh>.<Set>.psa   that set's animations, exactly as the game has them
Work on the armature of <Mesh>.<Set>.psk: the PSA you export from it has the set's bones.
Already made a PSA on the mesh's own skeleton (<Mesh>.psk)? Drop it on "Fit a PSA to a set.cmd"
and type the set as Package.Set: it is rewritten on the set's bones, in the set's order (a
missing bone, like a held object, follows the set's sequence of the same name, or holds its
usual pose for a new one).

Without the web page
--------------------
  XIIIModels.exe --console                     asks its questions in this window
  XIIIModels.exe <XIII folder> --out <folder>  browser with another output folder
