//! Owner-only NTFS ACL helpers shared by the Windows adapter and `or_ipc`.
//!
//! The crate stays dependency-free: the few Win32 entry points are declared
//! here as `extern "system"` instead of pulling in `windows-sys`. The SDDL
//! strings are the same ones `or_ipc`'s named pipes use (`D:P(A;;GA;;;OW)` for
//! a file, `D:P(A;OICI;GA;;;OW)` for a directory), so a private runtime
//! directory, an IPC descriptor or a project staging file all restrict access
//! to the owning user without copying POSIX mode bits.
#![cfg(windows)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr::{addr_of, null_mut};

type Handle = *mut c_void;
type Bool = i32;
type Dword = u32;

const INVALID_HANDLE_VALUE: Handle = -1isize as Handle;
/// SDDL for a file or pipe the owner alone may touch.
pub const OWNER_ONLY_DACL: &str = "D:P(A;;GA;;;OW)";
/// SDDL for a directory and its children the owner alone may touch.
pub const OWNER_ONLY_DIRECTORY_DACL: &str = "D:P(A;OICI;GA;;;OW)";

const GENERIC_WRITE: Dword = 0x4000_0000;
const READ_CONTROL: Dword = 0x0002_0000;
const FILE_GENERIC_WRITE: Dword = GENERIC_WRITE | READ_CONTROL;
const CREATE_NEW: Dword = 1;
const FILE_ATTRIBUTE_NORMAL: Dword = 0x80;
const OPEN_EXISTING: Dword = 3;
const FILE_FLAG_BACKUP_SEMANTICS: Dword = 0x0200_0000;
const FILE_SHARE_READ: Dword = 0x1;
const FILE_SHARE_WRITE: Dword = 0x2;
const FILE_SHARE_DELETE: Dword = 0x4;
const SDDL_REVISION_1: Dword = 1;
const MOVEFILE_REPLACE_EXISTING: Dword = 0x1;
const MOVEFILE_WRITE_THROUGH: Dword = 0x8;
const ERROR_ACCESS_DENIED: Dword = 5;
const ERROR_SHARING_VIOLATION: Dword = 32;
const REPLACE_ATTEMPTS: u32 = 8;

const OWNER_SECURITY_INFORMATION: Dword = 0x0000_0001;
const DACL_SECURITY_INFORMATION: Dword = 0x0000_0004;
const SE_FILE_OBJECT: Dword = 1;
const ACL_SIZE_INFORMATION_CLASS: Dword = 2;
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

#[repr(C)]
struct SecurityAttributes {
    n_length: Dword,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: Bool,
}

#[repr(C)]
struct AclSizeInformation {
    ace_count: Dword,
    acl_bytes_in_use: Dword,
    acl_bytes_free: Dword,
}

#[repr(C)]
struct AceHeader {
    ace_type: u8,
    ace_flags: u8,
    ace_size: u16,
}

#[repr(C)]
struct AccessAllowedAce {
    header: AceHeader,
    mask: Dword,
    sid_start: Dword,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_sd: *const u16,
        revision: Dword,
        security_descriptor: *mut *mut c_void,
        security_descriptor_size: *mut Dword,
    ) -> Bool;
    fn GetSecurityInfo(
        handle: Handle,
        object_type: Dword,
        security_info: Dword,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> Dword;
    fn GetAclInformation(acl: *mut c_void, info: *mut c_void, length: Dword, class: Dword) -> Bool;
    fn GetAce(acl: *mut c_void, ace_index: Dword, ace: *mut *mut c_void) -> Bool;
    fn ConvertStringSidToSidW(string_sid: *const u16, sid: *mut *mut c_void) -> Bool;
    fn EqualSid(sid1: *mut c_void, sid2: *mut c_void) -> Bool;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(memory: *mut c_void) -> *mut c_void;
    fn GetLastError() -> Dword;
    fn CloseHandle(handle: Handle) -> Bool;
    fn CreateDirectoryW(path: *const u16, attributes: *const SecurityAttributes) -> Bool;
    fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: Dword) -> Bool;
    fn CreateFileW(
        file_name: *const u16,
        desired_access: Dword,
        share_mode: Dword,
        security_attributes: *const SecurityAttributes,
        creation_disposition: Dword,
        flags_and_attributes: Dword,
        template_file: Handle,
    ) -> Handle;
}

