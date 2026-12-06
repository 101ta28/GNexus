//! Start the unmodified, signed ViGEmBus setup shipped in the Windows bundle.
use sha2::{Digest, Sha256};
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

const INSTALLER: &str = "ViGEmBus/ViGEmBus_1.22.0_x64_x86_arm64.exe";
const SHA256: &str = "89220a7865076b342892f98865f3499fb7c4cfd673159e89d352c360fd014c6a";
static INSTALLING: Mutex<()> = Mutex::new(());

pub fn install(resources: &Path) -> Result<&'static str, String> {
    let _guard = INSTALLING.try_lock().map_err(|_| "ViGEmBus: installation in progress".to_string())?;
    if super::gamepad_status()? {
        return Ok("ready");
    }
    let path = resources.join(INSTALLER);
    // Keep the verified file open without write/delete sharing while setup runs.
    let mut file = File::options().read(true).share_mode(1).open(&path).map_err(|e| format!("{INSTALLER}: {e}"))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
    if format!("{:x}", hash.finalize()) != SHA256 {
        return Err("ViGEmBus: SHA-256 mismatch".into());
    }
    // The vendor's interactive setup handles UAC. Do not elevate G Nexus.
    let status = Command::new(&path).arg("/norestart").status().map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) if super::gamepad_status()? => Ok("ready"),
        Some(0) => Ok("unavailable"),
        Some(1602 | 1223) => Ok("cancelled"),
        Some(3010 | 1641) => Ok("restart"),
        _ => Err(format!("ViGEmBus: {status}")),
    }
}
