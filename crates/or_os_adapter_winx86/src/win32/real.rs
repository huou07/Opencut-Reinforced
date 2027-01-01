//! `x86_64-pc-windows-msvc` implementation of the Win32 primitives.

use or_platform::{PrivateFileMode, windows_acl};
use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_SUCCESS, HANDLE,
    INVALID_HANDLE_VALUE, LocalFree, STILL_ACTIVE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH, IP_ADAPTER_UNICAST_ADDRESS_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1, SetNamedSecurityInfoW,
    SetSecurityInfo,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, PROTECTED_DACL_SECURITY_INFORMATION,
    SECURITY_DESCRIPTOR_CONTROL,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_READ_ATTRIBUTES,
    GetDiskFreeSpaceExW, OPEN_EXISTING, READ_CONTROL,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::ProcessStatus::{K32EnumProcessModules, K32GetModuleFileNameExW};
use windows_sys::Win32::System::SystemInformation::{
    GROUP_AFFINITY, GetLogicalProcessorInformationEx, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    RelationAll, RelationProcessorCore, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, TerminateProcess,
};

fn last_error() -> io::Error {
    // SAFETY: GetLastError reads the calling thread's slot, no arguments.
    io::Error::from_raw_os_error(unsafe { windows_sys::Win32::Foundation::GetLastError() } as i32)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

pub(super) fn create_private_dir(path: &Path) -> io::Result<()> {
    windows_acl::create_private_directory(path)
}

pub(super) fn open_private_file(path: &Path, mode: PrivateFileMode) -> io::Result<File> {
    match mode {
        PrivateFileMode::CreateNew => windows_acl::create_private_file(path),
        PrivateFileMode::Truncate => {
            // An existing private file truncated in place: create-or-open with
            // the owner-only DACL, then truncate. `or_platform::PrivateFileMode`
            // is what `open_private_file` asks for; the caller owns this path.
            let security = windows_acl::OwnedSecurityAttributes::new(windows_acl::OWNER_ONLY_DACL)?;
            let path_wide = wide(path);
            // SAFETY: path is NUL-terminated UTF-16 and `security` outlives the
            // call; CREATE_ALWAYS truncating is intended for the Truncate mode.
            let handle = unsafe {
                CreateFileW(
                    path_wide.as_ptr(),
                    FILE_GENERIC_WRITE,
                    0,
                    security.as_ptr().cast(),
                    windows_sys::Win32::Storage::FileSystem::CREATE_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL,
                    null_mut(),
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                return Err(last_error());
            }
            // SAFETY: handle is valid and uniquely owned here.
            Ok(unsafe { File::from_raw_handle(handle.cast()) })
        }
    }
}

pub(super) fn restrict_private_file(path: &Path) -> io::Result<()> {
    // Convert the SDDL to a security descriptor, pull out its DACL and apply it
    // to the existing file/directory with protection (no inherited ACEs).
    let sddl: Vec<u16> = windows_acl::OWNER_ONLY_DACL
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor: *mut c_void = null_mut();
    // SAFETY: sddl is NUL-terminated UTF-16; descriptor is an out-parameter
    // locally owned and freed by LocalFree in this function's guard.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(last_error());
    }
    struct Owned(*mut c_void);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: allocated by LocalAlloc via the conversion above.
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }
    let _owned = Owned(descriptor);
    let mut present: i32 = 0;
    let mut defaulted: i32 = 0;
    let mut dacl: *mut windows_sys::Win32::Security::ACL = null_mut();
    // SAFETY: descriptor is a live security descriptor returned above; out
    // parameters are locals.
    if unsafe { GetSecurityDescriptorDacl(descriptor, &mut present, &mut dacl, &mut defaulted) }
        == 0
        || present == 0
        || dacl.is_null()
    {
        return Err(last_error());
    }
    let wide_path = wide(path);
    // SAFETY: path is NUL-terminated UTF-16, dacl points into the live
    // descriptor guarded by `_owned`; no owner/group change.
    let result = unsafe {
        SetNamedSecurityInfoW(
            wide_path.as_ptr(),
            windows_sys::Win32::Security::Authorization::SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            dacl,
            null(),
        )
    };
    if result != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(result as i32));
    }
    Ok(())
}

pub(super) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    // Shared with `or_platform::windows_acl` so the portable fallback and this
    // adapter use the same MoveFileExW + busy-retry rule.
    windows_acl::replace_file(source, destination)
}

