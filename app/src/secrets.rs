//! Session credentials in each platform's protected storage.
//!
//! - Android: an AES-256-GCM key per host in the Android Keystore wraps the credential; only the
//!   ciphertext is written to the app's private files. Removing the host deletes the key.
//! - iOS: a Keychain generic password, available after first unlock, on this device only and
//!   never synchronized.
//! - Windows development builds: DPAPI for the current user.
//! - Other desktop development builds: a file readable only by the user.

use std::{
    io,
    path::{Path, PathBuf},
};

use arco_mobile_core::hosts::SecretStore;

/// The store for this platform. `dir` is the app's private data directory.
pub fn platform_store(dir: &Path) -> Box<dyn SecretStore> {
    let dir = dir.join("secrets");
    #[cfg(target_os = "android")]
    return Box::new(android::KeystoreSecrets { dir });
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    {
        let _ = dir;
        return Box::new(apple::KeychainSecrets);
    }
    #[cfg(windows)]
    return Box::new(windows::DpapiSecrets { dir });
    #[cfg(not(any(target_os = "android", target_os = "ios", target_os = "macos", windows)))]
    return Box::new(file::FileSecrets { dir });
}

/// Keys are local host IDs: lowercase hexadecimal, never a path.
fn checked(key: &str) -> io::Result<&str> {
    if !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(key)
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid secret key",
        ))
    }
}

#[allow(dead_code)]
fn blob_path(dir: &Path, key: &str) -> io::Result<PathBuf> {
    Ok(dir.join(format!("{}.bin", checked(key)?)))
}

