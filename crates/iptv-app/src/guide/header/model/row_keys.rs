//! Optional visual identity only. Never resolve input or logos with this value.
#[derive(Default)]
pub(super) struct RowKeys {
    serial: u64,
    scope: Option<(u64, (u64, u64, u64))>,
    // Only the immediately preceding permitted page, at most nine entries.
    previous: Vec<(usize, String, u64)>,
}

impl RowKeys {
    pub(super) fn retire(&mut self) {
        self.previous.clear();
        self.scope = None;
    }

    pub(super) fn project(
        &mut self,
        generation: u64,
        access: Option<(u64, u64, u64)>,
        rows: &[Option<(usize, &str)>],
    ) -> Vec<String> {
        let scope = access.map(|revision| (generation, revision));
        if scope.is_none() || self.scope != scope {
            self.retire();
        }
        self.scope = scope;
        let mut next = Vec::with_capacity(rows.len());
        let mut keys = vec![String::new(); rows.len()];
        for (i, row) in rows.iter().enumerate() {
            let Some((index, key)) = *row else { continue };
            if scope.is_none()
                || key.trim().is_empty()
                || rows.iter().flatten().filter(|(_, k)| *k == key).count() != 1
            {
                continue;
            }
            let id = match self
                .previous
                .iter()
                .find(|(n, k, _)| *n == index && k == key)
            {
                Some((_, _, id)) => *id,
                None => {
                    let Some(id) = self.serial.checked_add(1) else {
                        continue;
                    };
                    self.serial = id;
                    id
                }
            };
            next.push((index, key.to_owned(), id));
            keys[i] = format!("r{id:x}");
        }
        self.previous = next;
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::RowKeys;

    const ACCESS: Option<(u64, u64, u64)> = Some((1, 2, 3));

    #[test]
    fn only_unambiguous_channels_on_consecutive_pages_keep_their_keys() {
        let mut keys = RowKeys::default();
        let a = Some((10, "synthetic-a"));
        let b = Some((11, "synthetic-b"));
        let first = keys.project(1, ACCESS, &[a, b]);
        assert!(
            first
                .iter()
                .all(|key| !key.is_empty() && !key.contains("synthetic"))
        );
        assert_ne!(first[0], first[1]);
        let next = keys.project(1, ACCESS, &[b, None, Some((12, " "))]);
        assert_eq!(next, [first[1].clone(), String::new(), String::new()]);

        let ambiguous = keys.project(1, ACCESS, &[a, b, Some((13, "synthetic-b"))]);
        assert_ne!(ambiguous[0], first[0]);
        assert!(ambiguous[1].is_empty() && ambiguous[2].is_empty());
        let restored = keys.project(1, ACCESS, &[b]);
        assert!(!restored[0].is_empty());
        assert_ne!(restored[0], first[1]);
        let moved = keys.project(1, ACCESS, &[Some((13, "synthetic-b"))]);
        assert_ne!(restored, moved);
        assert_ne!(moved, keys.project(1, ACCESS, &[Some((13, "synthetic-c"))]));
    }

    #[test]
    fn generation_access_and_retirement_break_visual_continuity() {
        let mut keys = RowKeys::default();
        let rows = [Some((0, "synthetic"))];
        let first = keys.project(1, ACCESS, &rows);
        let refreshed = keys.project(2, ACCESS, &rows);
        assert_ne!(first, refreshed);
        let changed = keys.project(2, Some((1, 2, 4)), &rows);
        assert_ne!(refreshed, changed);
        assert_eq!(keys.project(2, None, &rows), [""]);
        let returned = keys.project(2, Some((1, 2, 4)), &rows);
        assert_ne!(changed, returned);
        keys.retire();
        let remounted = keys.project(2, Some((1, 2, 4)), &rows);
        assert!(!remounted[0].is_empty());
        assert_ne!(returned, remounted);
    }
}
