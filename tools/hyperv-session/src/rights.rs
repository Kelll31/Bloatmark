//! DACL-only, DWORD-aligned snapshots from GetUserObjectSecurity. These
//! routines have no OS effects. Preserve unknown ACEs byte for byte and
//! never merge a temporary entry with somebody else's permissions.
use crate::protocol::Result;
use windows_sys::Win32::Security::{
    ACL_REVISION, ACL_REVISION_DS, INHERIT_ONLY_ACE, INHERITED_ACE, SE_DACL_PRESENT,
    SE_SELF_RELATIVE,
};
use windows_sys::Win32::System::SystemServices::{
    ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE, ACCESS_DENIED_CALLBACK_ACE_TYPE,
    ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE, ACCESS_DENIED_OBJECT_ACE_TYPE,
    SECURITY_DESCRIPTOR_REVISION,
};

const HEADER: usize = 5; // SECURITY_DESCRIPTOR_RELATIVE, in DWORDs
const ACL_HEADER: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry(Vec<u32>);

impl Entry {
    fn flags(&self) -> u32 {
        (self.0[0] >> 8) & 0xff
    }
    fn kind(&self) -> u32 {
        self.0[0] & 0xff
    }

    fn allow(sid: &[u32], mask: u32) -> Self {
        // ACCESS_ALLOWED_ACE = ACE_HEADER, ACCESS_MASK, binary SID.
        // No inheritance, callback, container or audit flags.
        let mut words = vec![
            ((sid.len() + 2) as u32 * 4) << 16 | ACCESS_ALLOWED_ACE_TYPE,
            mask,
        ];
        words.extend_from_slice(sid);
        Self(words)
    }

    fn effective_allow(&self, sid: &[u32]) -> u32 {
        if self.kind() == ACCESS_ALLOWED_ACE_TYPE
            && self.flags() & INHERIT_ONLY_ACE == 0
            && self.0.get(2..) == Some(sid)
        {
            self.0[1]
        } else {
            0
        }
    }