#[allow(dead_code)]
fn read_blob(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[allow(dead_code)]
fn write_blob(dir: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let staging = path.with_extension("tmp");
    std::fs::write(&staging, bytes)?;
    std::fs::rename(&staging, path)
}

#[allow(dead_code)]
fn remove_blob(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(target_os = "android")]
mod android {
    use std::{io, path::PathBuf};

    use arco_mobile_core::hosts::SecretStore;
    use jni::{
        JNIEnv,
        objects::{JByteArray, JObject, JValue},
    };

    const KEYSTORE: &str = "AndroidKeyStore";
    const TRANSFORMATION: &str = "AES/GCM/NoPadding";
    const BUILDER: &str = "android/security/keystore/KeyGenParameterSpec$Builder";

    pub struct KeystoreSecrets {
        pub dir: PathBuf,
    }

    fn alias(key: &str) -> io::Result<String> {
        Ok(format!("arco-host-{}", super::checked(key)?))
    }

    fn env() -> io::Result<JNIEnv<'static>> {
        // SAFETY: Makepad attaches the calling thread to the app's JVM and returns its JNIEnv,
        // which stays valid for the lifetime of the thread.
        unsafe {
            let raw =
                makepad_widgets::makepad_platform::os::linux::android::android_jni::attach_jni_env(
                );
            JNIEnv::from_raw(raw as *mut jni::sys::JNIEnv).map_err(failure)
        }
    }

    fn failure(error: impl std::fmt::Display) -> io::Error {
        io::Error::other(format!("Android Keystore: {error}"))
    }

    /// Runs one JNI sequence, clearing any Java exception it left behind.
    fn with_env<T>(
        run: impl for<'a> FnOnce(&mut JNIEnv<'a>) -> jni::errors::Result<T>,
    ) -> io::Result<T> {
        let mut env = env()?;
        let result = env.with_local_frame(32, |env| run(env));
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result.map_err(failure)
    }

    fn keystore<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let name = env.new_string(KEYSTORE)?;
        let store = env
            .call_static_method(
                "java/security/KeyStore",
                "getInstance",
                "(Ljava/lang/String;)Ljava/security/KeyStore;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        let null = JObject::null();
        env.call_method(
            &store,
            "load",
            "(Ljava/security/KeyStore$LoadStoreParameter;)V",
            &[JValue::Object(&null)],
        )?;
        Ok(store)
    }

    fn existing_key<'a>(env: &mut JNIEnv<'a>, alias: &str) -> jni::errors::Result<JObject<'a>> {
        let store = keystore(env)?;
        let alias = env.new_string(alias)?;
        let null = JObject::null();
        env.call_method(
            &store,
            "getKey",
            "(Ljava/lang/String;[C)Ljava/security/Key;",
            &[JValue::Object(&alias), JValue::Object(&null)],
        )?
        .l()
    }

    fn create_key<'a>(env: &mut JNIEnv<'a>, alias: &str) -> jni::errors::Result<JObject<'a>> {
        // KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT
        let purposes = 1 | 2;
        let alias = env.new_string(alias)?;
        let builder = env.new_object(
            BUILDER,
            "(Ljava/lang/String;I)V",
            &[JValue::Object(&alias), JValue::Int(purposes)],
        )?;
        let gcm = env.new_string("GCM")?;
        let modes = env.new_object_array(1, "java/lang/String", &gcm)?;
        env.call_method(
            &builder,
            "setBlockModes",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&modes)],
        )?;
        let none = env.new_string("NoPadding")?;
        let paddings = env.new_object_array(1, "java/lang/String", &none)?;
        env.call_method(
            &builder,
            "setEncryptionPaddings",
            "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Object(&paddings)],
        )?;
        env.call_method(
            &builder,
            "setKeySize",
            "(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Int(256)],
        )?;
        let spec = env
            .call_method(
                &builder,
                "build",
                "()Landroid/security/keystore/KeyGenParameterSpec;",
                &[],
            )?
            .l()?;
        let algorithm = env.new_string("AES")?;
        let provider = env.new_string(KEYSTORE)?;
        let generator = env
            .call_static_method(
                "javax/crypto/KeyGenerator",
                "getInstance",
                "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
                &[JValue::Object(&algorithm), JValue::Object(&provider)],
            )?
            .l()?;
        env.call_method(
            &generator,
            "init",
            "(Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[JValue::Object(&spec)],
        )?;
        env.call_method(&generator, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?
            .l()
    }

    fn cipher<'a>(env: &mut JNIEnv<'a>) -> jni::errors::Result<JObject<'a>> {
        let transformation = env.new_string(TRANSFORMATION)?;
        env.call_static_method(
            "javax/crypto/Cipher",
            "getInstance",
            "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            &[JValue::Object(&transformation)],
        )?
        .l()
    }

    fn final_bytes(
        env: &mut JNIEnv<'_>,
        cipher: &JObject<'_>,
        input: &[u8],
    ) -> jni::errors::Result<Vec<u8>> {
        let input = env.byte_array_from_slice(input)?;
        let output = env
            .call_method(cipher, "doFinal", "([B)[B", &[JValue::Object(&input)])?
            .l()?;
        env.convert_byte_array(JByteArray::from(output))
    }

    impl SecretStore for KeystoreSecrets {
        fn load(&self, key: &str) -> io::Result<Option<String>> {
            let path = super::blob_path(&self.dir, key)?;
            let Some(blob) = super::read_blob(&path)? else {
                return Ok(None);
            };
            let (&iv_len, rest) = blob
                .split_first()
                .ok_or_else(|| failure("empty credential file"))?;
            let iv_len = usize::from(iv_len);
            if rest.len() < iv_len {
                return Err(failure("truncated credential file"));
            }
            let (iv, sealed) = rest.split_at(iv_len);
            let alias = alias(key)?;
            let plain = with_env(|env| {
                let secret = existing_key(env, &alias)?;
                if secret.is_null() {
                    return Ok(None);
                }
                let cipher = cipher(env)?;
                let iv = env.byte_array_from_slice(iv)?;
                let spec = env.new_object(
                    "javax/crypto/spec/GCMParameterSpec",
                    "(I[B)V",
                    &[JValue::Int(128), JValue::Object(&iv)],
                )?;
                // Cipher.DECRYPT_MODE
                env.call_method(
                    &cipher,
                    "init",
                    "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
                    &[
                        JValue::Int(2),
                        JValue::Object(&secret),
                        JValue::Object(&spec),
                    ],
                )?;
                final_bytes(env, &cipher, sealed).map(Some)
            })?;
            plain
                .map(|bytes| String::from_utf8(bytes).map_err(failure))
                .transpose()
        }

        fn save(&self, key: &str, secret: &str) -> io::Result<()> {
            let path = super::blob_path(&self.dir, key)?;
            let alias = alias(key)?;
            let (iv, sealed) = with_env(|env| {
                let mut key = existing_key(env, &alias)?;
                if key.is_null() {
                    key = create_key(env, &alias)?;
                }
                let cipher = cipher(env)?;
                // Cipher.ENCRYPT_MODE; the provider chooses a fresh IV.
                env.call_method(
                    &cipher,
                    "init",
                    "(ILjava/security/Key;)V",
                    &[JValue::Int(1), JValue::Object(&key)],
                )?;
                let iv = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
                let iv = env.convert_byte_array(JByteArray::from(iv))?;
                let sealed = final_bytes(env, &cipher, secret.as_bytes())?;
                Ok((iv, sealed))
            })?;
            let iv_len = u8::try_from(iv.len()).map_err(failure)?;
            let mut blob = Vec::with_capacity(1 + iv.len() + sealed.len());
            blob.push(iv_len);
            blob.extend_from_slice(&iv);
            blob.extend_from_slice(&sealed);
            super::write_blob(&self.dir, &path, &blob)
        }

        fn delete(&self, key: &str) -> io::Result<()> {
            super::remove_blob(&super::blob_path(&self.dir, key)?)?;
            let alias = alias(key)?;
            with_env(|env| {
                let store = keystore(env)?;
                let alias = env.new_string(&alias)?;
                env.call_method(
                    &store,
                    "deleteEntry",
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&alias)],
                )?;
                Ok(())
            })
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
mod apple {
    use std::io;

