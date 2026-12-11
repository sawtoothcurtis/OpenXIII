//! `oxiii export`: exports the StaticMeshes and SkeletalMeshes of the game's packages to common
//! 3D formats (OBJ, glTF, GLB, FBX), with their textures (PNG, TGA, DDS), either linked to the
//! models or as separate files. `oxiii export` without arguments asks its questions in the console.
//!
//! Only reads the game's files. The models and textures belong to their owner.

pub mod anim;
mod ase;
pub mod browser;
mod bvh;
pub mod psk;
mod fbx;
pub mod gltf;
pub mod images;
mod obj;
pub mod unpack;
pub mod wizard;

use openxiii_assets::world::{material_image, Image};
use openxiii_package::library::Library;
use openxiii_package::{ObjectRef, Package};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// What goes into the output.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Models with their textures linked (or embedded for GLB).
    Textured,
    /// Models without texture links, and the textures as separate image files.
    Separate,
    /// Only the textures of the package.
    TexturesOnly,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelFormat {
    Obj,
    Gltf,
    Glb,
    Fbx,
    /// Skeleton and motion only (one file per animation).
    Bvh,
    /// ActorX: PSK (mesh and skeleton) and PSA (animations), in game units.
    Psk,
    /// ASCII Scene Export, the static mesh format XIIIEd imports, in game units.
    Ase,
}

impl ModelFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ModelFormat::Obj => "obj",
            ModelFormat::Gltf => "gltf",
            ModelFormat::Glb => "glb",
            ModelFormat::Fbx => "fbx",
            ModelFormat::Bvh => "bvh",
            ModelFormat::Psk => "psk",
            ModelFormat::Ase => "ase",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageFormat {
    Png,
    Tga,
    Dds,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Png => "png",
            ImageFormat::Tga => "tga",
            ImageFormat::Dds => "dds",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    pub mode: Mode,
    pub model: ModelFormat,
    pub image: ImageFormat,
    /// Case-insensitive part of the object names to keep (empty: everything).
    pub only: String,
    /// Multiplies the positions (1 = real size: metres for OBJ and glTF, centimetres for FBX).
    pub scale: f32,
    pub static_meshes: bool,
    pub skeletal_meshes: bool,
    /// Only these export indices (the browser's "export this model").
    pub exports: Option<Vec<usize>>,
    /// What a SkeletalMesh carries (glTF, GLB and FBX; BVH is always the skeleton only).
    pub content: Content,
    /// Size of the exported models.
    pub units: Units,
    /// Also the other animation sets that move the skeleton (JonesSpeA…), not only its own.
    pub all_animation_sets: bool,
    /// Animations to export, by name (`None`: all of them).
    pub animations: Option<Vec<String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Units {
    /// Real size in each format's unit: metres for OBJ, glTF and BVH, centimetres for FBX.
    Metres,
    /// One game unit = one unit in the file (and in Blender): what UnrealEd/XIIIEd expect when
    /// the model goes back to the editor.
    Unreal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Content {
    /// Textured mesh, skeleton and animations.
    Full,
    /// The mesh alone, in its reference pose.
    MeshOnly,
    /// Skeleton and animations, no mesh.
    SkeletonOnly,
}

impl ModelFormat {
    /// Formats that carry a skeleton and animations.
    pub fn rigged(self) -> bool {
        matches!(self, ModelFormat::Gltf | ModelFormat::Glb | ModelFormat::Fbx | ModelFormat::Bvh | ModelFormat::Psk)
    }
}

impl Default for Options {
    fn default() -> Self {
        Options {
            mode: Mode::Textured,
            model: ModelFormat::Obj,
            image: ImageFormat::Png,
            only: String::new(),
            scale: 1.0,
            static_meshes: true,
            skeletal_meshes: true,
            exports: None,
            content: Content::Full,
            units: Units::Metres,
            all_animation_sets: false,
            animations: None,
        }
    }
}

/// A model ready to be written: one vertex = one position, normal and UV.
/// Right-handed with Y up (Unreal's X, Z, Y); UVs with the origin at the top left (as glTF).
pub struct Model {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub parts: Vec<Part>,
    /// Export index of the mesh, and whether it is a SkeletalMesh.
    pub export: usize,
    pub skeletal: bool,
}

/// Triangles drawn with one material (counter-clockwise front faces).
pub struct Part {
    /// Index into the export's material list.
    pub material: Option<usize>,
    pub triangles: Vec<[u32; 3]>,
}

/// A material of the game and the image it shows, if it could be found and decoded.
pub struct Material {
    /// Full object path (Package.Group.Name).
    pub name: String,
    /// All mip levels, the largest first.
    pub images: Option<Vec<Image>>,
}

impl Material {
    pub fn has_alpha(&self) -> bool {
        self.images.as_ref().and_then(|i| i.first()).is_some_and(|i| i.rgba.chunks_exact(4).any(|p| p[3] < 255))
    }
}

/// Materials shared by the models of one package (each one is decoded once).
#[derive(Default)]
pub struct Materials {
    pub list: Vec<Material>,
    pub(crate) by_name: HashMap<String, usize>,
}

impl Materials {
    pub fn get(&mut self, library: &mut Library, name: &str) -> usize {
        if let Some(&i) = self.by_name.get(&name.to_ascii_lowercase()) {
            return i;
        }
        let images = material_image(library, name);
        self.list.push(Material { name: name.to_string(), images });
        self.by_name.insert(name.to_ascii_lowercase(), self.list.len() - 1);
        self.list.len() - 1
    }
}

/// Totals of one run.
#[derive(Default, Debug)]
pub struct Report {
    pub models: usize,
    pub animations: usize,
    pub textures: usize,
    pub missing_textures: usize,
    pub failed: Vec<String>,
    pub written: Vec<PathBuf>,
}

/// Object path with the package name in front for the package's own exports.
fn qualified(package_name: &str, package: &Package, r: i32) -> String {
    match ObjectRef::from(r) {
        ObjectRef::Export(_) => format!("{package_name}.{}", package.object_path(r.into())),
        _ => package.object_path(r.into()),
    }
}

/// A name usable as a file name on every system.
pub fn file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).collect();
    if s.is_empty() {
        "unnamed".into()
    } else {
        s
    }
}

