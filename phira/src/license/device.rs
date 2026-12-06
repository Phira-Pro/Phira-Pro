use anyhow::{anyhow, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub struct Device {
    key: Ed25519KeyPair,
    pub registration: Registration,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Registration {
    public_key: String,
    fingerprint: String,
    label: &'static str,
    platform: &'static str,
}

impl Device {
    pub fn load() -> Result<Self> {
        let seed = platform::load_seed()?;
        let key = Ed25519KeyPair::from_seed_unchecked(&seed).map_err(|_| anyhow!("Invalid device key"))?;
        let public_key = URL_SAFE_NO_PAD.encode(key.public_key().as_ref());
        let platform = match std::env::consts::OS {
            "windows" | "linux" | "macos" | "android" | "ios" => std::env::consts::OS,
            _ => "other",
        };
        let label = match platform {
            "windows" => "Windows PC",
            "linux" => "Linux PC",
            "macos" => "Mac",
            "android" => "Android",
            "ios" => "iPhone / iPad",
            _ => "Phira Pro",
        };
        let mut fingerprint = Sha256::new();
        fingerprint.update(b"phira-pro-device-fingerprint-v1\0");
        fingerprint.update(platform.as_bytes());
        fingerprint.update([0]);
        if let Some(id) = platform::stable_id() {
            fingerprint.update(b"platform\0");
            fingerprint.update(id.trim().to_ascii_lowercase());
        } else {
            fingerprint.update(b"key\0");
            fingerprint.update(key.public_key().as_ref());
        }
        Ok(Self {
            key,
            registration: Registration {
                public_key,
                fingerprint: hex::encode(fingerprint.finalize()),
                label,
                platform,
            },
        })
    }

    pub fn public_key(&self) -> &str {
        &self.registration.public_key
    }

    pub fn sign(&self, nonce: &str) -> String {
        URL_SAFE_NO_PAD.encode(self.key.sign(format!("phira-pro-device-v1:{nonce}").as_bytes()).as_ref())
    }
}

#[cfg(not(target_os = "android"))]
fn generate_seed() -> Result<[u8; 32]> {
    use ring::rand::{SecureRandom, SystemRandom};

    let mut seed = [0; 32];
    SystemRandom::new().fill(&mut seed).map_err(|_| anyhow!("Unable to generate a device key"))?;
    Ok(seed)
}

fn read_seed(bytes: &[u8]) -> Result<[u8; 32]> {
    bytes.try_into().context("Invalid device key length")
}

#[cfg(not(any(target_os = "android", target_os = "macos", target_os = "ios")))]
fn read_or_create(
    path: &std::path::Path,
    protect: impl Fn(&[u8]) -> Result<Vec<u8>>,
    unprotect: impl Fn(&[u8]) -> Result<Vec<u8>>,
) -> Result<[u8; 32]> {
    use std::{fs, io::Write};

    match fs::read(path) {
        Ok(data) => return read_seed(&unprotect(&data)?),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    let parent = path.parent().context("Invalid device key path")?;
    fs::create_dir_all(parent)?;
    let seed = generate_seed()?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&protect(&seed)?)?;
    file.as_file().sync_all()?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(seed),
        Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => read_seed(&unprotect(&fs::read(path)?)?),
        Err(err) => Err(err.error.into()),
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::{path::PathBuf, ptr::{null, null_mut}, slice};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
        System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY},
    };

    fn crypt(data: &[u8], protect: bool) -> Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len().try_into()?, pbData: data.as_ptr().cast_mut() };
        let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
        unsafe {
            let success = if protect {
                CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            };
            if success == 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let bytes = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData.cast());
            Ok(bytes)
        }
    }

    pub fn load_seed() -> Result<[u8; 32]> {
        let directory = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Windows user storage is unavailable")?);
        read_or_create(&directory.join("PhiraPro").join("device-key-v1"), |data| crypt(data, true), |data| crypt(data, false))
    }

    pub fn stable_id() -> Option<String> {
        let subkey: Vec<_> = "SOFTWARE\\Microsoft\\Cryptography\0".encode_utf16().collect();
        let name: Vec<_> = "MachineGuid\0".encode_utf16().collect();
        let mut value = [0u16; 80];
        let mut bytes = size_of_val(&value) as u32;
        let result = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                null_mut(), value.as_mut_ptr().cast(), &mut bytes)
        };
        if result != 0 {
            return None;
        }
        let value = String::from_utf16_lossy(&value[..(bytes as usize / 2).saturating_sub(1)]);
        uuid::Uuid::parse_str(&value).ok().map(|uuid| uuid.to_string())
    }
}

