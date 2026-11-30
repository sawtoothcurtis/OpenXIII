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
    the animations to export with "Animations to export";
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
  PSK + PSA   Unreal ActorX: model and skeleton (.psk), animations (.psa), in game units,
              exactly as the game stores them (Blender add-on io_scene_psk_psa, UnrealEd)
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

Without the web page
--------------------
  XIIIModels.exe --console                     asks its questions in this window
  XIIIModels.exe <XIII folder> --out <folder>  browser with another output folder
