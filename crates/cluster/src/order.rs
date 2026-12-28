// SPDX-License-Identifier: MPL-2.0

//! Lists that people put in order, such as filters and alarms. Everything in them has a title of its own.

pub trait Titled {
    fn title(&self) -> &str;
    fn set_title(&mut self, title: String);
}

/// Adds to the end and tells where that is. If the title is there already, a number is put behind it.
pub fn add<T: Titled>(list: &mut Vec<T>, mut item: T) -> usize {
    let title = free(list, item.title());
    item.set_title(title);
    list.push(item);
    list.len() - 1
}

/// Puts a copy behind the original and tells where that is.
pub fn copy<T: Titled + Clone>(list: &mut Vec<T>, at: usize) -> Option<usize> {
    let mut item = list.get(at)?.clone();
    item.set_title(free(list, item.title()));
    list.insert(at + 1, item);
    Some(at + 1)
}

pub fn remove<T>(list: &mut Vec<T>, at: usize) -> Option<T> {
    (at < list.len()).then(|| list.remove(at))
}

/// Moves one place towards the beginning and tells where it is now.
pub fn up<T>(list: &mut [T], at: usize) -> usize {
    if at == 0 || at >= list.len() {
        return at;
    }
    list.swap(at, at - 1);
    at - 1
}

/// Moves one place towards the end and tells where it is now.
pub fn down<T>(list: &mut [T], at: usize) -> usize {
    if at + 1 >= list.len() {
        return at;
    }
    list.swap(at, at + 1);
    at + 1
}

/// "X", or "X 2" if that is taken, and so on.
fn free<T: Titled>(list: &[T], title: &str) -> String {
    let taken = |title: &str| list.iter().any(|i| i.title() == title);
    if !taken(title) {
        return title.into();
    }
    let counted = title.rsplit_once(' ').filter(|(name, number)| {
        !name.is_empty()
            && number
                .parse::<usize>()
                .is_ok_and(|n| (2..1000).contains(&n))
    });
    // A band such as "20 m" does not end with a number, but "Band 20" is a title and no count.
    let name = counted.map_or(title, |(name, _)| if taken(name) { name } else { title });
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|t| !taken(t))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Titled for String {
        fn title(&self) -> &str {
            self
        }

        fn set_title(&mut self, title: String) {
            *self = title;
        }
    }

    #[test]
    fn puts_in_order() {
        let mut list = Vec::new();
        for (title, at) in [("A", 0), ("B", 1), ("A", 2)] {
            assert_eq!(add(&mut list, title.to_string()), at);
        }
        assert_eq!(list, ["A", "B", "A 2"]);
        assert_eq!(copy(&mut list, 2), Some(3));
        assert_eq!(copy(&mut list, 0), Some(1));
        assert_eq!(list, ["A", "A 4", "B", "A 2", "A 3"]);
        assert_eq!(up(&mut list, 2), 1);
        assert_eq!(down(&mut list, 3), 4);
        assert_eq!(list, ["A", "B", "A 4", "A 3", "A 2"]);
        assert_eq!((up(&mut list, 0), down(&mut list, 4)), (0, 4));
        assert_eq!((up(&mut list, 9), down(&mut list, 9)), (9, 9));
        assert_eq!(remove(&mut list, 2), Some("A 4".into()));
        assert_eq!((remove(&mut list, 9), copy(&mut list, 9)), (None, None));
        let mut list = vec!["Band 20".to_string()];
        copy(&mut list, 0);
        assert_eq!(list[1], "Band 20 2");
    }
}