pub(super) fn process_is_alive(pid: u32) -> bool {
    // SAFETY: OpenProcess with a pid; the handle is checked and closed once.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return false;
    }
    let mut code: u32 = 0;
    // SAFETY: handle is valid; out-parameter local.
    let ok = unsafe { GetExitCodeProcess(handle, &mut code) } != 0;
    // SAFETY: handle was opened here and closed exactly once.
    unsafe {
        CloseHandle(handle);
    }
    ok && code == STILL_ACTIVE as u32
}

pub(super) fn terminate_process(pid: u32) -> io::Result<()> {
    // SAFETY: OpenProcess with PROCESS_TERMINATE; handle closed once.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if handle.is_null() {
        return Err(last_error());
    }
    // SAFETY: handle has PROCESS_TERMINATE; TerminateProcess(handle, code).
    let ok = unsafe { TerminateProcess(handle, 1) };
    // SAFETY: closed exactly once.
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

/// Every process id whose parent is `parent`, from a Toolhelp snapshot.
fn child_pids(parent: u32) -> Vec<u32> {
    let mut children = Vec::new();
    // SAFETY: snapshot handle checked against INVALID_HANDLE_VALUE and closed.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return children;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: entry is sized and the snapshot is live.
    if unsafe { Process32FirstW(snapshot, &mut entry) } != 0 {
        loop {
            if entry.th32ParentProcessID == parent && entry.th32ProcessID != parent {
                children.push(entry.th32ProcessID);
            }
            // SAFETY: same entry/snapshot contract.
            if unsafe { Process32NextW(snapshot, &mut entry) } == 0 {
                break;
            }
        }
    }
    // SAFETY: snapshot opened here, closed once.
    unsafe {
        CloseHandle(snapshot);
    }
    children
}

fn child_tree(pid: u32) -> Vec<u32> {
    let mut collected = Vec::new();
    let mut stack = child_pids(pid);
    while let Some(child) = stack.pop() {
        if collected.contains(&child) {
            continue;
        }
        collected.push(child);
        stack.extend(child_pids(child));
    }
    collected
}

