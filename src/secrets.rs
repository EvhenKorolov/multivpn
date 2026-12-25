//! Сохранённые логины и пароли: диспетчер учётных данных Windows.
use std::{io, ptr, slice};
use windows_sys::Win32::Security::Credentials::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn target(profile: &str, kind: &str) -> Vec<u16> {
    wide(&format!("MultiVPN/{kind}/{profile}"))
}

pub fn save(profile: &str, kind: &str, user: &str, password: &str) -> io::Result<()> {
    let mut target = target(profile, kind);
    let mut user = wide(user);
    let mut blob = password.as_bytes().to_vec();
    let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
    cred.Type = CRED_TYPE_GENERIC;
    cred.TargetName = target.as_mut_ptr();
    cred.UserName = user.as_mut_ptr();
    cred.CredentialBlobSize = blob.len() as u32;
    cred.CredentialBlob = blob.as_mut_ptr();
    cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
    if unsafe { CredWriteW(&cred, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub fn load(profile: &str, kind: &str) -> Option<(String, String)> {
    let target = target(profile, kind);
    let mut cred: *mut CREDENTIALW = ptr::null_mut();
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) } == 0 {
        return None;
    }
    unsafe {
        let c = &*cred;
        let mut user = String::new();
        if !c.UserName.is_null() {
            let len = (0..).take_while(|&i| *c.UserName.add(i) != 0).count();
            user = String::from_utf16_lossy(slice::from_raw_parts(c.UserName, len));
        }
        let blob = if c.CredentialBlobSize == 0 {
            Vec::new()
        } else {
            slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
        };
        CredFree(cred as *const _);
        Some((user, String::from_utf8(blob).ok()?))
    }
}

pub fn forget(profile: &str) {
    for kind in ["Auth", "Private Key"] {
        unsafe { CredDeleteW(target(profile, kind).as_ptr(), CRED_TYPE_GENERIC, 0) };
    }
}

pub fn exists(profile: &str) -> bool {
    ["Auth", "Private Key"].iter().any(|k| load(profile, k).is_some())
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let id = "test-profile-roundtrip";
        super::save(id, "Auth", "юзер", "п@роль\"\\").unwrap();
        assert_eq!(super::load(id, "Auth"), Some(("юзер".into(), "п@роль\"\\".into())));
        super::forget(id);
        assert!(!super::exists(id));
    }
}
