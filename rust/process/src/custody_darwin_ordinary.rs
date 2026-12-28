//! Ordinary original-group completion evidence; never grants process authority.
use std::process::Child;
// Apple's proc_info.h selector; libc exposes proc_listpids but not this constant.
const GROUP_ONLY: u32 = 2;
#[derive(Clone, Copy)]
pub(super) struct Identity {
    pid: u32,
    parent: u32,
    uid: u32,
    ruid: u32,
    suid: u32,
    birth: (u64, u64),
}
fn info(pid: u32) -> Option<libc::proc_bsdinfo> {
    let pid = i32::try_from(pid).ok()?;
    let mut value: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&value) as i32;
    let actual = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            // XNU only searches the unreaped zombie list when arg is nonzero.
            1,
            (&mut value as *mut libc::proc_bsdinfo).cast(),
            size,
        )
    };
    (actual == size).then_some(value)
}
impl Identity {
    /// Only after spawn's checked process_group(0). Child still pins PID/PGID;
    /// this metadata adds a refusal fence, never supplies process authority.
    pub(super) fn after_new_group(child: &Child) -> Option<Self> {
        let pid = child.id();
        let v = info(pid)?;
        if v.pbi_pid != pid
            || v.pbi_ppid != std::process::id()
            || v.pbi_pgid != pid
            || v.pbi_uid != unsafe { libc::geteuid() }
        {
            return None;
        }
        Some(Self {
            pid,
            parent: v.pbi_ppid,
            uid: v.pbi_uid,
            ruid: v.pbi_ruid,
            suid: v.pbi_svuid,
            birth: (v.pbi_start_tvsec, v.pbi_start_tvusec),
        })
    }
    fn same_dead_original(&self) -> bool {
        info(self.pid).is_some_and(|v| {
            v.pbi_pid == self.pid
                && v.pbi_ppid == self.parent
                && self.parent == std::process::id()
                && v.pbi_pgid == self.pid
                && v.pbi_status == libc::SZOMB
                && v.pbi_uid == self.uid
                && self.uid == unsafe { libc::geteuid() }
                && v.pbi_ruid == self.ruid
                && v.pbi_svuid == self.suid
                && (v.pbi_start_tvsec, v.pbi_start_tvusec) == self.birth
        })
    }
    pub(super) fn dead_original_alone(&self, child: &Child) -> bool {
        if child.id() != self.pid || !self.same_dead_original() {
            return false;
        }
        for _ in 0..2 {
            // Two slots distinguish exactly one member from a full/truncated
            // list. Any other member, including a zombie, remains unconfirmed.
            let mut pids = [0i32; 2];
            let n = unsafe {
                libc::proc_listpids(
                    GROUP_ONLY,
                    self.pid,
                    pids.as_mut_ptr().cast(),
                    std::mem::size_of_val(&pids) as i32,
                )
            };
            if !only_original(n, pids, self.pid) || !self.same_dead_original() {
                return false;
            }
        }
        true
    }
    #[cfg(test)]
    #[allow(dead_code)] // Real Darwin integration tests read altered snapshots.
    pub(super) fn mismatches_refused(&self, child: &Child) -> bool {
        let mut birth = *self;
        birth.birth.1 = birth.birth.1.wrapping_add(1);
        let mut parent = *self;
        parent.parent = parent.parent.wrapping_add(1);
        let mut owner = *self;
        owner.uid = owner.uid.wrapping_add(1);
        !birth.dead_original_alone(child)
            && !parent.dead_original_alone(child)
            && !owner.dead_original_alone(child)
    }
}

fn only_original(bytes: i32, pids: [i32; 2], original: u32) -> bool {
    bytes == std::mem::size_of::<i32>() as i32 && pids == [original as i32, 0]
}
#[cfg(test)]
mod tests {
    use super::only_original;
    #[test]
    fn unknown_missing_truncated_and_foreign_membership_refuse() {
        assert!(only_original(4, [42, 0], 42));
        for (n, pids) in [
            (-1, [42, 0]),
            (0, [0, 0]),
            (3, [42, 0]),
            (8, [42, 43]),
            (8, [42, 0]),
            (4, [0, 0]),
            (4, [43, 0]),
            (4, [42, 43]),
        ] {
            assert!(!only_original(n, pids, 42));
        }
    }
}
