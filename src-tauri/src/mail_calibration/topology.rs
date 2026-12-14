//! Keep the explicit fixture in its one observed process with native executor threads.

#[cfg(all(
    target_endian = "little",
    any(target_arch = "aarch64", target_arch = "x86_64")
))]
pub(super) fn seal() -> bool {
    use libc::*;

    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc00000b7;
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000003e;
    // Byte offsets in Linux's seccomp_data. Only the low word of clone flags is needed.
    const NUMBER: u32 = 0;
    const ARCHITECTURE: u32 = 4;
    const FIRST_ARGUMENT: u32 = 16;
    const NAMESPACE_FLAGS: u32 = (CLONE_NEWCGROUP
        | CLONE_NEWIPC
        | CLONE_NEWNET
        | CLONE_NEWNS
        | CLONE_NEWPID
        | CLONE_NEWTIME
        | CLONE_NEWUSER
        | CLONE_NEWUTS) as u32;

    let instruction = |op, k, jt, jf| sock_filter {
        code: op as u16,
        jt,
        jf,
        k,
    };
    let load = |offset| instruction(BPF_LD | BPF_W | BPF_ABS, offset, 0, 0);
    let equal = |value, yes, no| instruction(BPF_JMP | BPF_JEQ | BPF_K, value, yes, no);
    let test = |value, yes, no| instruction(BPF_JMP | BPF_JSET | BPF_K, value, yes, no);
    let returned = |value| instruction(BPF_RET | BPF_K, value, 0, 0);
    let deny = returned(SECCOMP_RET_ERRNO | EPERM as u32);
    let mut filter = vec![load(ARCHITECTURE), equal(ARCH, 1, 0), deny, load(NUMBER)];
    #[cfg(target_arch = "x86_64")]
    filter.extend([test(0x40000000, 0, 1), deny]);
    for syscall in [
        SYS_execve,
        SYS_execveat,
        SYS_unshare,
        SYS_setns,
        #[cfg(target_arch = "x86_64")]
        SYS_fork,
        #[cfg(target_arch = "x86_64")]
        SYS_vfork,
    ] {
        filter.extend([equal(syscall as u32, 0, 1), deny]);
    }
    // An ordinary glibc pthread can fall back to clone with inspectable flags.
    filter.extend([
        equal(SYS_clone3 as u32, 0, 1),
        returned(SECCOMP_RET_ERRNO | ENOSYS as u32),
        equal(SYS_clone as u32, 0, 5),
        load(FIRST_ARGUMENT),
        test(NAMESPACE_FLAGS, 0, 1),
        deny,
        test(CLONE_THREAD as u32, 1, 0),
        deny,
        returned(SECCOMP_RET_ALLOW),
    ]);
    let program = sock_fprog {
        len: filter.len() as u16,
        filter: filter.as_mut_ptr(),
    };
    // Synchronize all threads. The kernel copies the filter during the syscall.
    let installed = unsafe {
        syscall(
            SYS_seccomp,
            SECCOMP_SET_MODE_FILTER,
            SECCOMP_FILTER_FLAG_TSYNC,
            &program,
        )
    };
    installed == 0
}

#[cfg(not(all(
    target_endian = "little",
    any(target_arch = "aarch64", target_arch = "x86_64")
)))]
pub(super) fn seal() -> bool {
    false
}
