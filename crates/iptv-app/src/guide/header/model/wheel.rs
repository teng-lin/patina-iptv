//! Opt-in wheel grants. Each entry is an existing stamped action index.
//! Index 9 is inert. The host never accepts a distance from JS.
pub(super) fn grants(
    enabled: bool,
    up: u32,
    down: u32,
    mut register: impl FnMut(isize) -> u32,
) -> Vec<u32> {
    if !enabled || (up == 0 && down == 0) {
        return Vec::new();
    }
    (-9..=9)
        .map(|delta| match delta {
            0 => 0,
            -1 => up,
            1 => down,
            n if n < 0 && up != 0 => register(n),
            n if n > 0 && down != 0 => register(n),
            _ => 0,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::grants;

    #[test]
    fn wheel_slots_only_register_available_multi_row_directions() {
        for (up, down) in [(7, 8), (7, 0), (0, 8)] {
            let mut registered = Vec::new();
            let slots = grants(true, up, down, |delta| {
                registered.push(delta);
                10 + registered.len() as u32
            });
            assert_eq!(slots.len(), 19);
            assert_eq!(&slots[8..=10], &[up, 0, down]);
            let mut count = 0;
            for (index, &slot) in slots.iter().enumerate() {
                let delta = index as isize - 9;
                if delta.abs() <= 1 {
                    continue;
                }
                if (delta < 0 && up == 0) || (delta > 0 && down == 0) {
                    assert_eq!(slot, 0);
                } else {
                    assert!(slot > 10);
                    assert_eq!(registered[slot as usize - 11], delta);
                    count += 1;
                }
            }
            assert_eq!(registered.len(), count);
        }
        for (enabled, up, down) in [(false, 7, 8), (true, 0, 0)] {
            assert!(grants(enabled, up, down, |_| panic!("unexpected grant")).is_empty());
        }
    }
}
