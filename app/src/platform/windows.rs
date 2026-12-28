//! The adapter for Windows.

pub use super::signed::Browser;

use std::{
    ffi::{OsStr, OsString, c_void},
    fs, io, mem,
    net::{Ipv4Addr, SocketAddrV4},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    pin::Pin,
    ptr::{addr_of, null, null_mut},
    slice,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    time::sleep,
};
use windows_sys::{
    Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation},
    Win32::{
        Foundation::{
            ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER, ERROR_PIPE_BUSY, FILETIME, GENERIC_ALL,
            GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
        },
        NetworkManagement::IpHelper::{
            GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS,
        },
        Networking::WinSock::{self, AF_INET},
        Security::{
            ACCESS_ALLOWED_ACE, ACL,
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_KERNEL_OBJECT, SetNamedSecurityInfoW,
            },
            Cryptography::{
                AUTHTYPE_SERVER, CERT_CHAIN_CONTEXT, CERT_CHAIN_ENGINE_CONFIG, CERT_CHAIN_PARA,
                CERT_CHAIN_POLICY_PARA, CERT_CHAIN_POLICY_SSL, CERT_CHAIN_POLICY_STATUS, CERT_CONTEXT,
                CERT_NAME_ATTR_TYPE, CERT_STORE_ADD_ALWAYS, CERT_STORE_PROV_MEMORY,
                CERT_TRUST_IS_PARTIAL_CHAIN, CERT_TRUST_IS_UNTRUSTED_ROOT, CERT_USAGE_MATCH, CTL_USAGE,
                CertAddEncodedCertificateToStore, CertCloseStore, CertCreateCertificateChainEngine,
                CertFreeCertificateChain, CertFreeCertificateChainEngine, CertFreeCertificateContext,
                CertGetCertificateChain, CertGetNameStringW, CertOpenStore, CertVerifyCertificateChainPolicy,
                HCERTCHAINENGINE, HCERTSTORE, HTTPSPolicyCallbackData, USAGE_MATCH_TYPE_AND,
                X509_ASN_ENCODING, szOID_ORGANIZATION_NAME, szOID_PKIX_KP_SERVER_AUTH,
            },
            DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorDacl, GetTokenInformation,
            INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
            PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
            WinTrust::{
                WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
                WTD_CHOICE_FILE, WTD_DISABLE_MD2_MD4, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE,
                WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
                WTHelperProvDataFromStateData, WinVerifyTrust,
            },
        },
        Storage::FileSystem::{
            CREATE_NEW, CreateFileW, DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_NORMAL,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE, FILE_VER_GET_NEUTRAL, FILE_WRITE_ATTRIBUTES, FILE_WRITE_EA,
            GetFileVersionInfoExW, GetFileVersionInfoSizeExW, GetFinalPathNameByHandleW, READ_CONTROL,
            VOLUME_NAME_NT, VerQueryValueW, WRITE_DAC, WRITE_OWNER,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
            SystemInformation::GetSystemDirectoryW,
            SystemServices::{
                ACCESS_ALLOWED_ACE_TYPE, ACCESS_ALLOWED_CALLBACK_ACE_TYPE, ACCESS_DENIED_ACE_TYPE,
                ACCESS_DENIED_CALLBACK_ACE_TYPE,
            },
            Threading::{
                GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
                PROCESS_BASIC_INFORMATION, PROCESS_NAME_FORMAT, PROCESS_NAME_NATIVE, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
                TerminateProcess,
            },
        },
    },
    core::BOOL,
};

pub const AI_CANONNAME: i32 = WinSock::AI_CANONNAME as i32;

pub type Pid = u32;

/// Where a program keeps its files for this user. Not the folder that follows the user to
/// other machines: the root key is for this one.
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
}

/// Frees something of Windows' own when it goes out of use.
struct Defer<F: FnMut()>(F);

impl<F: FnMut()> Drop for Defer<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Text as Windows takes it, with a zero at the end.
fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

fn check(succeeded: BOOL) -> io::Result<()> {
    if succeeded == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

/// Takes charge of a handle that a call has just given.
fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: it is valid, and nothing else will close it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

// Processes.

fn open(pid: Pid, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
    // SAFETY: only numbers go in.
    owned(unsafe { OpenProcess(access, 0, pid) })
}

/// Every process, and the one that started it.
fn processes() -> io::Result<Vec<(Pid, Pid)>> {
    // SAFETY: the entry says how large it is, and the snapshot outlives the calls.
    unsafe {
        let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0))?;
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while more != 0 {
            found.push((entry.th32ProcessID, entry.th32ParentProcessID));
            more = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        Ok(found)
    }
}