#[cfg(target_os = "android")]
mod platform {
    use super::*;
    use jni::{jni_sig, objects::{JObject, JString}, strings::JNIStr, vm::JavaVM};

    fn read_android(method: &'static JNIStr) -> Result<String> {
        Ok(JavaVM::singleton()
            .context("Android Java VM is unavailable")?
            .attach_current_thread(|env| -> jni::errors::Result<String> {
                let activity = unsafe { JObject::from_raw(env, ndk_context::android_context().context() as _) };
                let value = env.call_method(activity, method, jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
                JString::cast_local(env, value)?.try_to_string(env)
            })?)
    }

    pub fn load_seed() -> Result<[u8; 32]> {
        let encoded = read_android(jni::jni_str!("licenseDeviceSeed"))?;
        read_seed(&URL_SAFE_NO_PAD.decode(encoded)?)
    }

    pub fn stable_id() -> Option<String> {
        let value = read_android(jni::jni_str!("licensePlatformId")).ok()?;
        (value.len() >= 12 && value.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(value)
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod platform {
    use super::*;
    use security_framework::passwords::{get_generic_password, set_generic_password};

    pub fn load_seed() -> Result<[u8; 32]> {
        const SERVICE: &str = "pro.phira.license";
        const ACCOUNT: &str = "device-v1";
        match get_generic_password(SERVICE, ACCOUNT) {
            Ok(bytes) => read_seed(&bytes),
            Err(error) if error.code() == -25300 => {
                let seed = generate_seed()?;
                set_generic_password(SERVICE, ACCOUNT, &seed)?;
                Ok(seed)
            }
            Err(error) => Err(error.into()),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn stable_id() -> Option<String> {
        let output = std::process::Command::new("/usr/sbin/ioreg").args(["-rd1", "-c", "IOPlatformExpertDevice"]).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let line = text.lines().find(|line| line.contains("\"IOPlatformUUID\""))?;
        let value = line.split_once('=')?.1.trim().trim_matches('"');
        uuid::Uuid::parse_str(value).ok().map(|uuid| uuid.to_string())
    }

    #[cfg(target_os = "ios")]
    pub fn stable_id() -> Option<String> {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        use objc2_foundation::NSUUID;
        // Called during startup on the UIKit thread, before the authorization scene.
        let device: Retained<AnyObject> = unsafe { msg_send![class!(UIDevice), currentDevice] };
        let id: Option<Retained<NSUUID>> = unsafe { msg_send![&*device, identifierForVendor] };
        id.map(|id| id.UUIDString().to_string())
    }
}

#[cfg(not(any(target_os = "android", target_os = "windows", target_os = "macos", target_os = "ios")))]
mod platform {
    use super::*;
    use std::{fs, io::Write, path::PathBuf, process::{Command, Stdio}};

    pub fn load_seed() -> Result<[u8; 32]> {
        let directory = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or(PathBuf::from(crate::dir::root()?));
        let path = directory.join("phira-pro").join("device-key-v1");
        if !path.exists() && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some() {
            if let Some(seed) = secret_service() {
                return Ok(seed);
            }
        }
        // On desktop sessions without a keyring, NamedTempFile creates a private file.
        read_or_create(&path, |bytes| Ok(bytes.to_vec()), |bytes| Ok(bytes.to_vec()))
    }

    fn secret_service() -> Option<[u8; 32]> {
        const ATTRIBUTES: [&str; 4] = ["application", "pro.phira.license", "item", "device-v1"];
        let found = Command::new("secret-tool").arg("lookup").args(ATTRIBUTES).stderr(Stdio::null()).output().ok()?;
        if found.status.success() {
            let encoded = std::str::from_utf8(&found.stdout).ok()?.trim();
            return read_seed(&URL_SAFE_NO_PAD.decode(encoded).ok()?).ok();
        }
        let seed = generate_seed().ok()?;
        let mut child = Command::new("secret-tool").args(["store", "--label=Phira Pro device authorization"])
            .args(ATTRIBUTES).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        child.stdin.take()?.write_all(URL_SAFE_NO_PAD.encode(seed).as_bytes()).ok()?;
        child.wait().ok()?.success().then_some(seed)
    }

    pub fn stable_id() -> Option<String> {
        let value = fs::read_to_string("/etc/machine-id").ok()?;
        let value = value.trim();
        (value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| value.to_owned())
    }
}