    fn inherited_deny(&self) -> bool {
        self.flags() & INHERITED_ACE != 0
            && self.flags() & INHERIT_ONLY_ACE == 0
            && matches!(
                self.kind(),
                ACCESS_DENIED_ACE_TYPE
                    | ACCESS_DENIED_OBJECT_ACE_TYPE
                    | ACCESS_DENIED_CALLBACK_ACE_TYPE
                    | ACCESS_DENIED_CALLBACK_OBJECT_ACE_TYPE
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dacl {
    control: u32,
    revision: u32,
    entries: Vec<Entry>,
}

impl Dacl {
    pub fn parse(words: &[u32]) -> Result<Self> {
        let flags = u32::from(SE_SELF_RELATIVE | SE_DACL_PRESENT) << 16;
        if words.len() < HEADER + ACL_HEADER
            || words[0] & 0xff != SECURITY_DESCRIPTOR_REVISION
            || words[0] & flags != flags
            || words[1..4] != [0; 3]
            || words[4] != (HEADER * 4) as u32
        {
            return Err("expected only a present, non-null, self-relative DACL".into());
        }
        let acl = &words[HEADER..];
        let revision = acl[0] & 0xffff;
        let size = (acl[0] >> 16) as usize;
        if !matches!(revision, ACL_REVISION | ACL_REVISION_DS)
            || size < ACL_HEADER * 4
            || !size.is_multiple_of(4)
            || size > size_of_val(acl)
            || acl[1] > u16::MAX as u32
        {
            return Err("invalid user-object ACL layout".into());
        }
        let mut entries = vec![];
        let mut remaining = &acl[ACL_HEADER..size / 4];
        for _ in 0..acl[1] {
            let bytes = (remaining.first().ok_or("truncated user-object ACL")? >> 16) as usize;
            if bytes < 4 || !bytes.is_multiple_of(4) || bytes > size_of_val(remaining) {
                return Err("invalid user-object ACE size".into());
            }
            let (entry, rest) = remaining.split_at(bytes / 4);
            entries.push(Entry(entry.to_vec()));
            remaining = rest;
        }
        if entries.is_empty() {
            return Err("refusing an empty desktop DACL".into());
        }
        Ok(Self {
            control: words[0],
            revision,
            entries,
        })
    }

    pub fn encode(&self) -> Result<Vec<u32>> {
        let bytes = ACL_HEADER * 4
            + self
                .entries
                .iter()
                .map(|e| size_of_val(e.0.as_slice()))
                .sum::<usize>();
        if bytes > u16::MAX as usize || self.entries.is_empty() {
            return Err("desktop DACL size outside supported limits".into());
        }
        let mut words = vec![
            self.control,
            0,
            0,
            0,
            (HEADER * 4) as u32,
            self.revision | ((bytes as u32) << 16),
            self.entries.len() as u32,
        ];
        for entry in &self.entries {
            words.extend_from_slice(&entry.0);
        }
        Ok(words)
    }

    pub fn grant(&mut self, sid: &[u32], requested: u32) -> Result<Option<Entry>> {
        let missing = self
            .entries
            .iter()
            .fold(requested, |mask, entry| mask & !entry.effective_allow(sid));
        if missing == 0 {
            return Ok(None);
        }
        // Explicit allows must not move ahead of an applicable inherited
        // deny. Decline uncertain group membership rather than overriding it.
        if self.entries.iter().any(Entry::inherited_deny) {
            return Err("inherited deny on interactive object, access unchanged".into());
        }
        let index = self
            .entries
            .iter()
            .position(|a| a.flags() & INHERITED_ACE != 0)
            .unwrap_or(self.entries.len());
        if self.entries[index..]
            .iter()
            .any(|a| a.flags() & INHERITED_ACE == 0)
        {
            return Err("unexpected ACE order, access unchanged".into());
        }
        let addition = Entry::allow(sid, missing);
        self.entries.insert(index, addition.clone());
        Ok(Some(addition))
    }

    pub fn remove(&mut self, addition: &Entry) -> Result<bool> {
        if let Some(position) = self.entries.iter().position(|entry| entry == addition) {
            self.entries.remove(position);
            return Ok(true);
        }
        // An external writer may already have removed the entry. Never
        // delete or rewrite a changed entry, even for the same account.
        if self
            .entries
            .iter()
            .any(|e| e.effective_allow(&addition.0[2..]) & addition.0[1] != 0)
        {
            return Err("reader ACE changed externally, cannot verify removal".into());
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SID: &[u32] = &[0x0000_0201, 0x0500_0000, 21, 1001];
    const OTHER: &[u32] = &[0x0000_0201, 0x0500_0000, 21, 1002];

    fn original() -> Dacl {
        let acl = Dacl {
            control: (u32::from(SE_SELF_RELATIVE | SE_DACL_PRESENT) << 16)
                | SECURITY_DESCRIPTOR_REVISION,
            revision: ACL_REVISION,
            entries: vec![Entry::allow(OTHER, 0x20)],
        };
        Dacl::parse(&acl.encode().unwrap()).unwrap()
    }

    #[test]
    fn only_missing_bits_and_no_inheritance() {
        let mut old = original();
        old.entries.push(Entry::allow(SID, 0x1));
        let mut live = old.clone();
        let addition = live.grant(SID, 0x23).unwrap().unwrap();
        assert_eq!(addition.flags(), 0);
        assert_eq!(addition.effective_allow(SID), 0x22);
        assert_eq!(addition.effective_allow(OTHER), 0);
        assert_eq!(Dacl::parse(&live.encode().unwrap()).unwrap(), live);
        assert_eq!(live.grant(SID, 0x23).unwrap(), None);
        assert!(live.remove(&addition).unwrap());
        assert_eq!(live, old);
        assert!(!live.remove(&addition).unwrap());
    }

    #[test]
    fn rollback_preserves_concurrent_edits_and_reordered_entries() {
        let mut live = original();
        let addition = live.grant(SID, 0xc7).unwrap().unwrap();
        live.entries.remove(0);
        let other = Entry::allow(OTHER, 0x31);
        live.entries.insert(0, other.clone());
        live.entries.push(Entry::allow(SID, 0x8));
        assert!(live.remove(&addition).unwrap());
        assert_eq!(live.entries, vec![other, Entry::allow(SID, 0x8)]);
    }

    #[test]
    fn unidentifiable_external_replacement_is_never_deleted() {
        let mut live = original();
        let addition = live.grant(SID, 0x23).unwrap().unwrap();
        live.entries[1] = Entry::allow(SID, 0x27);
        let before = live.clone();
        assert!(live.remove(&addition).is_err());
        assert_eq!(live, before);
    }

    #[test]
    fn deny_and_inheritance_order_preserved() {
        let mut live = original();
        live.entries[0].0[0] |= ACCESS_DENIED_ACE_TYPE;
        let deny = live.entries[0].clone();
        let mut inherited = Entry::allow(SID, 0x40);
        inherited.0[0] |= INHERITED_ACE << 8;
        live.entries.push(inherited.clone());
        let addition = live.grant(SID, 0x42).unwrap().unwrap();
        assert_eq!(live.entries, vec![deny, addition, inherited]);
        live.entries[2].0[0] |= ACCESS_DENIED_ACE_TYPE;
        let before = live.clone();
        assert!(live.grant(SID, 0x1).is_err());
        assert_eq!(before, live);
    }

    #[test]
    fn null_empty_misaligned_or_truncated_descriptors_rejected() {
        let valid = original().encode().unwrap();
        for n in 0..valid.len() {
            assert!(Dacl::parse(&valid[..n]).is_err());
        }
        for (index, replacement) in [
            (0, 1),
            (2, 20),
            (4, 0),
            (5, 0),
            (6, 0),
            (6, 5),
            (7, 7 << 16),
        ] {
            let mut broken = valid.clone();
            broken[index] = replacement;
            assert!(Dacl::parse(&broken).is_err());
        }
    }
}