/// A live `SECURITY_ATTRIBUTES` built from an SDDL string (owner-only DACL).
///
/// The descriptor is freed on drop; pass [`as_ptr`](Self::as_ptr) to a Win32
/// creation call that runs while this value is alive.
pub struct OwnedSecurityAttributes {
    descriptor: *mut c_void,
    attributes: SecurityAttributes,
}

impl OwnedSecurityAttributes {
    /// Builds attributes from an SDDL string, e.g. `D:P(A;;GA;;;OW)`.
    pub fn new(sddl: &str) -> io::Result<Self> {
        let sddl: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut descriptor = null_mut();
        // SAFETY: `sddl` is a NUL-terminated UTF-16 buffer that outlives the
        // call, `SDDL_REVISION_1` is the only revision the function accepts,
        // `descriptor` is a live out-parameter owned here, and the size
        // out-parameter is optional (passed null). On success the function
        // hands over a `LocalAlloc`-owned descriptor that `Drop` frees.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        } == 0
        {
            return Err(last_windows_error());
        }
        Ok(Self {
            descriptor,
            attributes: SecurityAttributes {
                n_length: std::mem::size_of::<SecurityAttributes>() as Dword,
                lp_security_descriptor: descriptor,
                b_inherit_handle: 0,
            },
        })
    }

    /// The pointer to pass as the `lpSecurityAttributes` argument.
    pub fn as_ptr(&self) -> *const c_void {
        (&self.attributes as *const SecurityAttributes).cast()
    }
}