/// Terminate a child's descendants (post-order: deepest first).
pub(super) fn terminate_child_processes(pid: u32) -> Result<(), String> {
    let mut errors = Vec::new();
    for child in child_tree(pid) {
        if let Err(error) = terminate_process(child) {
            // A child that already exited is not a failure.
            if error.raw_os_error() != Some(5) {
                errors.push(format!("{child}: {error}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Jobs retained for children spawned through `spawn_child_in_job` (pid →
/// job handle). A job handle's close is what kills the remaining processes
/// (`KILL_ON_JOB_CLOSE`), so the handle must live until the child is gone or
/// the app exits.
struct JobTable {
    jobs: Mutex<HashMap<u32, isize>>,
}

fn job_table() -> &'static JobTable {
    static TABLE: OnceLock<JobTable> = OnceLock::new();
    TABLE.get_or_init(|| JobTable {
        jobs: Mutex::new(HashMap::new()),
    })
}

pub(super) fn kill_process_tree(pid: u32) -> Result<(), String> {
    // First try the Job Object, which covers grandchildren the snapshot can miss.
    let job = job_table()
        .jobs
        .lock()
        .ok()
        .and_then(|mut jobs| jobs.remove(&pid));
    if let Some(raw) = job {
        let handle = raw as HANDLE;
        // SAFETY: handle is a live job created by spawn_child_in_job.
        unsafe {
            TerminateJobObject(handle, 1);
            CloseHandle(handle);
        }
    }
    let _ = terminate_process(pid);
    terminate_child_processes(pid)
}

fn apply_creation_flags_inner(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW (0x08000000) keeps a console program (cmd.exe, node.exe,
    // powershell.exe, a harness shim) from opening a visible console window;
    // CREATE_NEW_PROCESS_GROUP (0x00000200) isolates it from the launcher's
    // console so a stray CTRL_C_EVENT cannot reach it. NOT DETACHED_PROCESS: a
    // detached child loses its inherited standard handles, so a redirected
    // log would stay empty.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

pub(super) fn apply_creation_flags(command: &mut std::process::Command) {
    apply_creation_flags_inner(command);
}

fn create_kill_on_close_job() -> io::Result<HANDLE> {
    // SAFETY: null security attributes and name; the returned handle is
    // checked and owned by the caller.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err(last_error());
    }
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: info is sized, job is live; result checked and handle closed on
    // failure.
    let ok = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if ok == 0 {
        let error = last_error();
        // SAFETY: job created above and closed exactly once on this failure path.
        unsafe {
            CloseHandle(job);
        }
        return Err(error);
    }
    Ok(job)
}

/// Spawns `command` with the creation flags above and puts it into a fresh
/// kill-on-close Job Object. The job handle is stored by pid; closing it (on
/// `kill_process_tree`, child exit, or process exit) ends the child and all
/// its descendants.
pub(super) fn spawn_child_in_job(
    command: &mut std::process::Command,
) -> io::Result<std::process::Child> {
    apply_creation_flags_inner(command);
    let child = command.spawn()?;
    let pid = child.id();
    if let Ok(job) = create_kill_on_close_job() {
        // SAFETY: child.as_raw_handle() is a live process handle; job is a live
        // job handle. AssignProcessToJobObject fails cleanly if the child has
        // already exited, in which case the job handle is closed immediately.
        let assigned = unsafe { AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE) };
        if assigned == 0 {
            // SAFETY: job created above; closed once.
            unsafe {
                CloseHandle(job);
            }
        } else if let Ok(mut jobs) = job_table().jobs.lock() {
            if let Some(previous) = jobs.insert(pid, job as isize) {
                // SAFETY: previous value is an old job for a recycled pid; close
                // it (its KILL_ON_JOB_CLOSE ends any stragglers).
                unsafe {
                    CloseHandle(previous as HANDLE);
                }
            }
        }
    }
    Ok(child)
}

/// Spawn without a job (the self-updater installer child). Still
/// `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` so the Setup window is the
/// only visible surface and it is not tied to our job.
pub(super) fn spawn_detached(
    command: &mut std::process::Command,
) -> io::Result<std::process::Child> {
    apply_creation_flags_inner(command);
    command.spawn()
}

pub(super) fn loaded_library_path(needle: &str) -> Option<String> {
    let lower_needle = needle.to_ascii_lowercase();
    // SAFETY: GetCurrentProcess is a pseudo-handle, no close required.
    let process = unsafe { GetCurrentProcess() };
    let mut modules = [null_mut::<c_void>(); 1024];
    let mut needed: u32 = 0;
    // SAFETY: modules buffer and needed out-parameter are locally owned;
    // process is the current process pseudo-handle.
    if unsafe {
        K32EnumProcessModules(
            process,
            modules.as_mut_ptr().cast(),
            (modules.len() * std::mem::size_of::<*mut c_void>()) as u32,
            &mut needed,
        )
    } == 0
    {
        return None;
    }
    let count = (needed as usize / std::mem::size_of::<*mut c_void>()).min(modules.len());
    let mut buffer = [0u16; 1024];
    for module in modules.iter().take(count) {
        if module.is_null() {
            continue;
        }
        // SAFETY: module is a live module handle of the current process;
        // buffer is a local UTF-16 buffer.
        let len = unsafe {
            K32GetModuleFileNameExW(process, *module, buffer.as_mut_ptr(), buffer.len() as u32)
        };
        if len == 0 {
            continue;
        }
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        if path.to_ascii_lowercase().contains(&lower_needle) {
            return Some(path);
        }
    }
    None
}

pub(super) fn available_space(path: &Path) -> Option<u64> {
    disk_usage(path).map(|(_total, free)| free)
}

/// Total and free bytes of the volume holding `path` (`GetDiskFreeSpaceExW`).
pub(super) fn disk_usage(path: &Path) -> Option<(u64, u64)> {
    let path_wide = wide(path);
    let mut free_available: u64 = 0;
    let mut total: u64 = 0;
    let mut free_total: u64 = 0;
    // SAFETY: path_wide is NUL-terminated UTF-16; out parameters are locals.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path_wide.as_ptr(),
            &mut free_available,
            &mut total,
            &mut free_total,
        )
    };
    if ok == 0 {
        None
    } else {
        Some((total, free_available))
    }
}

/// The IPv4 addresses of named VPN adapters (`vpn_ipv4_addresses_in` over the
/// live adapter list).
pub(crate) fn vpn_addresses() -> Vec<std::net::Ipv4Addr> {
    vpn_ipv4_addresses_in(&adapters())
        .into_iter()
        .filter_map(|ip| match ip {
            std::net::IpAddr::V4(v4) => Some(v4),
            std::net::IpAddr::V6(_) => None,
        })
        .collect()
}

/// Whether this adapter can report the system memory size and CPU topology
/// without WMI (pure Win32 calls, no COM).
pub(crate) fn memory_bytes() -> u64 {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: status is sized; call fills it.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        0
    } else {
        status.ullTotalPhys
    }
}

/// Physical/logical cores from `GetLogicalProcessorInformationEx`.
///
/// Windows does not expose a performance/efficiency distinction through this
/// API; both counts are the real hardware facts and P/E stays `None` (the
/// planner derives thread budgets from the totals, never from a hardcoded split).
pub(crate) fn core_counts() -> (Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
    let mut length: u32 = 0;
    // SAFETY: first call with a null buffer asks for the required size.
    unsafe {
        GetLogicalProcessorInformationEx(RelationAll, null_mut(), &mut length);
    }
    if length == 0 {
        return (None, None, None, None);
    }
    let mut buffer = vec![0u8; length as usize];
    // SAFETY: buffer is exactly the size the first call asked for.
    if unsafe {
        GetLogicalProcessorInformationEx(
            RelationAll,
            buffer
                .as_mut_ptr()
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(),
            &mut length,
        )
    } == 0
    {
        return (None, None, None, None);
    }
    // EfficiencyClass: 0 = highest performance class, higher = more efficient.
    let mut classes: Vec<(u8, u32, u32)> = Vec::new(); // (class, physical, logical)
    let mut offset = 0usize;
    while offset + std::mem::size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>() <= length as usize
    {
        // SAFETY: offset is checked against the buffer length.
        let record = unsafe {
            &*(buffer.as_ptr().add(offset) as *const SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)
        };
        if record.Relationship == RelationProcessorCore as i32 {
            // SAFETY: union read is valid for RelationProcessorCore.
            let processor = unsafe { record.Anonymous.Processor };
            let mut logical = 0u32;
            let group_count = (processor.GroupCount as usize).min(1);
            for index in 0..group_count {
                // SAFETY: `GroupMask` is a fixed size-1 array in the public
                // struct, but the Windows API returns GroupCount entries
                // immediately after it; reading only index 0 is always inside.
                let affinity = unsafe {
                    *std::ptr::addr_of!(processor.GroupMask)
                        .cast::<GROUP_AFFINITY>()
                        .add(index)
                };
                logical += affinity.Mask.count_ones();
            }
            if let Some(entry) = classes
                .iter_mut()
                .find(|entry| entry.0 == processor.EfficiencyClass)
            {
                entry.1 += 1;
                entry.2 += logical.max(1);
            } else {
                classes.push((processor.EfficiencyClass, 1, logical.max(1)));
            }
        }
        if record.Size == 0 {
            break;
        }
        offset += record.Size as usize;
    }
    let physical: u32 = classes.iter().map(|entry| entry.1).sum();
    let logical: u32 = classes.iter().map(|entry| entry.2).sum();
    let (p_cores, e_cores) = if classes.len() >= 2 {
        classes.sort_by_key(|entry| entry.0);
        (
            Some(classes[0].1),
            Some(classes.iter().skip(1).map(|entry| entry.1).sum()),
        )
    } else {
        (None, None)
    };
    (
        (physical > 0).then_some(physical),
        (logical > 0).then_some(logical),
        p_cores,
        e_cores,
    )
}

/// The Windows build number (`RtlGetVersion`, which reports the true version
/// without the manifest-dependent compatibility shims).
pub(crate) fn os_version() -> (String, u32) {
    #[repr(C)]
    struct RtlOsVersionInfo {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
    }
    // SAFETY: ntdll is loaded into every process; the version call needs no
    // arguments beyond the struct pointer and only writes into the local.
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(version: *mut RtlOsVersionInfo) -> i32;
    }
    let mut info = RtlOsVersionInfo {
        dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfo>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0; 128],
    };
    // SAFETY: info is sized and local; returns NTSTATUS, struct filled on success.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status != 0 {
        return (String::new(), 0);
    }
    (
        format!(
            "{}.{}.{}",
            info.dw_major_version, info.dw_minor_version, info.dw_build_number
        ),
        info.dw_build_number,
    )
}

