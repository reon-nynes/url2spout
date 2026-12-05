#![windows_subsystem = "windows"]

use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};
use zip::ZipArchive;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn cache_root() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Local AppData is unavailable")?)
            .join("url2spout")
            .join("runtime"),
    )
}

// Directory publication is atomic. The OS releases the build-specific file lock if a
// launcher is interrupted. Chromium only sees a complete runtime with its own bootstrap.
fn prepare(exe: &Path, root: &Path, digest: &str, length: u64, manifest: &str) -> Result<PathBuf> {
    fs::create_dir_all(root)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(format!("{digest}.lock")))?;
    lock.lock()?;
    let destination = root.join(digest);
    let mut file = BufReader::new(File::open(exe)?);
    let start = file
        .get_ref()
        .metadata()?
        .len()
        .checked_sub(length)
        .ok_or("Incomplete executable")?;
    let mut zip = ZipArchive::new(&mut file)?;
    let mut complete = fs::read_to_string(destination.join(".ready")).is_ok_and(|s| s == digest);
    if complete {
        for i in 0..zip.len() {
            let entry = zip.by_index_raw(i)?;
            let path = destination.join(entry.enclosed_name().ok_or("Invalid runtime path")?);
            if entry.is_file()
                && !fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == entry.size())
            {
                complete = false;
                break;
            }
        }
    }
    if complete {
        for record in manifest.lines() {
            let (expected, name) = record
                .split_once(' ')
                .ok_or("Invalid embedded file digest")?;
            let valid = File::open(destination.join(name))
                .and_then(|mut file| {
                    let mut hash = Sha256::new();
                    io::copy(&mut file, &mut hash)?;
                    Ok(format!("{:x}", hash.finalize()) == expected)
                })
                .unwrap_or(false);
            if !valid {
                complete = false;
                break;
            }
        }
    }
    if !complete {
        drop(zip);
        file.seek(SeekFrom::Start(start))?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        if format!("{:x}", hash.finalize()) != digest {
            return Err("The portable executable is incomplete or damaged.".into());
        }
        let mut archive = ZipArchive::new(file)?;
        let staging = tempfile::Builder::new()
            .prefix("unpack-")
            .tempdir_in(root)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let path = staging
                .path()
                .join(entry.enclosed_name().ok_or("Invalid runtime path")?);
            if entry.is_dir() {
                fs::create_dir_all(path)?;
                continue;
            }
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            io::copy(&mut entry, &mut File::create(path)?)?;
        }
        fs::write(staging.path().join(".ready"), digest)?;
        // A damaged runtime is replaced only after its replacement is ready.
        let retired = tempfile::Builder::new()
            .prefix("repair-")
            .tempdir_in(root)?;
        let old = retired.path().join("previous");
        if destination.exists() {
            fs::rename(&destination, &old)?;
        }
        if let Err(e) = fs::rename(staging.path(), &destination) {
            if old.exists() {
                fs::rename(old, &destination)?;
            }
            return Err(e.into());
        }
    }
    Ok(destination)
}

fn run() -> Result<()> {
    let digest =
        option_env!("URL2SPOUT_PAYLOAD_SHA256").ok_or("Build using scripts/stage.ps1 -Release")?;
    let length = option_env!("URL2SPOUT_PAYLOAD_LENGTH")
        .ok_or("Missing payload size")?
        .parse()?;
    let runtime = prepare(
        &env::current_exe()?,
        &cache_root()?,
        digest,
        length,
        option_env!("URL2SPOUT_RUNTIME_DIGESTS").ok_or("Missing runtime file digests")?,
    )?;
    Command::new(runtime.join("url2spout.exe"))
        .current_dir(runtime)
        .args(env::args_os().skip(1))
        .spawn()?;
    Ok(())
}

fn main() -> ExitCode {
    if let Err(error) = run() {
        let message = format!("Could not launch url2spout.\n无法启动 url2spout。\n\n{error}\0");
        let wide: Vec<_> = message.encode_utf16().collect();
        let title: Vec<_> = "url2spout\0".encode_utf16().collect();
        #[link(name = "user32")]
        extern "system" {
            fn MessageBoxW(hwnd: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
        }
        unsafe {
            MessageBoxW(0, wide.as_ptr(), title.as_ptr(), 0x10);
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn same_length_damage_is_repaired_on_warm_launch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let payload = dir.path().join("payload.zip");
        let mut zip = zip::ZipWriter::new(File::create(&payload)?);
        zip.start_file("ui.dll", zip::write::SimpleFileOptions::default())?;
        zip.write_all(b"original")?;
        zip.finish()?;
        let bytes = fs::read(&payload)?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let manifest = format!("{:x} ui.dll", Sha256::digest(b"original"));
        let root = dir.path().join("runtime");
        let launch = || prepare(&payload, &root, &digest, bytes.len() as u64, &manifest);
        let cached = launch()?.join("ui.dll");
        fs::write(&cached, b"modified")?;
        launch()?;
        assert_eq!(fs::read(cached)?, b"original");
        Ok(())
    }
}
