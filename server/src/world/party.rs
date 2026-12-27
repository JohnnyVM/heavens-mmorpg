#[derive(Default, Clone)]
pub(super) struct Parties {
    groups: std::sync::Arc<std::sync::Mutex<Vec<Vec<u32>>>>,
}

impl Parties {
    pub fn members(&self, id: u32) -> Vec<u32> {
        self.groups
            .lock()
            .unwrap()
            .iter()
            .find(|members| members.contains(&id))
            .cloned()
            .unwrap_or_default()
    }

    pub fn can_invite(&self, source: u32, recipient: u32) -> bool {
        source != recipient && self.members(source).len() < 4 && self.members(recipient).is_empty()
    }

    pub fn join(&mut self, source: u32, recipient: u32) -> bool {
        let mut groups = self.groups.lock().unwrap();
        if source == recipient
            || groups
                .iter()
                .any(|g| g.contains(&recipient) || (g.contains(&source) && g.len() >= 4))
        {
            return false;
        }
        if let Some(members) = groups.iter_mut().find(|members| members.contains(&source)) {
            members.push(recipient);
        } else {
            groups.push(vec![source, recipient]);
        }
        true
    }

    pub fn leave(&mut self, id: u32) {
        let mut groups = self.groups.lock().unwrap();
        if let Some(index) = groups.iter().position(|members| members.contains(&id)) {
            let members = &mut groups[index];
            members.retain(|&member| member != id);
            if members.len() < 2 {
                groups.remove(index);
            }
        }
    }
}