/// The IPv4 unicast addresses of adapters that look like a user VPN.
///
/// The rule mirrors the shared `vpn_ipv4_addresses` contract: only addresses of
/// a **named VPN interface on this host**, and only when the adapter is Up and
/// carries a unicast IPv4 address that is not loopback, APIPA/link-local,
/// multicast or broadcast. Unlike macOS, Windows has no universally acceptable
/// tunnel name: `IF_TYPE_TUNNEL`/`IF_TYPE_PPP` include WAN Miniport pseudo
/// adapters (Teredo, 6to4, IP-HTTPS), Hyper-V/WSL `vEthernet`, VMware and
/// VirtualBox host-only cards, so the adapter name/description must be a known
/// VPN family. Never a hardcoded machine name, card name or IP range.
pub(crate) fn vpn_ipv4_addresses_in(
    adapters: &[crate::probe::AdapterAddress],
) -> Vec<std::net::IpAddr> {
    crate::probe::vpn_ipv4_addresses_in(adapters)
}

/// Reads the adapters through `GetAdaptersAddresses(AF_INET)`.
pub(crate) fn adapters() -> Vec<crate::probe::AdapterAddress> {
    // Two attempts: the list can grow between the size query and the fill.
    for _ in 0..2 {
        let mut size: u32 = 16 * 1024;
        let mut buffer = vec![0u8; size as usize];
        // SAFETY: buffer is a live allocation; the call writes up to size bytes.
        let result = unsafe {
            GetAdaptersAddresses(
                AF_INET as u32,
                0,
                null_mut(),
                buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        const ERROR_BUFFER_OVERFLOW: u32 = 111;
        if result == ERROR_BUFFER_OVERFLOW {
            buffer = vec![0u8; size as usize];
            continue;
        }
        if result != 0 {
            return Vec::new();
        }
        let mut adapters = Vec::new();
        let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        // SAFETY: GetAdaptersAddresses filled a linked list inside `buffer`
        // (or returned an error handled above); each `Next` is read while the
        // buffer is alive.
        unsafe {
            while !current.is_null() {
                let info = &*current;
                let mut ipv4 = Vec::new();
                let mut unicast = info.FirstUnicastAddress;
                while !unicast.is_null() {
                    let address = &*unicast;
                    let sockaddr = address.Address.lpSockaddr;
                    if !sockaddr.is_null() && sockaddr.read().sa_family == AF_INET as u16 {
                        let v4 = &*(sockaddr as *const SOCKADDR_IN);
                        let octets = v4.sin_addr.S_un.S_un_b;
                        ipv4.push(std::net::Ipv4Addr::new(
                            octets.s_b1,
                            octets.s_b2,
                            octets.s_b3,
                            octets.s_b4,
                        ));
                    }
                    unicast = address.Next;
                }
                adapters.push(crate::probe::AdapterAddress {
                    friendly_name: wide_to_string(info.FriendlyName),
                    description: wide_to_string(info.Description),
                    up: info.OperStatus == IfOperStatusUp,
                    ipv4,
                });
                current = info.Next;
            }
        }
        return adapters;
    }
    Vec::new()
}

fn wide_to_string(pointer: windows_sys::core::PWSTR) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: string is NUL-terminated UTF-16 from the GetAdaptersAddresses
    // buffer, which is alive for this call.
    unsafe {
        let mut length = 0usize;
        while *pointer.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length))
    }
}

