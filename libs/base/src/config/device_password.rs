use hbb_common::{
    config::{store_path, Config, APP_NAME, ENCRYPT_MAX_LEN, PASSWORD_ENC_VERSION},
    password_security::{decrypt_vec_or_original, encrypt_vec_or_original},
    ResultType,
};
use serde_derive::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

static DEVICE_PASSWORD_CONFIG_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct DevicePasswordConfig {
    #[serde(default)]
    passwords: HashMap<String, Vec<u8>>,
}

impl DevicePasswordConfig {
    pub fn get(device_id: &str) -> Option<Vec<u8>> {
        Self::get_at(device_id, &Self::file())
    }

    pub fn set(device_id: &str, password: &[u8]) -> ResultType<()> {
        Self::set_at(device_id, password, &Self::file())
    }

    pub fn remove(device_id: &str) -> ResultType<()> {
        Self::remove_at(device_id, &Self::file())
    }

    fn get_at(device_id: &str, file: &Path) -> Option<Vec<u8>> {
        if device_id.is_empty() {
            return None;
        }
        let _lock = DEVICE_PASSWORD_CONFIG_LOCK.lock().unwrap();
        let config = match Self::load(file) {
            Ok(config) => config,
            Err(_) => {
                log::error!("Failed to load device password config");
                return None;
            }
        };
        config
            .passwords
            .get(device_id)
            .and_then(|password| Self::decrypt_password(password))
    }

    fn set_at(device_id: &str, password: &[u8], file: &Path) -> ResultType<()> {
        if device_id.is_empty() {
            return Err(anyhow::anyhow!("Device ID must not be empty"));
        }
        if password.is_empty() {
            return Err(anyhow::anyhow!("Device password must not be empty"));
        }
        let _lock = DEVICE_PASSWORD_CONFIG_LOCK.lock().unwrap();
        let mut config = Self::load(file)?;
        if config
            .passwords
            .get(device_id)
            .and_then(|stored| Self::decrypt_password(stored))
            .as_deref()
            == Some(password)
        {
            return Ok(());
        }
        config
            .passwords
            .insert(device_id.to_owned(), Self::encrypt_password(password)?);
        store_path(file.to_path_buf(), &config)
    }

    fn remove_at(device_id: &str, file: &Path) -> ResultType<()> {
        if device_id.is_empty() {
            return Ok(());
        }
        let _lock = DEVICE_PASSWORD_CONFIG_LOCK.lock().unwrap();
        let mut config = Self::load(file)?;
        if config.passwords.remove(device_id).is_some() {
            store_path(file.to_path_buf(), &config)?;
        }
        Ok(())
    }

    fn encrypt_password(password: &[u8]) -> ResultType<Vec<u8>> {
        let encrypted = encrypt_vec_or_original(password, PASSWORD_ENC_VERSION, ENCRYPT_MAX_LEN);
        let (decrypted, success, _) = decrypt_vec_or_original(&encrypted, PASSWORD_ENC_VERSION);
        if success && decrypted == password {
            Ok(encrypted)
        } else {
            Err(anyhow::anyhow!("Failed to encrypt device password"))
        }
    }

    fn decrypt_password(password: &[u8]) -> Option<Vec<u8>> {
        let (decrypted, success, _) = decrypt_vec_or_original(password, PASSWORD_ENC_VERSION);
        if success {
            Some(decrypted)
        } else {
            log::error!("Failed to decrypt a stored device password");
            None
        }
    }

    fn load(file: &Path) -> ResultType<Self> {
        match fs::read_to_string(file) {
            Ok(content) => hbb_common::toml::from_str(&content)
                .map_err(|_| anyhow::anyhow!("Invalid device password config")),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err.into()),
        }
    }

    fn file() -> PathBuf {
        Config::path(format!(
            "{}_device_passwords.toml",
            *APP_NAME.read().unwrap()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn init_crypto() {
        hbb_common::sodiumoxide::init().expect("failed to initialize sodiumoxide");
    }

    fn test_file(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "rustdesk-device-password-{name}-{}-{nonce}.toml",
            std::process::id()
        ))
    }

    #[test]
    fn stores_reads_and_removes_encrypted_passwords() {
        init_crypto();
        let file = test_file("roundtrip");
        let password_a = b"password-hash-a";
        let password_b = b"password-hash-b";

        DevicePasswordConfig::set_at("1001", password_a, &file).unwrap();
        DevicePasswordConfig::set_at("1002", password_b, &file).unwrap();

        assert_eq!(
            DevicePasswordConfig::get_at("1001", &file).as_deref(),
            Some(password_a.as_slice())
        );
        assert_eq!(
            DevicePasswordConfig::get_at("1002", &file).as_deref(),
            Some(password_b.as_slice())
        );
        assert_eq!(DevicePasswordConfig::get_at("", &file), None);
        assert!(DevicePasswordConfig::set_at("", password_a, &file).is_err());

        let stored = DevicePasswordConfig::load(&file).unwrap();
        assert_ne!(stored.passwords["1001"], password_a);
        let (decrypted, success, _) =
            decrypt_vec_or_original(&stored.passwords["1001"], PASSWORD_ENC_VERSION);
        assert!(success);
        assert_eq!(decrypted, password_a);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        DevicePasswordConfig::remove_at("1001", &file).unwrap();
        assert_eq!(DevicePasswordConfig::get_at("1001", &file), None);
        assert_eq!(
            DevicePasswordConfig::get_at("1002", &file).as_deref(),
            Some(password_b.as_slice())
        );
        DevicePasswordConfig::remove_at("", &file).unwrap();

        fs::remove_file(file).unwrap();
    }

    #[test]
    fn rejects_an_undecryptable_entry_without_affecting_other_devices() {
        init_crypto();
        let file = test_file("invalid-entry");
        let password = b"password-hash";
        let mut config = DevicePasswordConfig::default();
        config
            .passwords
            .insert("1001".to_owned(), b"00invalid-ciphertext".to_vec());
        config.passwords.insert(
            "1002".to_owned(),
            DevicePasswordConfig::encrypt_password(password).unwrap(),
        );
        store_path(file.clone(), &config).unwrap();

        assert_eq!(DevicePasswordConfig::get_at("1001", &file), None);
        assert_eq!(
            DevicePasswordConfig::get_at("1002", &file).as_deref(),
            Some(password.as_slice())
        );

        fs::remove_file(file).unwrap();
    }
}
