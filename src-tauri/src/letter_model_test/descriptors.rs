//! Transfer one verified installation on the supervisor's private Unix stream.
//! Peer authentication, source hashes and operation deadlines belong to the caller.
use super::{Status, install};
use std::{
    fs::File,
    mem::{size_of, size_of_val},
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{fs::MetadataExt, net::UnixStream},
    },
    ptr,
};

const COUNT: usize = 17;
const MODEL_BYTES: u64 = 2_497_280_256;
const TAG: u8 = 1;
const SEALS: i32 = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;

// Aligned for a cmsghdr and its data on Linux. Only CMSG_SPACE bytes are exposed.
#[repr(C, align(16))]
struct Control([u8; 128]);

fn validate(
    files: &install::Installation,
    model_size: u64,
    members: impl Iterator<Item = (&'static str, u64)>,
) -> Result<(), Status> {
    let mut identities = Vec::with_capacity(COUNT);
    let mut check = |file: &File, size: u64, mode: u32| {
        let fd = file.as_raw_fd();
        let info = file.metadata().map_err(|_| Status::Isolation)?;
        let identity = (info.dev(), info.ino());
        if !info.is_file()
            || info.len() != size
            || info.mode() & 0o7777 != mode
            || info.nlink() != 0
            || identities.contains(&identity)
        {
            return Err(Status::Unrecognized);
        }
        // SAFETY: all three queries take only the live borrowed descriptor.
        let (flags, descriptor, seals) = unsafe {
            (
                libc::fcntl(fd, libc::F_GETFL),
                libc::fcntl(fd, libc::F_GETFD),
                libc::fcntl(fd, libc::F_GET_SEALS),
            )
        };
        if flags < 0
            || flags & (libc::O_PATH | libc::O_ACCMODE) != libc::O_RDONLY
            || descriptor != libc::FD_CLOEXEC
            || seals != SEALS
        {
            return Err(Status::Isolation);
        }
        identities.push(identity);
        Ok(())
    };
    check(&files.model, model_size, 0o400)?;
    if files.runtime.len() != COUNT - 1 {
        return Err(Status::Unrecognized);
    }
    let mut expected = members;
    for (name, file) in &files.runtime {
        let (member, size) = expected.next().ok_or(Status::Unrecognized)?;
        if *name != member {
            return Err(Status::Unrecognized);
        }
        check(
            file,
            size,
            if member == "llama-server" {
                0o500
            } else {
                0o400
            },
        )?;
    }
    if expected.next().is_some() {
        return Err(Status::Unrecognized);
    }
    Ok(())
}

pub(super) fn send(socket: &UnixStream, files: &install::Installation) -> Result<(), Status> {
    validate(files, MODEL_BYTES, install::members())?;
    let descriptors: Vec<_> = std::iter::once(files.model.as_raw_fd())
        .chain(files.runtime.iter().map(|(_, file)| file.as_raw_fd()))
        .collect();
    transmit(socket, &[TAG], &descriptors)
}

fn transmit(socket: &UnixStream, payload: &[u8], descriptors: &[RawFd]) -> Result<(), Status> {
    let mut control = Control([0; 128]);
    let length = size_of_val(descriptors);
    if length == 0 || length > control.0.len() {
        return Err(Status::Isolation);
    }
    let mut data = libc::iovec {
        iov_base: payload.as_ptr().cast_mut().cast(),
        iov_len: payload.len(),
    };
    // SAFETY: zero is a valid empty msghdr. The aligned, initialized buffer
    // fits the entire header and payload before either pointer is dereferenced.
    // sendmsg reads both slices synchronously and never takes ownership.
    let sent = unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        let space = libc::CMSG_SPACE(length as _) as usize;
        if space > control.0.len() {
            return Err(Status::Isolation);
        }
        message.msg_iov = &mut data;
        message.msg_iovlen = 1;
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = space;
        let header = libc::CMSG_FIRSTHDR(&message);
        if header.is_null() {
            return Err(Status::Isolation);
        }
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(length as _) as usize;
        ptr::copy_nonoverlapping(
            descriptors.as_ptr().cast::<u8>(),
            libc::CMSG_DATA(header),
            length,
        );
        libc::sendmsg(socket.as_raw_fd(), &message, libc::MSG_NOSIGNAL)
    };
    if sent != payload.len() as isize {
        return Err(Status::Isolation);
    }
    Ok(())
}