// Silence unused imports for constants kept for documentation/parity tests.
#[allow(dead_code)]
const _: (u32, u32, u32) = (
    AF_UNSPEC as u32,
    OPEN_EXISTING,
    READ_CONTROL | FILE_READ_ATTRIBUTES,
);

// ── DirectML readiness probe ───────────────────────────────────────────────
//
// The Windows prebuilt of `ort` links `DirectML.dll` statically into the
// onnxruntime archive, so importing the DLL is link-time only — calling
// `OrtSessionOptionsAppendExecutionProvider_DML` is what actually opens a
// Direct3D 12 device. A machine without a D3D12-capable display adapter, or
// with a driver that predates Windows 10 22H2's DirectML, must not crash the
// app: the probe below answers "no" before a session is ever created, and the
// shared builder still guards session creation and inference with a CPU
// fallback. The probe never creates a DML device itself — it checks the two
// facts that must both hold: the system `DirectML.dll` loads, and DXGI reports
// at least one hardware adapter that is not software nor the WARP renderer.

/// `HRESULT CreateDXGIFactory1(REFIID riid, void **ppFactory)` (dxgi.dll).
type DxgiCreateFactory1 =
    unsafe extern "system" fn(*const windows_sys::core::GUID, *mut *mut c_void) -> i32;

