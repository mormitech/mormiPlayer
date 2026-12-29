//! Is a file on a network share (SMB, AFP, NFS, WebDAV, sshfs…)? mpv only buffers ahead for
//! URLs; a file on a mounted share looks local to it, so mormiPlayer turns the cache on itself.

/// True for a path on a network file system. Unknown or unreadable paths count as local.
pub fn is_network_path(path: &str) -> bool {
    if path.is_empty() || path.contains("://") {
        return false;
    }
    imp::is_network(path)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, CString};

    pub fn is_network(path: &str) -> bool {
        let Ok(c) = CString::new(path) else { return false };
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
            return false;
        }
        if st.f_flags & libc::MNT_LOCAL as u32 != 0 {
            return false;
        }
        let kind = unsafe { CStr::from_ptr(st.f_fstypename.as_ptr()) }.to_string_lossy().to_lowercase();
        // anything not local: smbfs, afpfs, nfs, webdav, ftp, macFUSE mounts…
        !kind.is_empty()
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use std::ffi::CString;

    // statfs f_type values (linux/magic.h)
    const NETWORK: &[i64] = &[
        0xFE53_4D42, // SMB2
        0xFF53_4D42, // CIFS
        0x517B,      // SMB
        0x6969,      // NFS
        0x6573_5546, // FUSE (sshfs, gvfs, rclone…)
        0x5346_414F, // AFS
        0x0BD0_0BD0, // Lustre
        0x0102_1997, // 9P
        0x00C3_6400, // Ceph
    ];

    pub fn is_network(path: &str) -> bool {
        let Ok(c) = CString::new(path) else { return false };
        let mut st: libc::statfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
            return false;
        }
        NETWORK.contains(&(st.f_type as i64))
    }
}

#[cfg(windows)]
mod imp {
    const DRIVE_REMOTE: u32 = 4;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }

    pub fn is_network(path: &str) -> bool {
        let p = path.replace('/', "\\");
        // \\server\share and \\?\UNC\server\share
        if p.starts_with("\\\\") && !p.starts_with("\\\\?\\") || p.starts_with("\\\\?\\UNC\\") {
            return true;
        }
        let p = p.strip_prefix("\\\\?\\").unwrap_or(&p);
        let b = p.as_bytes();
        if b.len() < 2 || b[1] != b':' {
            return false;
        }
        let root: Vec<u16> = format!("{}:\\", &p[..1]).encode_utf16().chain(Some(0)).collect();
        unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn local_paths_and_urls() {
        assert!(!super::is_network_path(""));
        assert!(!super::is_network_path("https://example.com/a.mkv"));
        assert!(!super::is_network_path(env!("CARGO_MANIFEST_DIR")));
    }
}