/// When the process started, in Windows' own units.
fn started(pid: Pid) -> Option<u64> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: each is somewhere to write one time.
    check(unsafe { GetProcessTimes(process.as_raw_handle(), &mut start, &mut end, &mut kernel, &mut user) })
        .ok()?;
    Some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

/// Windows remembers only the number of the process that started another, and gives the
/// number to a new process once that one has ended. A parent is older than its child.
fn is_older(parent: Pid, child: Pid) -> bool {
    started(parent).zip(started(child)).is_some_and(|(parent, child)| parent <= child)
}

pub fn parent(pid: Pid) -> Option<Pid> {
    let parent = starter(pid).or_else(|| {
        let (_, parent) = processes().ok()?.into_iter().find(|(process, _)| *process == pid)?;
        Some(parent)
    })?;
    is_older(parent, pid).then_some(parent)
}

/// The number of the process that started this one. Microsoft describes this call but does not
/// promise to keep it. The one it does promise lists every process, which takes milliseconds.
fn starter(pid: Pid) -> Option<Pid> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    // SAFETY: numbers and a pointer that is not followed, for which zero is fine.
    let mut info: PROCESS_BASIC_INFORMATION = unsafe { mem::zeroed() };
    // SAFETY: the length given is that of `info`.
    let status = unsafe {
        NtQueryInformationProcess(
            process.as_raw_handle(),
            ProcessBasicInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            null_mut(),
        )
    };
    (status == 0).then_some(info.InheritedFromUniqueProcessId as Pid)
}

/// Keeps a process's number from going to another process until this is dropped.
pub struct Held(#[allow(dead_code)] OwnedHandle);

pub fn hold(pid: Pid) -> Option<Held> {
    open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok().map(Held)
}

/// What a process that was ended by `kill` leaves behind, to tell that from any other end.
pub const KILLED: u32 = 0xAD150;

/// Ends a process at once. A frozen one cannot act on a polite request.
pub fn kill(pid: Pid) {
    if let Ok(process) = open(pid, PROCESS_TERMINATE) {
        // SAFETY: the handle is open; touches no memory.
        unsafe { TerminateProcess(process.as_raw_handle(), KILLED) };
    }
}

/// The program that the process runs.
fn program(pid: Pid, format: PROCESS_NAME_FORMAT) -> Option<PathBuf> {
    let process = open(pid, PROCESS_QUERY_LIMITED_INFORMATION).ok()?;
    let mut path = vec![0; 32_768]; // As long as a path can be.
    let mut length = path.len() as u32;
    // SAFETY: `length` says how much room there is in `path`.
    check(unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), format, path.as_mut_ptr(), &mut length)
    })
    .ok()?;
    Some(OsString::from_wide(&path[..length as usize]).into())
}

/// Whether this is `cmd.exe`, which browsers start a messaging host through.
pub fn is_shell(pid: Pid) -> bool {
    let mut folder = [0; 260];
    // SAFETY: the length given is that of `folder`.
    let length = unsafe { GetSystemDirectoryW(folder.as_mut_ptr(), folder.len() as u32) } as usize;
    let Some(folder) = folder.get(..length).filter(|folder| !folder.is_empty()) else {
        return false;
    };
    let shell = PathBuf::from(OsString::from_wide(folder)).join("cmd.exe");
    program(pid, PROCESS_NAME_WIN32).is_some_and(|program| program.as_os_str().eq_ignore_ascii_case(shell))
}

/// Windows cannot check code that is already running, as macOS can, only the file it came from.
/// So that file must be one that only an administrator could have put there or changed since. Then
/// it is still what the process was started from, and its signature says whose that is.
///
/// Chrome that was installed for one user only is therefore refused: any program of that user can
/// change it.
///
/// What this cannot tell: whether another program of the same user has since written into the
/// browser's memory. Windows allows that, and such a program could as well read the browser's
/// passwords. Nor does it ask whether the signing certificate was withdrawn. That would matter for a
/// file signed with a stolen key, which only an administrator could put there.
pub fn is_browser(pid: Pid, browser: &Browser) -> bool {
    image(pid).is_some_and(|image| is_out_of_reach(&image).unwrap_or(false) && is_from(&image, browser))
}

/// A program as it is on the disk now. An update makes it another.
#[derive(PartialEq, Eq, Hash)]
pub struct Program {
    image: PathBuf,
    size: u64,
    written: u64,
}

pub fn program_of(pid: Pid) -> Option<Program> {
    let image = image(pid)?;
    let file = fs::metadata(&image).ok()?;
    Some(Program { image, size: file.file_size(), written: file.last_write_time() })
}