/// `IDXGIFactory1` IID (dxgi.h). Vtable order: IUnknown { QI, AddRef, Release }
/// then IDXGIObject { SetPrivateData, SetPrivateDataInterface, GetPrivateData,
/// GetParent } then IDXGIFactory { EnumAdapters, MakeWindowAssociation,
/// GetWindowAssociation, CreateSwapChain, CreateSoftwareAdapter } then
/// IDXGIFactory1 { EnumAdapters1 at slot 12, IsCurrent at 13 }.
const IID_IDXGIFACTORY1: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0x770a_ae78,
    data2: 0xf26f,
    data3: 0x4dba,
    data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
};
/// `IDXGIAdapter1` IID. Vtable slot 10 on IDXGIAdapter1 is GetDesc1
/// (IUnknown 0-2, IDXGIObject 3-6, IDXGIAdapter 7 EnumOutputs / 8 GetDesc /
/// 9 CheckInterfaceSupport, IDXGIAdapter1 10 GetDesc1).
const IID_IDXGIADAPTER1: windows_sys::core::GUID = windows_sys::core::GUID {
    data1: 0x2903_8f61,
    data2: 0x3839,
    data3: 0x4626,
    data4: [0x91, 0xfd, 0x08, 0x68, 0x79, 0x01, 0x1a, 0x05],
};
const DXGI_ERROR_NOT_FOUND: i32 = 0x887A_0002u32 as i32;
const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 1;

#[repr(C)]
struct DxgiAdapterDesc1 {
    description: [u16; 128],
    vendor_id: u32,
    device_id: u32,
    sub_sys_id: u32,
    revision: u32,
    dedicated_video_memory: usize,
    dedicated_system_memory: usize,
    shared_system_memory: usize,
    adapter_luid: [u32; 2],
    flags: u32,
}

