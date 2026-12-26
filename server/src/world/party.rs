#[derive(Default)]
pub(super) struct Parties {
    groups: Vec<Vec<u32>>,
}

impl Parties {
    pub fn members(&self, id: u32) -> &[u32] {
        self.groups
            .iter()
            .find(|members| members.contains(&id))
            .map_or(&[], Vec::as_slice)
    }

    pub fn can_invite(&self, source: u32, recipient: u32) -> bool {
        source != recipient && self.members(source).len() < 4 && self.members(recipient).is_empty()
    }

    pub fn join(&mut self, source: u32, recipient: u32) -> bool {
        if !self.can_invite(source, recipient) {
            return false;
        }
        if let Some(members) = self
            .groups
            .iter_mut()
            .find(|members| members.contains(&source))
        {
            members.push(recipient);
        } else {
            self.groups.push(vec![source, recipient]);
        }
        true
    }

    pub fn leave(&mut self, id: u32) {
        if let Some(index) = self.groups.iter().position(|members| members.contains(&id)) {
            let members = &mut self.groups[index];
            members.retain(|&member| member != id);
            if members.len() < 2 {
                self.groups.remove(index);
            }
        }
    }
}
