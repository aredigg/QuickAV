//! Who may see locked media (decision Q-PIN-2): the access level every view takes.

use std::borrow::Cow;

/// The access level of a request.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    /// Everything, including PIN-locked media (a client that entered the PIN, the admin
    /// tool, or a server without a PIN).
    Full,
    /// Locked media is invisible: not listed, counted, searchable or retrievable.
    Restricted,
}

/// The condition every view uses for visible rows; [`restrict`] extends it.
const VISIBLE: &str = "hidden = 0";

/// Adapts a view query to the access level: in [`Access::Restricted`], each
/// `[alias.]hidden = 0` condition gets `AND +[alias.]locked = 0` added, with the same table
/// alias. The `+` keeps SQLite from searching by the index on `locked`, which finds nearly
/// every item. Queries without the condition are returned unchanged.
#[must_use]
pub(crate) fn restrict(sql: &str, access: Access) -> Cow<'_, str> {
    if access == Access::Full || !sql.contains(VISIBLE) {
        return Cow::Borrowed(sql);
    }
    let mut out = String::with_capacity(sql.len() + 64);
    let mut rest = sql;
    while let Some(index) = rest.find(VISIBLE) {
        let before = &rest[..index];
        let alias = before.strip_suffix('.').map_or("", |head| {
            let start = head
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map_or(0, |p| p + 1);
            &before[start..]
        });
        out.push_str(before);
        out.push_str(VISIBLE);
        out.push_str(" AND +");
        out.push_str(alias);
        out.push_str("locked = 0");
        rest = &rest[index + VISIBLE.len()..];
    }
    out.push_str(rest);
    Cow::Owned(out)
}

/// Unit tests for query restriction.
#[cfg(test)]
mod tests {
    use super::{Access, restrict};

    /// Conditions with and without table aliases are extended; full access is untouched.
    #[test]
    fn restricts_with_aliases() {
        let sql = "SELECT * FROM items WHERE hidden = 0 AND (SELECT 1 FROM items i2 WHERE i2.hidden = 0) AND items.hidden = 0";
        assert_eq!(
            restrict(sql, Access::Restricted),
            "SELECT * FROM items WHERE hidden = 0 AND +locked = 0 AND (SELECT 1 FROM items i2 WHERE i2.hidden = 0 AND +i2.locked = 0) AND items.hidden = 0 AND +items.locked = 0"
        );
        assert_eq!(restrict(sql, Access::Full), sql);
        assert_eq!(restrict("SELECT 1", Access::Restricted), "SELECT 1");
    }
}