/// Whether other programs of this user cannot change this program.
pub fn is_protected(program: &Path) -> bool {
    by_kernel(program).is_some_and(|program| is_out_of_reach(&program).unwrap_or(false))
}

/// Finds a file as `image` would name it.
fn by_kernel(file: &Path) -> Option<PathBuf> {
    let file = fs::File::open(file).ok()?;
    let mut path = vec![0; 32_768];
    // SAFETY: the length given is that of `path`.
    let length = unsafe {
        GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, VOLUME_NAME_NT)
    };
    Some(from_root(OsString::from_wide(path.get(..length as usize)?)))
}

/// Before the kernel's own names, such as `\Device\HarddiskVolume3\…`. A user can give a drive's
/// letter another meaning for their own programs, but not one of these.
const ROOT: &str = r"\\?\GLOBALROOT";
const DISK: &str = r"\\?\GLOBALROOT\Device\HarddiskVolume";

fn from_root(name: OsString) -> PathBuf {
    let mut path = OsString::from(ROOT);
    path.push(name);
    path.into()
}

/// The program that the process runs, by the kernel's name for it.
fn image(pid: Pid) -> Option<PathBuf> {
    program(pid, PROCESS_NAME_NATIVE).map(|program| from_root(program.into()))
}

/// Whether only administrators can change the program, what is beside it, or which folders lead
/// to it. The path must be one from `image`.
fn is_out_of_reach(program: &Path) -> io::Result<bool> {
    // Other than these, a disk may come from another machine, which says what it likes.
    if !program.to_string_lossy().starts_with(DISK) {
        return Ok(false);
    }
    const CHANGE: u32 = DELETE
        | FILE_DELETE_CHILD
        | WRITE_DAC
        | WRITE_OWNER
        | FILE_WRITE_ATTRIBUTES
        | FILE_WRITE_EA
        | GENERIC_WRITE
        | GENERIC_ALL;
    // The same two as writing to a file and adding to it.
    const ADD: u32 = FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY;
    for (above, place) in program.ancestors().enumerate() {
        // `\\?\GLOBALROOT\Device\HarddiskVolume3` is the disk. Its top folder ends in a `\`.
        let is_top = place.parent().is_some_and(|parent| parent.ends_with("Device"));
        let place = if is_top { place.join("") } else { place.to_owned() };
        let file = fs::OpenOptions::new()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(place)?;
        // The kernel's name for a program never goes by way of a link, so this one was put there since.
        let is_link = file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        // Anyone may add a folder at the top of a disk. That changes none that is there already.
        let rights = if above < 2 { CHANGE | ADD } else { CHANGE };
        if is_link || !only_administrators_have(&file, rights)? {
            return Ok(false);
        }
        if is_top {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether nobody else has any of these rights to the file or folder. Its owner always has them all.
fn only_administrators_have(file: &fs::File, rights: u32) -> io::Result<bool> {
    // Windows itself, the group, Windows' installer, and two that stand for the owner.
    const TRUSTED: [&str; 5] = [
        "S-1-5-18",
        "S-1-5-32-544",
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464",
        "S-1-3-0",
        "S-1-3-4",
    ];
    let (mut owner, mut permissions, mut descriptor) = (null_mut(), null_mut::<ACL>(), null_mut());
    // SAFETY: `owner` and `permissions` point into `descriptor`, which is freed only once they have
    // been read. Windows says how many entries there are, and each is as long as its kind says.
    unsafe {
        let error = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut permissions,
            null_mut(),
            &mut descriptor,
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        let _free = Defer(|| _ = LocalFree(descriptor));
        let is_trusted = |sid| sid_text(sid).map(|sid| TRUSTED.contains(&&*sid));
        // Without a list, everyone may do everything.
        if permissions.is_null() || !is_trusted(owner)? {
            return Ok(false);
        }
        for at in 0..(*permissions).AceCount {
            let mut entry = null_mut();
            check(GetAce(permissions, at.into(), &mut entry))?;
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>().cast_const();
            let (kind, flags) = (u32::from((*entry).Header.AceType), u32::from((*entry).Header.AceFlags));
            // One for what is made inside, or one that only takes away.
            if flags & INHERIT_ONLY_ACE != 0
                || matches!(kind, ACCESS_DENIED_ACE_TYPE | ACCESS_DENIED_CALLBACK_ACE_TYPE)
            {
                continue;
            }
            // One with a condition, as Edge's have, begins the same way. Other kinds are not for files.
            if !matches!(kind, ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE)
                || (*entry).Mask & rights != 0 && !is_trusted(addr_of!((*entry).SidStart).cast_mut().cast())?
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn is_from(program: &Path, browser: &Browser) -> bool {
    let path = wide(program);
    signer(&path).is_some_and(|signer| signer == browser.team)
        && original_name(&path)
            .is_some_and(|name| browser.identifiers.iter().any(|known| known.eq_ignore_ascii_case(&name)))
}

/// The organisation that signed a file, if Windows trusts the signature.
fn signer(path: &[u16]) -> Option<String> {
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: path.as_ptr(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_DISABLE_MD2_MD4,
        ..Default::default()
    };
    let verify = |data: &mut WINTRUST_DATA| {
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // SAFETY: `data` points to `file`, and that to `path`. All outlive the call.
        unsafe { WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut *data).cast()) }
    };
    let is_trusted = verify(&mut data) == 0;
    // SAFETY: what these point to lasts until the state is closed, below.
    let signer = is_trusted.then(|| unsafe {
        let checked = WTHelperProvDataFromStateData(data.hWVTStateData);
        let signer = WTHelperGetProvSignerFromChain(checked, 0, 0, 0).as_ref()?;
        organisation(signer.pasCertChain.as_ref()?.pCert)
    });
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    verify(&mut data);
    signer.flatten()
}

/// # Safety
/// `certificate` must be valid.
unsafe fn organisation(certificate: *const CERT_CONTEXT) -> Option<String> {
    let mut name = [0; 256];
    // SAFETY: the length given is that of `name`.
    let length = unsafe {
        CertGetNameStringW(
            certificate,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME.cast(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    } as usize;
    // The length counts the zero at the end, and is 1 if there is no such name.
    String::from_utf16(&name[..length.saturating_sub(1)]).ok()
}

/// What a program was called when it was built. It is part of what is signed.
fn original_name(path: &[u16]) -> Option<String> {
    // SAFETY: `size` is what Windows asked for, and the results point into `info`.
    unsafe {
        let size = GetFileVersionInfoSizeExW(FILE_VER_GET_NEUTRAL, path.as_ptr(), &mut 0);
        let mut info = vec![0u32; (size as usize).div_ceil(4)];
        check(GetFileVersionInfoExW(FILE_VER_GET_NEUTRAL, path.as_ptr(), 0, size, info.as_mut_ptr().cast()))
            .ok()?;
        let look_up = |name: &str| {
            let (mut value, mut length) = (null_mut(), 0);
            check(VerQueryValueW(info.as_ptr().cast(), wide(name).as_ptr(), &mut value, &mut length)).ok()?;
            (!value.is_null() && length > 0).then_some((value.cast::<u16>().cast_const(), length as usize))
        };
        // A language and a code page, 16 bits each. The length is in bytes here, and in characters below.
        let (translation, _) = look_up(r"\VarFileInfo\Translation").filter(|(_, length)| *length >= 4)?;
        let (language, page) = (*translation, *translation.add(1));
        let (name, length) = look_up(&format!(r"\StringFileInfo\{language:04x}{page:04x}\OriginalFilename"))?;
        let name = slice::from_raw_parts(name, length);
        String::from_utf16(name.split(|unit| *unit == 0).next()?).ok()
    }
}

/// Whether `root` or a direct child of it holds the socket at `from` that is connected to `to`.
/// A program can have Windows start it as any other's child, so a child only counts if it runs the
/// same program. Chrome's network process does.
pub fn family_owns_connection(root: Pid, from: SocketAddrV4, to: SocketAddrV4) -> bool {
    caller_at(from, to).is_some_and(|holder| {
        holder == root
            || parent(holder) == Some(root)
                && image(holder).is_some_and(|image| self::image(root) == Some(image))
    })
}

/// The two ends of a connection: this one, and the other.
fn ends(row: &MIB_TCPROW_OWNER_PID) -> (SocketAddrV4, SocketAddrV4) {
    let address =
        |ip: u32, port: u32| SocketAddrV4::new(Ipv4Addr::from(u32::from_be(ip)), u16::from_be(port as u16));
    (address(row.dwLocalAddr, row.dwLocalPort), address(row.dwRemoteAddr, row.dwRemotePort))
}

/// The process that holds the socket at `from` that is connected to `to`.
pub fn caller_at(from: SocketAddrV4, to: SocketAddrV4) -> Option<Pid> {
    let connections = connections().unwrap_or_default();
    connections.iter().find(|row| ends(row) == (from, to)).map(|row| row.dwOwningPid)
}

/// The processes that are connected to this port on this machine, once for each connection.
pub fn callers_of(port: u16) -> Vec<Pid> {
    let to = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
    let connections = connections().unwrap_or_default();
    // Windows also lists some that have ended, as nobody's.
    connections
        .iter()
        .filter(|row| ends(row).1 == to && row.dwOwningPid != 0)
        .map(|row| row.dwOwningPid)
        .collect()
}

/// Every IPv4 connection on the machine, and who holds it.
fn connections() -> io::Result<Vec<MIB_TCPROW_OWNER_PID>> {
    let mut size = 0;
    let mut table = Vec::<u32>::new();
    loop {
        // SAFETY: `size` says how much room there is in `table`.
        let result = unsafe {
            GetExtendedTcpTable(
                table.as_mut_ptr().cast(),
                &mut size,
                0,
                AF_INET.into(),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        match result {
            0 => break,
            // Room for connections opened between the two calls.
            ERROR_INSUFFICIENT_BUFFER => {
                size += 64 * size_of::<MIB_TCPROW_OWNER_PID>() as u32;
                table.resize((size as usize).div_ceil(4), 0);
            }
            error => return Err(io::Error::from_raw_os_error(error as i32)),
        }
    }
    let Some((count, rows)) = table.split_first() else {
        return Ok(Vec::new());
    };
    // SAFETY: the table is a count, then that many rows. A row is made of `u32`s.
    Ok(unsafe { slice::from_raw_parts(rows.as_ptr().cast(), *count as usize) }.to_vec())
}

// Who may open what.

/// # Safety
/// `sid` must be valid.
unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: Windows gives text that ends in a zero, for us to free.
    unsafe {
        check(ConvertSidToStringSidW(sid, &mut text))?;
        let _free = Defer(|| _ = LocalFree(text.cast()));
        let length = (0..).take_while(|&at| *text.add(at) != 0).count();
        Ok(String::from_utf16_lossy(slice::from_raw_parts(text, length)))
    }
}

/// Who runs this process, as Windows writes it: `S-1-5-21-…`.
fn user() -> io::Result<String> {
    // SAFETY: the length given is that of `user`, which is aligned for what goes in.
    unsafe {
        let mut token = null_mut();
        check(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token))?;
        let token = owned(token)?;
        let mut user = [0u64; 32];
        let size = size_of_val(&user) as u32;
        check(GetTokenInformation(token.as_raw_handle(), TokenUser, user.as_mut_ptr().cast(), size, &mut 0))?;
        sid_text((*user.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// Permissions that let this user in, and nobody else. What is made in a folder that has
/// them gets them too.
struct Private(PSECURITY_DESCRIPTOR);

impl Private {
    fn new() -> io::Result<Self> {
        let user = user()?;
        // Owned by the user. Protected, so that nothing is inherited. Full access for the user.
        let text = wide(format!("O:{user}D:P(A;OICI;FA;;;{user})"));
        let mut descriptor = null_mut();
        // SAFETY: `text` ends in a zero, and there is somewhere for the result.
        check(unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            )
        })?;
        Ok(Self(descriptor))
    }

    /// Valid for as long as `self`.
    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        // SAFETY: Windows allocated it for us, and this is the only place that frees it.
        unsafe { LocalFree(self.0) };
    }
}

pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let private = Private::new()?;
    // SAFETY: the list of permissions is part of `private`, which outlives the calls.
    let error = unsafe {
        let (mut is_there, mut permissions, mut is_default) = (0, null_mut(), 0);
        check(GetSecurityDescriptorDacl(private.0, &mut is_there, &mut permissions, &mut is_default))?;
        SetNamedSecurityInfoW(
            wide(dir).as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            permissions,
            null(),
        )
    };
    if error == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(error as i32)) }
}

/// Fails if there is already something there.
pub fn create_private_file(path: &Path) -> io::Result<fs::File> {
    let private = Private::new()?;
    // SAFETY: the path and permissions outlive the call.
    let file = unsafe {
        CreateFileW(
            wide(path).as_ptr(),
            GENERIC_WRITE,
            // As the standard library does. Without it, an open file cannot be renamed.
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            &private.attributes(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    owned(file).map(fs::File::from)
}

// The control link.

/// The app's end of the control link: a named pipe that only this user can open.
pub struct Listener {
    name: OsString,
    /// Waits for the next caller. There is always one, so the name stays ours.
    next: NamedPipeServer,
}

/// One of the two ends of a link.
pub enum Stream {
    App(NamedPipeServer),
    Host(NamedPipeClient),
}

impl Listener {
    pub async fn accept(&mut self) -> io::Result<Stream> {
        if let Err(error) = self.next.connect().await {
            // The caller has already gone. This makes room for another.
            self.next.disconnect()?;
            return Err(error);
        }
        let next = pipe(&self.name, false)?;
        Ok(Stream::App(mem::replace(&mut self.next, next)))
    }
}

/// Pipes have no folders, so the folder's path is in the name.
fn pipe_name(dir: &Path) -> io::Result<OsString> {
    let dir = std::path::absolute(dir)?;
    // The only character that a name may not have.
    let dir = dir.to_string_lossy().replace('\\', "/");
    Ok(format!(r"\\.\pipe\ad150 {}", dir.trim_end_matches('/')).into())
}

fn pipe(name: &OsStr, is_first: bool) -> io::Result<NamedPipeServer> {
    let private = Private::new()?;
    let mut attributes = private.attributes();
    // SAFETY: the attributes and what they point to outlive the call.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(is_first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
    }
}

/// Fails if another copy of the app is listening.
pub async fn listen(dir: &Path) -> io::Result<Listener> {
    create_private_dir(dir)?;
    let name = pipe_name(dir)?;
    let next = pipe(&name, true).map_err(|error| match error.raw_os_error() {
        // What Windows says when the name is taken.
        Some(code) if code == ERROR_ACCESS_DENIED as i32 => {
            io::Error::new(io::ErrorKind::AddrInUse, "ad150 is already running")
        }
        _ => error,
    })?;
    Ok(Listener { name, next })
}

pub async fn connect(dir: &Path) -> io::Result<Stream> {
    let name = pipe_name(dir)?;
    let mut tries = 0;
    let client = loop {
        match ClientOptions::new().open(&name) {
            // The app has just taken another caller, and is about to wait for the next.
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && tries < 20 => {
                tries += 1;
                sleep(Duration::from_millis(20)).await;
            }
            result => break result?,
        }
    };
    // Any user can take the name while the app is not running. Only this one can own the pipe.
    if owner(client.as_raw_handle())? != user()? {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "another user's pipe has ad150's name"));
    }
    Ok(Stream::Host(client))
}

fn owner(pipe: HANDLE) -> io::Result<String> {
    let (mut owner, mut descriptor) = (null_mut(), null_mut());
    // SAFETY: `owner` points into `descriptor`, which is freed only once it has been read.
    unsafe {
        let error = GetSecurityInfo(
            pipe,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        let _free = Defer(|| _ = LocalFree(descriptor));
        sid_text(owner)
    }
}

/// The process at the other end. The kernel says, so there is nothing to forge.
pub fn peer(stream: &Stream) -> io::Result<Option<Pid>> {
    let mut pid = 0;
    // SAFETY: the pipe is open, and there is somewhere for the result.
    check(unsafe {
        match stream {
            Stream::App(pipe) => GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid),
            Stream::Host(pipe) => GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid),
        }
    })?;
    Ok(Some(pid))
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::App(pipe) => Pin::new(pipe).poll_read(context, into),
            Self::Host(pipe) => Pin::new(pipe).poll_read(context, into),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(self: Pin<&mut Self>, context: &mut Context<'_>, from: &[u8]) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::App(pipe) => Pin::new(pipe).poll_write(context, from),
            Self::Host(pipe) => Pin::new(pipe).poll_write(context, from),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::App(pipe) => Pin::new(pipe).poll_flush(context),
            Self::Host(pipe) => Pin::new(pipe).poll_flush(context),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::App(pipe) => Pin::new(pipe).poll_shutdown(context),
            Self::Host(pipe) => Pin::new(pipe).poll_shutdown(context),
        }
    }
}

// Certificates.

/// Certificates in memory, for Windows to choose from.
struct Store(HCERTSTORE);

impl Store {
    fn new() -> io::Result<Self> {
        // SAFETY: a store in memory takes no other settings.
        let store = unsafe { CertOpenStore(CERT_STORE_PROV_MEMORY, 0, 0, 0, null()) };
        if store.is_null() { Err(io::Error::last_os_error()) } else { Ok(Self(store)) }
    }

    fn add(&self, certificate: &[u8]) -> io::Result<Certificate> {
        let mut added = null_mut();
        // SAFETY: the length given is that of `certificate`.
        check(unsafe {
            CertAddEncodedCertificateToStore(
                self.0,
                X509_ASN_ENCODING,
                certificate.as_ptr(),
                certificate.len() as u32,
                CERT_STORE_ADD_ALWAYS,
                &mut added,
            )
        })?;
        Ok(Certificate(added))
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // SAFETY: it is open. Windows keeps its memory while a certificate from it is in use.
        unsafe { CertCloseStore(self.0, 0) };
    }
}

struct Certificate(*mut CERT_CONTEXT);

impl Drop for Certificate {
    fn drop(&mut self) {
        // SAFETY: this is the only place that frees it.
        unsafe { CertFreeCertificateContext(self.0) };
    }
}

struct Chain(*mut CERT_CHAIN_CONTEXT);

impl Chain {
    /// `engine` is null for Windows' own.
    fn build(engine: HCERTCHAINENGINE, site: &Certificate, others: &Store) -> io::Result<Self> {
        let mut usages = [szOID_PKIX_KP_SERVER_AUTH.cast_mut()];
        let wanted = CERT_CHAIN_PARA {
            cbSize: size_of::<CERT_CHAIN_PARA>() as u32,
            RequestedUsage: CERT_USAGE_MATCH {
                dwType: USAGE_MATCH_TYPE_AND,
                Usage: CTL_USAGE {
                    cUsageIdentifier: usages.len() as u32,
                    rgpszUsageIdentifier: usages.as_mut_ptr(),
                },
            },
            ..Default::default()
        };
        let mut chain = null_mut();
        // Whether the certificate was withdrawn is for `upstream`, which asks before this.
        // SAFETY: everything pointed to outlives the call.
        check(unsafe {
            CertGetCertificateChain(engine, site.0, null(), others.0, &wanted, 0, null(), &mut chain)
        })?;
        Ok(Self(chain))
    }

    fn lacks_a_root(&self) -> bool {
        // SAFETY: valid until dropped.
        let status = unsafe { (*self.0).TrustStatus.dwErrorStatus };
        status & (CERT_TRUST_IS_PARTIAL_CHAIN | CERT_TRUST_IS_UNTRUSTED_ROOT) != 0
    }

    fn is_good_for(&self, host: &str) -> bool {
        let mut host = wide(host);
        let mut site = HTTPSPolicyCallbackData {
            dwAuthType: AUTHTYPE_SERVER,
            pwszServerName: host.as_mut_ptr(),
            ..Default::default()
        };
        site.Anonymous.cbSize = size_of::<HTTPSPolicyCallbackData>() as u32;
        let policy = CERT_CHAIN_POLICY_PARA {
            cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32,
            pvExtraPolicyPara: (&raw mut site).cast::<c_void>(),
            ..Default::default()
        };
        let mut status = CERT_CHAIN_POLICY_STATUS {
            cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32,
            ..Default::default()
        };
        // SAFETY: everything pointed to outlives the call.
        let was_checked =
            unsafe { CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_SSL, self.0, &policy, &mut status) };
        was_checked != 0 && status.dwError == 0
    }

    fn certificates(&self) -> Vec<Vec<u8>> {
        // SAFETY: valid until dropped, and Windows says how many there are of each. The first
        // chain goes from the site to the root. Others are only for lists of trusted certificates.
        unsafe {
            let context = &*self.0;
            if context.cChain == 0 {
                return Vec::new();
            }
            let chain = &**context.rgpChain;
            slice::from_raw_parts(chain.rgpElement, chain.cElement as usize)
                .iter()
                .map(|element| {
                    let certificate = &*(**element).pCertContext;
                    slice::from_raw_parts(certificate.pbCertEncoded, certificate.cbCertEncoded as usize)
                        .to_vec()
                })
                .collect()
        }
    }
}

impl Drop for Chain {
    fn drop(&mut self) {
        // SAFETY: this is the only place that frees it.
        unsafe { CertFreeCertificateChain(self.0) };
    }
}

/// The path from site to root that the system settled on, or nothing if it trusts none.
/// `sent` is the site's certificate, then any it sent along.
pub fn verified_chain(
    sent: &[impl AsRef<[u8]>],
    extra_roots: &[impl AsRef<[u8]>],
    host: &str,
) -> Vec<Vec<u8>> {
    let evaluate = || -> io::Result<Vec<Vec<u8>>> {
        let Some((site, others)) = sent.split_first() else {
            return Ok(Vec::new());
        };
        let store = Store::new()?;
        let site = store.add(site.as_ref())?;
        for other in others {
            store.add(other.as_ref())?;
        }
        let mut chain = Chain::build(null_mut(), &site, &store)?;
        // Windows can trust its own roots or ours, but not both at once. The library that
        // `upstream` checks certificates with tries them in this order too.
        if chain.lacks_a_root() && !extra_roots.is_empty() {
            let roots = Store::new()?;
            for root in extra_roots {
                roots.add(root.as_ref())?;
            }
            let config = CERT_CHAIN_ENGINE_CONFIG {
                cbSize: size_of::<CERT_CHAIN_ENGINE_CONFIG>() as u32,
                hExclusiveRoot: roots.0,
                ..Default::default()
            };
            let mut engine = null_mut();
            // SAFETY: the roots outlive the engine.
            check(unsafe { CertCreateCertificateChainEngine(&config, &mut engine) })?;
            let _free = Defer(|| unsafe { CertFreeCertificateChainEngine(engine) });
            chain = Chain::build(engine, &site, &store)?;
        }
        Ok(if chain.is_good_for(host) { chain.certificates() } else { Vec::new() })
    };
    evaluate().unwrap_or_default()
}

/// The library that checks sites leaves it to Windows, and has it look for this as well.
pub fn may_be_revoked(_sent: &[impl AsRef<[u8]>], _extra_roots: &[impl AsRef<[u8]>], _host: &str) -> bool {
    false
}

/// Windows does this itself.
pub async fn update_revocations() -> Option<Result<(), String>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;

    #[test]
    fn knows_a_browser_by_its_signature_and_not_by_the_name_of_its_file() {
        let edge = |team: &str, program: &str| Browser {
            name: team.into(),
            team: team.into(),
            identifiers: vec![program.into()],
        };
        let real = edge("Microsoft Corporation", "msedge.exe");
        let folder = std::env::var_os("ProgramFiles(x86)").unwrap();
        let program = Path::new(&folder).join(r"Microsoft\Edge\Application\msedge.exe");
        assert!(is_from(&program, &real));
        assert!(is_protected(&program));
        assert!(!is_from(&program, &edge("Google LLC", "msedge.exe")));
        assert!(!is_from(&program, &edge("Microsoft Corporation", "chrome.exe")));

        let copy = std::env::temp_dir().join(format!("ad150-signed-{}.exe", std::process::id()));
        let mut bytes = fs::read(&program).unwrap();
        fs::write(&copy, &bytes).unwrap();
        assert!(is_from(&copy, &real) && !is_protected(&copy));
        let middle = bytes.len() / 2;
        bytes[middle] ^= 1;
        fs::write(&copy, &bytes).unwrap();
        assert!(!is_from(&copy, &real));
        fs::remove_file(copy).unwrap();
        assert!(!is_from(&std::env::current_exe().unwrap(), &real));
    }

    #[test]
    fn a_program_is_out_of_reach_only_if_all_that_leads_to_it_is() {
        let shell = PathBuf::from(std::env::var_os("ComSpec").unwrap());
        assert!(is_protected(&shell) && !is_protected(&std::env::current_exe().unwrap()));
        assert!(!is_protected(Path::new(r"C:\no such file")));
        // By another road, as after a folder was swapped for a link.
        let dir = std::env::temp_dir().join(format!("ad150-road-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let link = dir.join("link");
        let made = std::process::Command::new(&shell)
            .args(["/c", "mklink", "/j"])
            .args([link.as_path(), shell.parent().unwrap()])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        fs::write(dir.join("file"), "").unwrap();
        let around = by_kernel(&dir.join("file")).unwrap().with_file_name(r"link\cmd.exe");
        assert!(fs::metadata(&around).is_ok());
        assert!(!is_out_of_reach(&around).unwrap());
        // Another machine's word for who may change what is worth nothing.
        assert!(!is_out_of_reach(Path::new(r"\\?\GLOBALROOT\Device\Mup\there\share\a.exe")).unwrap());
        fs::remove_dir(&link).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_child_that_runs_another_program_has_no_say() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(to) = listener.local_addr().unwrap() else { unreachable!() };
        let mut child = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command"])
            .arg(format!("$c = [Net.Sockets.TcpClient]::new('127.0.0.1', {}); Start-Sleep 60", to.port()))
            .spawn()
            .unwrap();
        let (_held, from) = listener.accept().unwrap();
        let SocketAddr::V4(from) = from else { unreachable!() };
        assert_eq!(parent(child.id()), Some(std::process::id()));
        assert!(family_owns_connection(child.id(), from, to));
        assert!(!family_owns_connection(std::process::id(), from, to));
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[tokio::test]
    async fn keeps_listening_after_a_caller_that_left_at_once() {
        let dir = std::env::temp_dir().join(format!("ad150-left-{}", std::process::id()));
        let mut listener = listen(&dir).await.unwrap();
        drop(connect(&dir).await.unwrap());
        let _ = listener.accept().await;
        let (client, server) = tokio::join!(connect(&dir), listener.accept());
        assert!(client.is_ok() && server.is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
}
