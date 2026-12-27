use crate::avatar_motion::Motion;
use voyager_contract::avatar_animation::Trigger;

pub(super) fn admit_dock(
    known: &mut String,
    window_epoch: u64,
    request_id: &str,
    expected_epoch: u64,
    motion: &mut Motion,
) -> bool {
    if request_id.is_empty() || request_id == known {
        return false;
    }
    *known = request_id.to_owned();
    if window_epoch != expected_epoch {
        return false;
    }
    motion.trigger(Trigger::Dock);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_new_applied_dock_receipt_in_the_current_window_epoch_starts_the_dock_clip() {
        let directory =
            std::env::temp_dir().join(format!("voyager-dock-receipt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        let pack = crate::avatar_pack::prepare(&directory).unwrap().pack;
        std::fs::remove_dir_all(directory).unwrap();
        let mut motion = Motion::new(pack, false);
        let mut known = String::new();
        let mut started = |known: &mut String, epoch: u64, id: &str, expected: u64| {
            let before = motion.generation;
            let admitted = admit_dock(known, epoch, id, expected, &mut motion);
            assert_eq!(motion.generation != before, admitted);
            admitted
        };
        assert!(!started(&mut known, 3, "", 3));
        assert!(started(&mut known, 3, "first", 3));
        assert!(!started(&mut known, 3, "", 3));
        assert!(!started(&mut known, 3, "first", 3));
        assert!(!started(&mut known, 4, "stale", 3));
        assert!(!started(&mut known, 3, "stale", 4));
        assert!(started(&mut known, 4, "second", 4));
    }
}