/// The system `DirectML.dll` in `%SystemRoot%\System32` loads in this process.
///
/// The path is derived from `GetSystemDirectoryW`, never hardcoded to a drive
/// letter: a machine whose Windows is installed elsewhere still finds its own
/// system DLL. `LoadLibraryExW` with `LOAD_LIBRARY_SEARCH_SYSTEM32` keeps the
/// lookup inside System32 when a stray DLL sits beside the app.
pub(super) fn directml_system_dll_present() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 512];
    // SAFETY: buffer is a local UTF-16 array; GetSystemDirectoryW writes at
    // most its length and returns the required character count.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 || len as usize >= buffer.len() {
        return false;
    }
    let mut path: Vec<u16> = buffer[..len as usize].to_vec();
    for unit in "\\DirectML.dll".encode_utf16() {
        path.push(unit);
    }
    path.push(0);
    // SAFETY: path is NUL-terminated UTF-16; the module handle is released
    // immediately, the probe is only a loadability check.
    let handle = unsafe { LoadLibraryExW(path.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: handle came from LoadLibraryExW and is not null.
    unsafe { windows_sys::Win32::Foundation::FreeLibrary(handle) };
    true
}

/// Reads a vtable slot as a function pointer.
///
/// # Safety
/// `this` must be a live COM interface pointer and the slot must hold the
/// documented function for that interface and slot index.
unsafe fn vtable_slot<F: Copy>(this: *mut c_void, slot: usize) -> F {
    // SAFETY: a COM interface pointer points at a vtable pointer; the slot is
    // an in-bounds function pointer of the documented interface layout.
    let vtable = unsafe { *(this as *const *const *const c_void) };
    let entry: *const F = unsafe { vtable.add(slot) as *const F };
    unsafe { *entry }
}

/// Calls `Release` (IUnknown slot 2) on a COM pointer.
///
/// # Safety
/// `this` must be null or a live COM interface pointer.
unsafe fn release(this: *mut c_void) {
    if this.is_null() {
        return;
    }
    // SAFETY: slot 2 is IUnknown::Release on every COM interface.
    let release: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { vtable_slot(this, 2) };
    unsafe { release(this) };
}

/// Whether DXGI (`CreateDXGIFactory1`) reports at least one non-software,
/// D3D12-capable hardware adapter.
///
/// The factory and adapter COM pointers are walked through their own vtables
/// so only `dxgi.dll` and the standard COM ABI are needed. A software adapter
/// (the Basic Render Driver / WARP) is not a D3D12 compute target worth
/// DirectML and is excluded.
pub(super) fn dxgi_has_hardware_adapter() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::core::HRESULT;

    let dxgi = wide(Path::new("dxgi.dll"));
    // SAFETY: dxgi is NUL-terminated UTF-16.
    let module = unsafe { LoadLibraryW(dxgi.as_ptr()) };
    if module.is_null() {
        return false;
    }
    struct ModuleGuard(*mut c_void);
    impl Drop for ModuleGuard {
        fn drop(&mut self) {
            // SAFETY: the handle came from LoadLibraryW and is not null.
            unsafe { windows_sys::Win32::Foundation::FreeLibrary(self.0) };
        }
    }
    let _guard = ModuleGuard(module);
    // SAFETY: symbol name is NUL-terminated; the module handle is valid.
    let Some(create) = (unsafe { GetProcAddress(module, c"CreateDXGIFactory1".as_ptr().cast()) })
    else {
        return false;
    };
    let create: *const c_void = create as *const c_void;
    // SAFETY: the address came from GetProcAddress for CreateDXGIFactory1; the
    // signature and IID are DXGI 1.1's own.
    let create: DxgiCreateFactory1 = unsafe { std::mem::transmute(create) };
    let mut factory: *mut c_void = null_mut();
    // SAFETY: factory points at a local out-parameter filled by DXGI.
    let hr = unsafe { create(&IID_IDXGIFACTORY1, &mut factory) };
    if hr < 0 || factory.is_null() {
        return false;
    }
    let mut found = false;
    let mut index: u32 = 0;
    while index <= 64 {
        let mut adapter: *mut c_void = null_mut();
        // SAFETY: factory is a live IDXGIFactory1 pointer; slot 12 is
        // EnumAdapters1.
        let enum_adapters: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            unsafe { vtable_slot(factory, 12) };
        // SAFETY: EnumAdapters1 takes a u32 index and an out adapter pointer.
        let hr = unsafe { enum_adapters(factory, index, &mut adapter) };
        if hr == DXGI_ERROR_NOT_FOUND || hr < 0 || adapter.is_null() {
            break;
        }
        let mut adapter1: *mut c_void = null_mut();
        // SAFETY: adapter is a live COM pointer; slot 0 is QueryInterface.
        let query: unsafe extern "system" fn(
            *mut c_void,
            *const windows_sys::core::GUID,
            *mut *mut c_void,
        ) -> HRESULT = unsafe { vtable_slot(adapter, 0) };
        let hr_qi = unsafe { query(adapter, &IID_IDXGIADAPTER1, &mut adapter1) };
        if hr_qi >= 0 && !adapter1.is_null() {
            let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
            // SAFETY: adapter1 is a live IDXGIAdapter1 pointer; slot 10 is
            // GetDesc1 and desc is a local struct of the documented layout.
            let get_desc: unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32 =
                unsafe { vtable_slot(adapter1, 10) };
            let hr_desc = unsafe { get_desc(adapter1, &mut desc) };
            if hr_desc >= 0 && (desc.flags & DXGI_ADAPTER_FLAG_SOFTWARE) == 0 {
                found = true;
            }
            // SAFETY: adapter1 is a live COM pointer.
            unsafe { release(adapter1) };
        }
        // SAFETY: adapter is a live COM pointer.
        unsafe { release(adapter) };
        if found {
            break;
        }
        index = index.saturating_add(1);
    }
    // SAFETY: factory is a live COM pointer.
    unsafe { release(factory) };
    found
}

/// Both DirectML prerequisites for this process: the system DLL loads and a
/// D3D12 hardware adapter is enumerated. Called once by the adapter's
/// `onnx_execution_provider()`; every inference still falls back to CPU if
/// this is somehow wrong on a machine's state.
pub(crate) fn directml_ready() -> bool {
    directml_system_dll_present() && dxgi_has_hardware_adapter()
}

/// Appends a shell command line to a `Command` verbatim (Windows `cmd.exe /c`
/// needs the quotes unescaped; std's argument quoting turns `"` into `\"`).
pub(crate) fn append_raw_shell_command_line(
    command: &mut std::process::Command,
    command_line: &str,
) {
    use std::os::windows::process::CommandExt;
    command.raw_arg(command_line);
}