    use arco_mobile_core::hosts::SecretStore;
    use security_framework::passwords::{self, PasswordOptions};

    const SERVICE: &str = "dev.arco.mobile.host";
    /// errSecItemNotFound
    const NOT_FOUND: i32 = -25300;

    pub struct KeychainSecrets;

    fn failure(error: security_framework::base::Error) -> io::Error {
        io::Error::other(format!("Keychain: {error}"))
    }

    impl SecretStore for KeychainSecrets {
        fn load(&self, key: &str) -> io::Result<Option<String>> {
            let account = super::checked(key)?;
            match passwords::generic_password(PasswordOptions::new_generic_password(
                SERVICE, account,
            )) {
                Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(io::Error::other),
                Err(error) if error.code() == NOT_FOUND => Ok(None),
                Err(error) => Err(failure(error)),
            }
        }

        fn save(&self, key: &str, secret: &str) -> io::Result<()> {
            let account = super::checked(key)?;
            self.delete(account)?;
            #[allow(unused_mut)]
            let mut options = PasswordOptions::new_generic_password(SERVICE, account);
            #[cfg(target_os = "ios")]
            {
                use security_framework::access_control::{ProtectionMode, SecAccessControl};
                let access = SecAccessControl::create_with_protection(
                    Some(ProtectionMode::AccessibleAfterFirstUnlockThisDeviceOnly),
                    0,
                )
                .map_err(failure)?;
                options.set_access_control(access);
                options.set_access_synchronized(Some(false));
            }
            passwords::set_generic_password_options(secret.as_bytes(), options).map_err(failure)
        }

        fn delete(&self, key: &str) -> io::Result<()> {
            let account = super::checked(key)?;
            match passwords::delete_generic_password(SERVICE, account) {
                Ok(()) => Ok(()),
                Err(error) if error.code() == NOT_FOUND => Ok(()),
                Err(error) => Err(failure(error)),
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{io, path::PathBuf, ptr};

    use arco_mobile_core::hosts::SecretStore;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };

    pub struct DpapiSecrets {
        pub dir: PathBuf,
    }

    fn transform(input: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        let blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(input.len()).map_err(io::Error::other)?,
            pbData: input.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };
        // SAFETY: the input blob points at `input` for the duration of the call; on success the
        // output is a LocalAlloc buffer that is copied and freed below.
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &blob,
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &blob,
                    ptr::null_mut(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            }
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: DPAPI returned `cbData` bytes at `pbData`.
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
        // SAFETY: the buffer was allocated by DPAPI with LocalAlloc.
        unsafe { LocalFree(output.pbData.cast()) };
        Ok(bytes)
    }

    impl SecretStore for DpapiSecrets {
        fn load(&self, key: &str) -> io::Result<Option<String>> {
            let Some(blob) = super::read_blob(&super::blob_path(&self.dir, key)?)? else {
                return Ok(None);
            };
            let plain = transform(&blob, false)?;
            String::from_utf8(plain).map(Some).map_err(io::Error::other)
        }

        fn save(&self, key: &str, secret: &str) -> io::Result<()> {
            let path = super::blob_path(&self.dir, key)?;
            super::write_blob(&self.dir, &path, &transform(secret.as_bytes(), true)?)
        }

        fn delete(&self, key: &str) -> io::Result<()> {
            super::remove_blob(&super::blob_path(&self.dir, key)?)
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "macos", windows)))]
mod file {
    use std::{io, path::PathBuf};

    use arco_mobile_core::hosts::SecretStore;

    /// Development builds on Linux only. The file is readable by the user alone.
    pub struct FileSecrets {
        pub dir: PathBuf,
    }

    impl SecretStore for FileSecrets {
        fn load(&self, key: &str) -> io::Result<Option<String>> {
            super::read_blob(&super::blob_path(&self.dir, key)?)?
                .map(|bytes| String::from_utf8(bytes).map_err(io::Error::other))
                .transpose()
        }

        fn save(&self, key: &str, secret: &str) -> io::Result<()> {
            use std::os::unix::fs::PermissionsExt;
            let path = super::blob_path(&self.dir, key)?;
            super::write_blob(&self.dir, &path, secret.as_bytes())?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        }

        fn delete(&self, key: &str) -> io::Result<()> {
            super::remove_blob(&super::blob_path(&self.dir, key)?)
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trips_and_keeps_no_plain_text() {
        let dir = tempfile_dir();
        let store = platform_store(&dir);
        store.save("abc123", "id.secret-value").unwrap();
        let blob = std::fs::read(dir.join("secrets").join("abc123.bin")).unwrap();
        assert!(!blob.windows(12).any(|window| window == b"secret-value"));
        assert_eq!(
            store.load("abc123").unwrap().as_deref(),
            Some("id.secret-value")
        );
        store.delete("abc123").unwrap();
        assert_eq!(store.load("abc123").unwrap(), None);
        assert!(store.save("../escape", "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tempfile_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "arco-mobile-secrets-{}",
            arco_mobile_core::random::hex(6)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
