#[derive(Debug, PartialEq, Eq)]
pub struct Splice {
    pub position: usize,
    pub removed: usize,
    pub added: std::ops::Range<usize>,
}

pub fn splice<T: PartialEq>(old: &[T], new: &[T]) -> Option<Splice> {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let max_suffix = old.len().min(new.len()) - prefix;
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    let removed = old.len() - prefix - suffix;
    let added = prefix..new.len() - suffix;
    if removed == 0 && added.is_empty() {
        return None;
    }
    Some(Splice {
        position: prefix,
        removed,
        added,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(position: usize, removed: usize, added: std::ops::Range<usize>) -> Option<Splice> {
        Some(Splice {
            position,
            removed,
            added,
        })
    }

    #[test]
    fn equal_lists_need_nothing() {
        assert_eq!(splice(&[1, 2, 3], &[1, 2, 3]), None);
        assert_eq!(splice::<u8>(&[], &[]), None);
    }

    #[test]
    fn appends_and_inserts() {
        assert_eq!(splice(&[1, 2], &[1, 2, 3, 4]), s(2, 0, 2..4));
        assert_eq!(splice(&[1, 2], &[1, 9, 2]), s(1, 0, 1..2));
        assert_eq!(splice(&[], &[1, 2]), s(0, 0, 0..2));
    }

    #[test]
    fn removals_and_moves() {
        assert_eq!(splice(&[1, 2, 3], &[1, 3]), s(1, 1, 1..1));
        assert_eq!(splice(&[1, 2, 3], &[]), s(0, 3, 0..0));
        assert_eq!(splice(&[1, 2, 3, 4], &[1, 3, 2, 4]), s(1, 2, 1..3));
        assert_eq!(splice(&[1, 1], &[1]), s(1, 1, 1..1));
    }
}
