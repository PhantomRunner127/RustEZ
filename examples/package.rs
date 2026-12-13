
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let project = Path::new(env!("CARGO_MANIFEST_DIR"));
    let with_levels = std::env::args().any(|a| a == "--with-levels");

    println!("Building RustEZ (release)...");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let ok = Command::new(cargo)
        .args(["build", "--release", "--bin", "rustez", "--bin", "RustEZ-Updater"])
        .current_dir(project)
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("Build failed.");
        std::process::exit(1);
    }

    let exe_name = if cfg!(windows) { "rustez.exe" } else { "rustez" };
    let out_name = if cfg!(windows) { "RustEZ.exe" } else { "RustEZ" };
    let exe = project.join("target/release").join(exe_name);

    let dist = project.join("dist");
    let out = dist.join("RustEZ");
    if out.exists() {
        let mut n = 1;
        let old = loop {
            let p = dist.join(format!("RustEZ-old-{n}"));
            if !p.exists() {
                break p;
            }
            n += 1;
        };
        std::fs::rename(&out, &old).expect("rename the previous dist/RustEZ");
        println!("Kept the previous build as {}", old.display());
    }
    std::fs::create_dir_all(&out).unwrap();

    std::fs::copy(&exe, out.join(out_name)).expect("copy the program");
    let updater = if cfg!(windows) { "RustEZ-Updater.exe" } else { "RustEZ-Updater" };
    std::fs::copy(project.join("target/release").join(updater), out.join(updater)).expect("copy the updater");
    let textures = copy_dir(&project.join("Textures"), &out.join("Textures"));
    let models = copy_dir(&project.join("Models"), &out.join("Models"));
    let scripts = copy_dir(&project.join("Scripts"), &out.join("Scripts"));
    let sounds = copy_dir(&project.join("Sounds"), &out.join("Sounds"));
    std::fs::create_dir_all(out.join("Levels")).unwrap();
    let levels = if with_levels { copy_dir(&project.join("Levels"), &out.join("Levels")) } else { 0 };

    println!();
    println!("Done: {}", out.display());
    println!("  {out_name} + {updater}");
    println!("  Textures/  {textures} files");
    println!("  Models/    {models} files");
    println!("  Sounds/    {sounds} files");
    println!("  Scripts/   {scripts} files");
    println!("  Levels/    {levels} files{}", if with_levels { "" } else { "  (add --with-levels to include yours)" });
    println!();
    let version = env!("CARGO_PKG_VERSION");
    let zip_path = dist.join(format!("RustEZ-{version}.zip"));
    let files = zip_dir(&out, &zip_path);
    println!("Release zip: {} ({files} files)", zip_path.display());
    println!("Upload it to a GitHub release tagged {version} so Help > Check for Updates finds it.");
}

fn copy_dir(from: &Path, to: &Path) -> usize {
    std::fs::create_dir_all(to).unwrap();
    let Ok(entries) = std::fs::read_dir(from) else { return 0 };
    let mut n = 0;
    for e in entries.flatten() {
        let src: PathBuf = e.path();
        let dst = to.join(e.file_name());
        if src.is_dir() {
            n += copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap_or_else(|err| panic!("copy {}: {err}", src.display()));
            n += 1;
        }
    }
    n
}

fn zip_dir(dir: &Path, zip_path: &Path) -> usize {
    let file = std::fs::File::create(zip_path).expect("create the release zip");
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                zip.add_directory(format!("{name}/"), options).unwrap();
                stack.push(p);
            } else {
                zip.start_file(name, options).unwrap();
                std::io::copy(&mut std::fs::File::open(&p).unwrap(), &mut zip).unwrap();
                n += 1;
            }
        }
    }
    zip.finish().expect("finish the release zip");
    n
}