fn wanted(name: &str, only: &str) -> bool {
    only.is_empty() || name.to_ascii_lowercase().contains(&only.to_ascii_lowercase())
}

/// Smooth normals from the triangles; vertices with the same `key` share their normal.
fn smooth_normals(positions: &[[f32; 3]], parts: &[Part], key: &[usize]) -> Vec<[f32; 3]> {
    let keys = key.iter().copied().max().map_or(0, |m| m + 1);
    let mut sum = vec![[0.0f32; 3]; keys];
    for part in parts {
        for t in &part.triangles {
            let [a, b, c] = t.map(|i| positions[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            for &i in t {
                let s = &mut sum[key[i as usize]];
                s[0] += n[0];
                s[1] += n[1];
                s[2] += n[2];
            }
        }
    }
    key.iter()
        .map(|&k| {
            let n = sum[k];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if l > 0.0 {
                [n[0] / l, n[1] / l, n[2] / l]
            } else {
                [0.0, 1.0, 0.0]
            }
        })
        .collect()
}

fn static_model(library: &mut Library, materials: &mut Materials, stem: &str, p: &Package, data: &[u8], index: usize, scale: f32) -> Result<Model, String> {
    use openxiii_assets::static_mesh::StaticMesh;
    let mesh = StaticMesh::read(p, data, index).map_err(|e| e.to_string())?;
    let positions: Vec<[f32; 3]> = mesh.positions.iter().map(|v| [v[0] * scale, v[2] * scale, v[1] * scale]).collect();
    let uvs: Vec<[f32; 2]> = match mesh.uvs.first() {
        Some(uv) if uv.len() == positions.len() => uv.clone(),
        _ => vec![[0.0; 2]; positions.len()],
    };
    let mut parts = Vec::new();
    for (i, section) in mesh.sections.iter().enumerate() {
        let material = match mesh.materials.get(i) {
            Some(&r) if r != 0 => Some(materials.get(library, &qualified(stem, p, r))),
            _ => None,
        };
        let triangles = mesh
            .section_triangles(section)
            .into_iter()
            .map(|t| [t[0] as u32, t[2] as u32, t[1] as u32])
            .filter(|t| t.iter().all(|&i| (i as usize) < positions.len()))
            .collect();
        parts.push(Part { material, triangles });
    }
    let normals = if mesh.normals.len() == positions.len() {
        mesh.normals.iter().map(|n| [n[0], n[2], n[1]]).collect()
    } else {
        smooth_normals(&positions, &parts, &(0..positions.len()).collect::<Vec<_>>())
    };
    Ok(Model { name: p.object_path(ObjectRef::Export(index)), positions, normals, uvs, parts, export: index, skeletal: false })
}

fn skeletal_model(library: &mut Library, materials: &mut Materials, stem: &str, p: &Package, data: &[u8], index: usize, scale: f32) -> Result<Model, String> {
    use openxiii_assets::skeletal::SkeletalMesh;
    let mesh = SkeletalMesh::read(p, data, index).map_err(|e| e.to_string())?;
    if mesh.faces.is_empty() && mesh.points.is_empty() {
        // The PlayStation 2 builds keep a character's geometry in their own skinning lists.
        return Err("no geometry in this mesh".into());
    }
    let points: Vec<[f32; 3]> = (0..mesh.points.len()).map(|i| mesh.transformed_point(i)).collect();
    let mut positions = Vec::with_capacity(mesh.wedges.len());
    let mut uvs = Vec::with_capacity(mesh.wedges.len());
    let mut key = Vec::with_capacity(mesh.wedges.len());
    for w in &mesh.wedges {
        let v = points.get(w.point as usize).copied().unwrap_or_default();
        positions.push([v[0] * scale, v[2] * scale, v[1] * scale]);
        uvs.push(w.uv);
        key.push(w.point as usize);
    }
    let mut by_texture: BTreeMap<i32, Vec<[u32; 3]>> = BTreeMap::new();
    let mut order = Vec::new();
    for f in &mesh.faces {
        if f.wedges.iter().any(|&w| w as usize >= positions.len()) {
            continue;
        }
        let texture = mesh.face_texture(f.material);
        if !by_texture.contains_key(&texture) {
            order.push(texture);
        }
        by_texture.entry(texture).or_default().push([f.wedges[0] as u32, f.wedges[2] as u32, f.wedges[1] as u32]);
    }
    let mut parts = Vec::new();
    for texture in order {
        let material = (texture != 0).then(|| materials.get(library, &qualified(stem, p, texture)));
        parts.push(Part { material, triangles: by_texture.remove(&texture).unwrap_or_default() });
    }
    let normals = smooth_normals(&positions, &parts, &key);
    Ok(Model { name: p.object_path(ObjectRef::Export(index)), positions, normals, uvs, parts, export: index, skeletal: true })
}

/// Whether export `i` is a model this export handles.
pub fn is_model(package: &Package, i: usize) -> Option<&'static str> {
    match package.export_class(i) {
        "StaticMesh" => Some("StaticMesh"),
        "SkeletalMesh" if package.exports[i].serial_size != 0 => Some("SkeletalMesh"),
        _ => None,
    }
}

/// The model of export `i`, if it is a StaticMesh or SkeletalMesh the options keep.
pub fn model_of(
    library: &mut Library,
    materials: &mut Materials,
    stem: &str,
    package: &Package,
    data: &[u8],
    i: usize,
    options: &Options,
) -> Option<Result<Model, String>> {
    match is_model(package, i)? {
        "StaticMesh" if options.static_meshes => Some(static_model(library, materials, stem, package, data, i, options.scale)),
        "SkeletalMesh" if options.skeletal_meshes => Some(skeletal_model(library, materials, stem, package, data, i, options.scale)),
        _ => None,
    }
}

/// Original game folder above a package: the first ancestor with System/Engine.u.
pub fn game_above(path: &Path) -> Option<PathBuf> {
    path.ancestors().skip(1).find(|d| openxiii_package::child_any_case(&openxiii_package::system_dir(d), "Engine.u").is_file()).map(Path::to_path_buf)
}

/// The packages of a file or folder (recursive), sorted.
pub fn packages_of(input: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    if input.is_dir() {
        crate::collect(input, &mut files).map_err(|e| format!("{}: {e}", input.display()))?;
    } else if input.is_file() {
        files.push(input.to_path_buf());
    } else {
        return Err(format!("{}: not found", input.display()));
    }
    files.sort();
    Ok(files)
}

/// Exports the models (or the textures) of one package into `out/<package name>/`.
pub fn export_package(library: &mut Library, file: &Path, out: &Path, options: &Options, report: &mut Report) -> Result<(), String> {
    let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let package = Package::parse(&data).map_err(|e| format!("{}: {e}", file.display()))?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("package").to_string();
    library.insert(&stem, file.to_path_buf(), data.clone(), package.clone());
    let dir = out.join(file_name(&stem));
    let mut materials = Materials::default();

    if options.mode == Mode::TexturesOnly {
        for i in 0..package.exports.len() {
            if package.export_class(i) != "Texture"
                || !options.exports.as_ref().is_none_or(|e| e.contains(&i))
                || !wanted(&package.object_path(ObjectRef::Export(i)), &options.only)
            {
                continue;
            }
            let m = materials.get(library, &qualified(&stem, &package, (i + 1) as i32));
            let material = &materials.list[m];
            match &material.images {
                Some(images) => {
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    let path = dir.join(format!("{}.{}", file_name(&material.name), options.image.extension()));
                    images::write(&path, images, options.image).map_err(|e| format!("{}: {e}", path.display()))?;
                    report.textures += 1;
                    report.written.push(path);
                }
                None => report.missing_textures += 1,
            }
        }
        return Ok(());
    }

    // Unreal units are about a centimetre: FBX says so in its header, OBJ and glTF are read as
    // metres, so they are written in metres.
    let factor = match options.units {
        // The editor formats are always in game units.
        _ if matches!(options.model, ModelFormat::Psk | ModelFormat::Ase) => 1.0,
        Units::Unreal => 1.0,
        Units::Metres if options.model == ModelFormat::Fbx => 1.0,
        Units::Metres => 0.01,
    };
    let units = Options { scale: options.scale * factor, ..options.clone() };
    let options = &units;
    let mut models = Vec::new();
    for i in 0..package.exports.len() {
        if !options.exports.as_ref().is_none_or(|e| e.contains(&i)) || !wanted(&package.object_path(ObjectRef::Export(i)), &options.only) {
            continue;
        }
        match model_of(library, &mut materials, &stem, &package, &data, i, options) {
            Some(Ok(m)) if m.parts.iter().any(|p| !p.triangles.is_empty()) => models.push(m),
            Some(Ok(_)) | None => {}
            Some(Err(e)) => report.failed.push(format!("{stem}.{}: {e}", package.object_path(ObjectRef::Export(i)))),
        }
    }
    if models.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    // Image files: next to the models when they are linked, in "textures" otherwise.
    // glTF only accepts PNG (or JPEG) images.
    let linked = options.mode == Mode::Textured;
    let image_format = if linked && matches!(options.model, ModelFormat::Gltf | ModelFormat::Glb) { ImageFormat::Png } else { options.image };
    let image_dir = if linked { dir.clone() } else { dir.join("textures") };
    let mut image_files: Vec<Option<String>> = vec![None; materials.list.len()];
    // Skeletons alone need no texture.
    let no_images =
        options.model == ModelFormat::Bvh || (options.content == Content::SkeletonOnly && options.model.rigged() && models.iter().all(|m| m.skeletal));
    for (i, material) in materials.list.iter().enumerate().filter(|_| !no_images) {
        let Some(images) = &material.images else {
            report.missing_textures += 1;
            continue;
        };
        let name = format!("{}.{}", file_name(&material.name), image_format.extension());
        if !(linked && options.model == ModelFormat::Glb) {
            std::fs::create_dir_all(&image_dir).map_err(|e| e.to_string())?;
            let path = image_dir.join(&name);
            images::write(&path, images, image_format).map_err(|e| format!("{}: {e}", path.display()))?;
            report.written.push(path);
        }
        report.textures += 1;
        image_files[i] = Some(name);
    }
    let links: Vec<Option<String>> = if linked { image_files } else { vec![None; materials.list.len()] };

    for model in &models {
        let base = file_name(&model.name);
        let path = dir.join(format!("{base}.{}", options.model.extension()));
        if options.model == ModelFormat::Psk {
            let name_of = |r: i32| (r != 0).then(|| qualified(&stem, &package, r));
            if model.skeletal {
                let mesh_file = options.content != Content::SkeletonOnly;
                let animations = options.content != Content::MeshOnly;
                match psk::write_skeletal(&dir, &base, library, &stem, &package, &data, model.export, &name_of, mesh_file, animations, options.animations.as_deref(), options.all_animation_sets, &mut report.written) {
                    Ok(n) => report.animations += n,
                    Err(e) => report.failed.push(format!("{stem}.{}: {e}", model.name)),
                }
                // Sets with bones of their own (a weapon in a scripted scene): a PSK and a PSA on
                // the set's skeleton, what an editor needs to append to that set.
                if animations && options.animations.is_none() {
                    if let Err(e) = psk::write_set_rigs(&dir, &base, library, &stem, &package, &data, model.export, &name_of, options.all_animation_sets, &mut report.written) {
                        report.failed.push(format!("{stem}.{}: {e}", model.name));
                    }
                }
            } else if let Err(e) = psk::write_static(&dir, &base, &package, &data, model.export, &name_of, &mut report.written) {
                report.failed.push(format!("{stem}.{}: {e}", model.name));
            }
            report.models += 1;
            continue;
        }
        let rig = if model.skeletal && options.model.rigged() && (options.content != Content::MeshOnly || options.model == ModelFormat::Bvh) {
            match anim::rig(library, &stem, &package, &data, model.export, options.scale, options.animations.as_deref(), options.all_animation_sets) {
                Ok(r) => Some(r),
                Err(e) => {
                    report.failed.push(format!("{stem}.{}: skeleton: {e}", model.name));
                    None
                }
            }
        } else {
            None
        };
        let mesh = options.content != Content::SkeletonOnly || rig.is_none();
        let written = match options.model {
            ModelFormat::Obj => obj::write(&path, model, &materials.list, &links),
            ModelFormat::Gltf => gltf::write(&path, model, &materials.list, &links, false, rig.as_ref(), mesh),
            ModelFormat::Glb => gltf::write(&path, model, &materials.list, &links, true, rig.as_ref(), mesh),
            // FBX: centimetres (the game's unit) for real size; one file unit per game unit
            // declared as a metre for the editor's size, so Blender keeps 1 unit = 1 game unit.
            ModelFormat::Fbx => fbx::write(&path, model, &materials.list, &links, rig.as_ref(), mesh, if options.units == Units::Unreal { 100.0 } else { 1.0 }),
            ModelFormat::Ase => ase::write(&path, model, &materials.list, &links),
            ModelFormat::Psk => unreachable!("written above"),
            ModelFormat::Bvh => match &rig {
                // Static meshes have no skeleton: nothing to write in BVH.
                None => continue,
                Some(rig) => bvh::write(&dir, &base, rig, &mut report.written),
            },
        };
        written.map_err(|e| format!("{}: {e}", path.display()))?;
        report.models += 1;
        if options.model != ModelFormat::Bvh {
            report.written.push(path);
        }
        if let Some(rig) = &rig {
            report.animations += rig.clips.len();
        }
    }
    Ok(())
}

/// Lists the models of the packages (name, class, triangles), without writing anything.
pub fn list(input: &Path) -> Result<(), String> {
    for file in packages_of(input)? {
        let data = std::fs::read(&file).map_err(|e| e.to_string())?;
        let Ok(p) = Package::parse(&data) else { continue };
        for i in 0..p.exports.len() {
            if let Some(class) = is_model(&p, i) {
                out!("{}  {}.{}", class, file.file_stem().and_then(|s| s.to_str()).unwrap_or(""), p.object_path(ObjectRef::Export(i)));
            }
        }
    }
    Ok(())
}

fn parse_options(args: &[String]) -> Result<(Options, Option<PathBuf>), String> {
    let mut o = Options::default();
    let mut game = None;
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| args.get(i + 1).cloned().ok_or_else(|| format!("{} needs a value", args[i]));
        match args[i].as_str() {
            "--textured" => o.mode = Mode::Textured,
            "--separate" => o.mode = Mode::Separate,
            "--textures-only" => o.mode = Mode::TexturesOnly,
            "--static-only" => o.skeletal_meshes = false,
            "--skeletal-only" => o.static_meshes = false,
            "--mesh-only" => o.content = Content::MeshOnly,
            "--all-animation-sets" => o.all_animation_sets = true,
            "--units" => {
                o.units = match value(i)?.to_ascii_lowercase().as_str() {
                    "metres" | "meters" | "real" => Units::Metres,
                    "unreal" | "game" | "xiiied" => Units::Unreal,
                    v => return Err(format!("unknown units {v} (metres, unreal)")),
                };
                i += 1;
            }
            "--skeleton-only" => o.content = Content::SkeletonOnly,
            "--animations" => {
                let v = value(i)?;
                o.animations = match v.to_ascii_lowercase().as_str() {
                    "all" => None,
                    "none" => Some(Vec::new()),
                    _ => Some(v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
                };
                i += 1;
            }
            "--format" => {
                o.model = match value(i)?.to_ascii_lowercase().as_str() {
                    "obj" => ModelFormat::Obj,
                    "gltf" => ModelFormat::Gltf,
                    "glb" => ModelFormat::Glb,
                    "fbx" => ModelFormat::Fbx,
                    "bvh" => ModelFormat::Bvh,
                    "psk" | "psa" => ModelFormat::Psk,
                    "ase" => ModelFormat::Ase,
                    v => return Err(format!("unknown model format {v} (obj, gltf, glb, fbx, bvh, psk, ase)")),
                };
                i += 1;
            }
            "--images" => {
                o.image = match value(i)?.to_ascii_lowercase().as_str() {
                    "png" => ImageFormat::Png,
                    "tga" => ImageFormat::Tga,
                    "dds" => ImageFormat::Dds,
                    v => return Err(format!("unknown image format {v} (png, tga, dds)")),
                };
                i += 1;
            }
            "--only" => {
                o.only = value(i)?;
                i += 1;
            }
            "--scale" => {
                o.scale = value(i)?.parse().map_err(|_| "--scale needs a number".to_string())?;
                i += 1;
            }
            "--game" => {
                game = Some(PathBuf::from(value(i)?));
                i += 1;
            }
            a => return Err(format!("unknown option {a}")),
        }
        i += 1;
    }
    Ok((o, game))
}

pub const USAGE: &str = "  oxiii browse [XIII folder] [--out <folder>]  Model browser: list, 3D preview and export, in the web browser
\
  oxiii export                  Asks in the console what to export (models or textures, formats)
  oxiii unpack <archive.umd|disc image> <output>  Unpacks the packages of an Xbox or PS2 build as a game folder
  oxiii export <package|folder> <output> [options]  Exports the StaticMeshes and SkeletalMeshes
      --textured (default) | --separate | --textures-only
      --format obj|gltf|glb|fbx|bvh|psk|ase (default obj; psk = PSK + PSA)   --images png|tga|dds (default png)
      --all-animation-sets (also the other sets that fit the skeleton: JonesSpeA, KKKspeA…)
      --units metres|unreal (unreal: 1 game unit = 1 unit, for XIIIEd)
      characters (glTF, GLB, FBX): --mesh-only | --skeleton-only   --animations all|none|<name,name…>
      --only <part of a name>   --static-only | --skeletal-only   --scale <factor>   --game <XIII folder>
  oxiii export-list <package|folder>  Lists the models of the packages";

/// Runs `oxiii export <input> <output> [options]`.
pub fn command(input: &Path, args: &[String]) -> Result<(), String> {
    let Some(out) = args.first() else {
        return Err(format!("missing output folder\n{USAGE}"));
    };
    let (options, game) = parse_options(&args[1..])?;
    let game = game.or_else(|| game_above(input)).ok_or("original game folder not found above the package: give it with --game <XIII folder>")?;
    let report = run(&game, input, Path::new(out), &options)?;
    print_report(&report, Path::new(out));
    Ok(())
}

/// Packages next to `input` (or inside it, for a folder) are found before the game's own: a
/// modded map outside the game folder finds the textures and meshes shipped with it.
pub fn register_neighbours(library: &mut Library, input: &Path) {
    // A folder: every package inside it (another copy of the game, a mod); a file: its neighbours.
    let files = if input.is_dir() {
        packages_of(input).unwrap_or_default()
    } else {
        input.parent().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default()
    };
    for path in files {
        let package = path.extension().and_then(|e| e.to_str()).is_some_and(|e| crate::PACKAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        if let (true, Some(stem)) = (package && path.is_file(), path.file_stem().and_then(|s| s.to_str())) {
            library.set_file(stem, path.clone());
        }
    }
}

pub fn run(game: &Path, input: &Path, out: &Path, options: &Options) -> Result<Report, String> {
    let mut library = Library::new(game).map_err(|e| format!("{}: {e}", game.display()))?;
    register_neighbours(&mut library, input);
    let mut report = Report::default();
    for file in packages_of(input)? {
        if let Err(e) = export_package(&mut library, &file, out, options, &mut report) {
            report.failed.push(e);
        }
    }
    Ok(report)
}

pub fn print_report(report: &Report, out: &Path) {
    out!("{} models, {} animations and {} textures written in {}", report.models, report.animations, report.textures, out.display());
    if report.missing_textures > 0 {
        out!("{} materials without a readable texture (exported without image)", report.missing_textures);
    }
    for f in report.failed.iter().take(20) {
        out!("failed: {f}");
    }
    if report.failed.len() > 20 {
        out!("… and {} more failed", report.failed.len() - 20);
    }
}

#[cfg(test)]
mod tests;
