//! `getifaddrs` for what's built for Android: the system only has it since
//! version 7. Before that, this computer's IPv4 addresses are asked for one by
//! one.

use std::ffi::{CStr, c_int, c_void};
use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::AsRawFd;
use std::sync::LazyLock;
use std::{io, mem, ptr};

use libc::{ifaddrs, ifconf, ifreq, sockaddr, sockaddr_in};

type Get = unsafe extern "C" fn(*mut *mut ifaddrs) -> c_int;
type Free = unsafe extern "C" fn(*mut ifaddrs);

/// The system's own, if it has them.
static SYSTEM: LazyLock<Option<(Get, Free)>> = LazyLock::new(|| {
    let find = |name: &CStr| -> Option<ptr::NonNull<c_void>> {
        // SAFETY: names that end in a zero; the C library is never unloaded.
        unsafe {
            let library = libc::dlopen(c"libc.so".as_ptr(), libc::RTLD_NOW);
            ptr::NonNull::new(libc::dlsym(library, name.as_ptr()))
        }
    };
    let (get, free) = (find(c"getifaddrs")?, find(c"freeifaddrs")?);
    // SAFETY: the C library's functions of these names are like this.
    Some(unsafe {
        (
            mem::transmute::<ptr::NonNull<c_void>, Get>(get),
            mem::transmute::<ptr::NonNull<c_void>, Free>(free),
        )
    })
});

/// The most networks looked at.
const MOST: usize = 32;

/// One of the list, with what it points to.
#[repr(C)]
struct Entry {
    /// First, for the list to be made of these.
    shown: ifaddrs,
    asked: ifreq,
    address: sockaddr,
    mask: sockaddr,
}

/// # Safety
/// `list` can be written to.
#[unsafe(no_mangle)]
unsafe extern "C" fn getifaddrs(list: *mut *mut ifaddrs) -> c_int {
    match *SYSTEM {
        // SAFETY: as this function's.
        Some((get, _)) => unsafe { get(list) },
        None => match find() {
            Ok(first) => {
                // SAFETY: as this function's.
                unsafe { *list = first };
                0
            }
            Err(_) => -1,
        },
    }
}

/// # Safety
/// `list` is from `getifaddrs`, and not used any more.
#[unsafe(no_mangle)]
unsafe extern "C" fn freeifaddrs(list: *mut ifaddrs) {
    if let Some((_, free)) = *SYSTEM {
        // SAFETY: as this function's.
        return unsafe { free(list) };
    }
    let mut next = list.cast::<Entry>();
    while !next.is_null() {
        // SAFETY: `find` made each of them this way.
        let entry = unsafe { Box::from_raw(next) };
        next = entry.shown.ifa_next.cast();
    }
}

fn check(result: c_int) -> io::Result<()> {
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn find() -> io::Result<*mut ifaddrs> {
    let any = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let socket = any.as_raw_fd();
    // SAFETY: all zeros is an empty one of these.
    let mut all: [ifreq; MOST] = unsafe { mem::zeroed() };
    // SAFETY: as above.
    let mut asked: ifconf = unsafe { mem::zeroed() };
    asked.ifc_len = size_of_val(&all) as c_int;
    asked.ifc_ifcu.ifcu_req = all.as_mut_ptr();
    // SAFETY: it's told how much room there is.
    check(unsafe { libc::ioctl(socket, libc::SIOCGIFCONF as _, &raw mut asked) })?;
    let count = usize::try_from(asked.ifc_len).unwrap_or(0) / size_of::<ifreq>();

    let mut first = ptr::null_mut();
    for one in all.iter().take(count) {
        let mut request = *one;
        // SAFETY: `SIOCGIFCONF` answers with addresses.
        let address = unsafe { one.ifr_ifru.ifru_addr };
        // SAFETY: each asks about a network by its name, which is there.
        let (flags, mask) = unsafe {
            if libc::ioctl(socket, libc::SIOCGIFFLAGS as _, &raw mut request) < 0 {
                continue;
            }
            let flags = request.ifr_ifru.ifru_flags;
            if libc::ioctl(socket, libc::SIOCGIFNETMASK as _, &raw mut request) < 0 {
                continue;
            }
            (flags, request.ifr_ifru.ifru_netmask)
        };
        let entry = Box::into_raw(Box::new(Entry {
            shown: ifaddrs {
                ifa_next: first,
                ifa_name: ptr::null_mut(),
                ifa_flags: flags.cast_unsigned().into(),
                ifa_addr: ptr::null_mut(),
                ifa_netmask: ptr::null_mut(),
                ifa_ifu: ptr::null_mut(),
                ifa_data: ptr::null_mut(),
            },
            asked: *one,
            address,
            mask,
        }));
        // SAFETY: it was just made; it doesn't move any more.
        unsafe {
            (*entry).shown.ifa_name = (&raw mut (*entry).asked.ifr_name).cast();
            (*entry).shown.ifa_addr = &raw mut (*entry).address;
            (*entry).shown.ifa_netmask = &raw mut (*entry).mask;
        }
        first = entry.cast();
    }
    Ok(first)
}

const _: () = assert!(size_of::<sockaddr>() == size_of::<sockaddr_in>());
