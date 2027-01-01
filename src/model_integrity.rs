//! SHA-256 of the unpacked models at dkaraush/tinyasr 39021c5372df3d311c9968583c60331e03ab097b.
//! Always parse the same buffer that was verified, even if the disk file changes.
use std::io::Read;
use std::path::Path;
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const DIGESTS: &str = include_str!("../assets/models.sha256");
const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn sha256(bytes: &[u8]) -> Result<String, String> {
    let size = u32::try_from(bytes.len()).map_err(|_| "Model too large")?;
    let mut hash = [0u8; 32];
    // BCrypt consumes the input and fills the caller-owned output during this call.
    let status = unsafe {
        BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, bytes.as_ptr(), size, hash.as_mut_ptr(), 32)
    };
    if status != 0 {
        return Err("Windows could not verify the model".into());
    }
    Ok(hash.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn verify(name: &str, bytes: &[u8]) -> Result<(), String> {
    let expected = DIGESTS.lines().filter_map(|line| line.split_once("  "))
        .find_map(|(hash, file)| (file == name).then_some(hash))
        .ok_or_else(|| format!("Unrecognized model {name}"))?;
    if sha256(bytes)? != expected {
        return Err(format!("SHA-256 mismatch for {name}. Replace it with a verified model."));
    }
    Ok(())
}

pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("Missing model name")?;
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|file| file.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{name}: {e}"))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("Model {name} exceeds the size limit"));
    }
    verify(name, &bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_sha256_and_rejects_unknown_or_replaced_models() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(verify("unknown.tzf", b"TZF").is_err());
        for line in DIGESTS.lines() {
            let (hash, name) = line.split_once("  ").unwrap();
            assert_eq!(hash.len(), 64);
            assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(verify(name, b"TZF").unwrap_err().contains("SHA-256 mismatch"));
        }
    }
}