impl Drop for OwnedSecurityAttributes {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` was returned by
            // `ConvertStringSecurityDescriptorToSecurityDescriptorW` and is
            // freed exactly once — `Drop` runs once.
            unsafe {
                LocalFree(self.descriptor);
            }
        }
    }
}

/// Replaces `destination` with `source` atomically
/// (`MoveFileExW(REPLACE_EXISTING | WRITE_THROUGH)`), retrying what the
/// Windows file layer reports while Defender, the indexer or an Explorer
/// preview holds the destination open: ERROR_ACCESS_DENIED (5) and
/// ERROR_SHARING_VIOLATION (32). Eight attempts over roughly 190 ms; a
/// permanent error is returned at once.
pub fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination_wide: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut attempt = 0_u32;
    loop {
        // SAFETY: both buffers are NUL-terminated UTF-16 owned here for the
        // whole retry loop; the call has no out-parameters and each attempt is
        // idempotent.
        let moved = unsafe {
            MoveFileExW(
                source_wide.as_ptr(),
                destination_wide.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if moved != 0 {
            return Ok(());
        }
        let error = last_windows_error();
        let code = error.raw_os_error().map(|value| value as u32);
        let transient = matches!(code, Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION));
        if !transient || attempt + 1 >= REPLACE_ATTEMPTS {
            return Err(error);
        }
        attempt += 1;
        let millis = 5_u64 << attempt.saturating_sub(1).min(5);
        std::thread::sleep(std::time::Duration::from_millis(millis.min(64)));
    }
}

/// The calling thread's last Win32 error as an `io::Error`.
pub fn last_windows_error() -> io::Error {
    // SAFETY: `GetLastError` takes no arguments and only reads the calling
    // thread's last-error slot.
    io::Error::from_raw_os_error(unsafe { GetLastError() } as i32)
}

/// Creates an empty directory whose DACL grants the owner full control only.
///
/// Unlike `create_dir_all`, this fails when the directory already exists: the
/// caller owns the directory's lifetime and its ACL.
pub fn create_private_directory(path: &Path) -> io::Result<()> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let security = OwnedSecurityAttributes::new(OWNER_ONLY_DIRECTORY_DACL)?;
    // SAFETY: `path` is NUL-terminated UTF-16, and `security` owns the live
    // `SECURITY_ATTRIBUTES` and its descriptor until the call returns; both
    // outlive this statement.
    if unsafe { CreateDirectoryW(path.as_ptr(), security.as_ptr().cast()) } == 0 {
        return Err(last_windows_error());
    }
    Ok(())
}

/// Creates a new owner-only file (`CREATE_NEW`: an existing file is refused).
pub fn create_private_file(path: &Path) -> io::Result<File> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let security = OwnedSecurityAttributes::new(OWNER_ONLY_DACL)?;
    // SAFETY: `path` is NUL-terminated UTF-16, `security` outlives the call, the
    // template handle argument is optional (null), and `CREATE_NEW` means this
    // never truncates a file someone else owns. The returned handle is checked
    // against `INVALID_HANDLE_VALUE` before it is adopted by `File`.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_GENERIC_WRITE,
            0,
            security.as_ptr().cast(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_windows_error());
    }
    // SAFETY: the handle is valid (checked above), uniquely owned by this
    // function, and never closed elsewhere — `File` takes sole ownership.
    Ok(unsafe { File::from_raw_handle(handle) })
}

/// Opens a file or directory for a DACL inspection.
pub fn open_for_security(path: &Path) -> io::Result<*mut c_void> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `path` is NUL-terminated UTF-16 that outlives the call, the file
    // template argument is null, and `FILE_FLAG_BACKUP_SEMANTICS` is what makes
    // a directory openable by `CreateFileW`.
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            READ_CONTROL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null_mut(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        Err(last_windows_error())
    } else {
        Ok(handle)
    }
}

/// Closes a handle returned by [`open_for_security`] or another Win32 call.
///
/// # Safety
/// `handle` must be a live handle the caller owns and closes exactly once.
pub unsafe fn close_handle(handle: *mut c_void) {
    // SAFETY: delegated to the caller by this function's contract.
    unsafe {
        CloseHandle(handle);
    }
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `0` was returned by one of the `Local*` allocations and
            // is freed exactly once, here; the null case is refused above.
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

/// Whether a live file/pipe handle carries the single owner-only ACE
/// (`S-1-3-4`, `ACCESS_ALLOWED`, full control).
///
/// # Safety
/// `handle` must be a live kernel handle valid for `GetSecurityInfo`.
pub unsafe fn has_owner_only_dacl(handle: *mut c_void, object_type: i32) -> io::Result<bool> {
    let object_type = object_type as Dword;
    // SAFETY: `handle` is a live handle of the object named by `object_type`,
    // borrowed for this call. Every out-parameter is a local that Windows
    // either fills or leaves as the null it started as, and each returned
    // allocation is wrapped in `LocalAllocation`.
    unsafe {
        let mut owner = null_mut();
        let mut dacl = null_mut();
        let mut descriptor = null_mut();
        let result = GetSecurityInfo(
            handle,
            object_type,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut descriptor,
        );
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result as i32));
        }
        let _descriptor = LocalAllocation(descriptor);
        if owner.is_null() || dacl.is_null() {
            return Ok(false);
        }

        let mut size = AclSizeInformation {
            ace_count: 0,
            acl_bytes_in_use: 0,
            acl_bytes_free: 0,
        };
        if GetAclInformation(
            dacl,
            (&mut size as *mut AclSizeInformation).cast(),
            std::mem::size_of::<AclSizeInformation>() as Dword,
            ACL_SIZE_INFORMATION_CLASS,
        ) == 0
            || size.ace_count != 1
        {
            return Ok(false);
        }

        let mut ace = null_mut();
        if GetAce(dacl, 0, &mut ace) == 0 || ace.is_null() {
            return Ok(false);
        }
        let header = &*ace.cast::<AceHeader>();
        if header.ace_type != ACCESS_ALLOWED_ACE_TYPE {
            return Ok(false);
        }
        let allowed = &*ace.cast::<AccessAllowedAce>();
        let ace_sid = addr_of!(allowed.sid_start).cast_mut().cast();
        let owner_rights_text: Vec<u16> = "S-1-3-4".encode_utf16().chain(Some(0)).collect();
        let mut owner_rights = null_mut();
        if ConvertStringSidToSidW(owner_rights_text.as_ptr(), &mut owner_rights) == 0 {
            return Err(last_windows_error());
        }
        let _owner_rights = LocalAllocation(owner_rights);
        Ok(EqualSid(ace_sid, owner_rights) != 0)
    }
}

/// The object-type constant for files (`SE_FILE_OBJECT`).
pub const FILE_OBJECT: Dword = SE_FILE_OBJECT;