fn read_record(socket: &UnixStream) -> Result<Vec<File>, Status> {
    let mut files = Vec::with_capacity(2 * COUNT);
    let mut control = Control([0; 128]);
    let mut payload = [0u8; 2];
    let mut data = libc::iovec {
        iov_base: payload.as_mut_ptr().cast(),
        iov_len: payload.len(),
    };
    // SAFETY: the kernel fills the live buffers within the supplied lengths.
    // Only kernel-produced ancillary headers are traversed. Linux installs
    // fresh descriptors in whole RawFd units, even with MSG_CTRUNC. Adopt all
    // of them before any protocol refusal, including a possible padding slot.
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        let bytes = (COUNT * size_of::<RawFd>()) as u32;
        let space = libc::CMSG_SPACE(bytes) as usize;
        if space > control.0.len() {
            return Err(Status::Isolation);
        }
        message.msg_iov = &mut data;
        message.msg_iovlen = 1;
        message.msg_control = control.0.as_mut_ptr().cast();
        message.msg_controllen = space;
        let received = libc::recvmsg(socket.as_raw_fd(), &mut message, libc::MSG_CMSG_CLOEXEC);
        if received < 0 {
            return Err(Status::Isolation);
        }
        let mut valid = received == 1
            && payload[0] == TAG
            && message.msg_flags & !libc::MSG_CMSG_CLOEXEC == 0
            && message.msg_controllen == space;
        let mut header = libc::CMSG_FIRSTHDR(&message);
        let mut headers = 0;
        while !header.is_null() {
            headers += 1;
            let rights =
                (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS;
            valid &= rights && (*header).cmsg_len == libc::CMSG_LEN(bytes) as usize;
            // Linux can also install a descriptor for SO_PASSPIDFD. Reject
            // that record but take responsibility for closing the pidfd.
            const SCM_PIDFD: libc::c_int = 0x04;
            if rights
                || ((*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == SCM_PIDFD)
            {
                let length = (*header)
                    .cmsg_len
                    .saturating_sub(libc::CMSG_LEN(0) as usize);
                let raw = libc::CMSG_DATA(header).cast::<RawFd>();
                for index in 0..length / size_of::<RawFd>() {
                    files.push(File::from_raw_fd(raw.add(index).read_unaligned()));
                }
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
        if !valid || headers != 1 || files.len() != COUNT {
            return Err(Status::Isolation);
        }
    }
    Ok(files)
}

pub(super) fn receive(socket: &UnixStream) -> Result<install::Installation, Status> {
    let mut files = read_record(socket)?.into_iter();
    let model = files.next().ok_or(Status::Isolation)?;
    let runtime = install::members()
        .map(|(name, _)| name)
        .zip(files)
        .collect();
    let installation = install::Installation { model, runtime };
    validate(&installation, MODEL_BYTES, install::members())?;
    Ok(installation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs::Permissions,
        io::{Read, Write},
        os::unix::fs::PermissionsExt,
    };

    fn tiny(size: u64, mode: u32, seals: i32, writable: bool) -> File {
        // SAFETY: the name is a static C string. A successful call creates
        // one owned anonymous file, never an installed model or program.
        let fd = unsafe {
            libc::memfd_create(
                c"test-member".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        assert!(fd >= 0);
        // SAFETY: ownership of the new descriptor moves to this file exactly once.
        let file = unsafe { File::from_raw_fd(fd) };
        file.set_len(size).unwrap();
        file.set_permissions(Permissions::from_mode(mode)).unwrap();
        // SAFETY: the file is held and the third argument is an integer mask.
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, seals) }, 0);
        if writable {
            file
        } else {
            File::open(format!("/proc/self/fd/{fd}")).unwrap()
        }
    }

    fn members() -> impl Iterator<Item = (&'static str, u64)> {
        install::members()
            .enumerate()
            .map(|(i, (name, _))| (name, i as u64 + 2))
    }

    fn sample() -> install::Installation {
        let runtime = members()
            .map(|(name, size)| {
                let mode = if name == "llama-server" { 0o500 } else { 0o400 };
                (name, tiny(size, mode, SEALS, false))
            })
            .collect();
        install::Installation {
            model: tiny(1, 0o400, SEALS, false),
            runtime,
        }
    }

    #[test]
    fn rights_keep_the_fixed_order_and_close_on_exec() {
        let (outer, inner) = UnixStream::pair().unwrap();
        let original = sample();
        validate(&original, 1, members()).unwrap();
        assert!(matches!(send(&outer, &original), Err(Status::Unrecognized)));
        let fds: Vec<_> = std::iter::once(original.model.as_raw_fd())
            .chain(original.runtime.iter().map(|(_, file)| file.as_raw_fd()))
            .collect();
        transmit(&outer, &[TAG], &fds).unwrap();
        let mut files = read_record(&inner).unwrap().into_iter();
        let copy = install::Installation {
            model: files.next().unwrap(),
            runtime: members().map(|(name, _)| name).zip(files).collect(),
        };
        validate(&copy, 1, members()).unwrap();
        assert_eq!(
            original.model.metadata().unwrap().ino(),
            copy.model.metadata().unwrap().ino()
        );
        for ((_, source), (_, target)) in original.runtime.iter().zip(&copy.runtime) {
            assert_ne!(source.as_raw_fd(), target.as_raw_fd());
            assert_eq!(
                source.metadata().unwrap().ino(),
                target.metadata().unwrap().ino()
            );
        }
        transmit(&outer, &[TAG], &fds).unwrap();
        assert!(matches!(receive(&inner), Err(Status::Unrecognized)));
    }

    #[test]
    fn reject_changed_access_seals_modes_order_and_sizes() {
        let mut files = sample();
        for wrong in [
            tiny(1, 0o400, SEALS, true),
            tiny(1, 0o400, SEALS & !libc::F_SEAL_WRITE, false),
            tiny(1, 0o500, SEALS, false),
            tiny(2, 0o400, SEALS, false),
            File::open("/").unwrap(),
        ] {
            files.model = wrong;
            assert!(validate(&files, 1, members()).is_err());
        }
        files.model = tiny(1, 0o400, SEALS, false);
        files.runtime.swap(0, 1);
        assert!(validate(&files, 1, members()).is_err());
        files.runtime.swap(0, 1);
        files.runtime[0].1 = tiny(2, 0o400, SEALS, false);
        assert!(validate(&files, 1, members()).is_err());
    }

    #[test]
    fn refused_records_close_even_truncated_rights() {
        for (payload, count) in [
            (&[TAG][..], COUNT - 1),
            (&[TAG][..], COUNT + 1),
            (&[TAG][..], COUNT + 5),
            (&[TAG + 1][..], COUNT),
            (&[TAG, TAG][..], COUNT),
            (&[TAG][..], COUNT),
        ] {
            let (outer, inner) = UnixStream::pair().unwrap();
            let (sender, mut witness) = UnixStream::pair().unwrap();
            witness.set_nonblocking(true).unwrap();
            transmit(&outer, payload, &vec![sender.as_raw_fd(); count]).unwrap();
            drop(sender);
            assert!(receive(&inner).is_err());
            // A leaked copy would leave the peer open and produce WouldBlock.
            assert_eq!(witness.read(&mut [0]).unwrap(), 0);
        }
        let (mut outer, inner) = UnixStream::pair().unwrap();
        outer.write_all(&[TAG]).unwrap();
        assert!(matches!(receive(&inner), Err(Status::Isolation)));
        drop(outer);
        assert!(matches!(receive(&inner), Err(Status::Isolation)));
    }
}
