//! MC-488: what changed between two JSON values, as a patch small enough for a body journal line.
//!
//! A running request's diagram run changes at every save of its pane (a block more, a step done, the usage counted) and was
//! journalled whole (100 to 250 KB a line), which filled the journal in a few blocks and rewrote the pane's body file (megabytes)
//! about every 6 blocks. Its patch is about the block added. A patch names, member by member and item by item, only what changed:
//!
//! - `{"set": value}`: the value whole (a scalar, or a value of another shape);
//! - `{"fields": {name: patch, ...}, "removed": [name, ...]}`: an object's changed members (a new member is a `set`) and its gone
//!   ones;
//! - `{"len": n, "drop": k, "items": [{"at": i, ...patch}, ...], "push": [value, ...]}`: an array of `n` items (checked on
//!   replay) whose first `k` are gone, whose items then at `i` changed, and that ends with `push`.
//!
//! An array is matched from its front: its first item is looked for among the earlier array's, by its `id` (or `key`) member when
//! both items are objects that have one, else by its whole value. A change that is not "some gone from the front, some changed in
//! place, some added after" (an item gone from the middle or the end, the order changed) sets the array whole.

use serde_json::Value;

use crate::json::{self, JsonOut, Obj, R};

#[derive(Debug, Clone, PartialEq)]
pub enum ValuePatch {
    Set(Value),
    Fields { changed: Vec<(String, ValuePatch)>, removed: Vec<String> },
    Items { len: usize, drop: usize, changed: Vec<(usize, ValuePatch)>, push: Vec<Value> },
}

/// The patch from `before` to `after`; None when they are equal.
pub fn diff(before: &Value, after: &Value) -> Option<ValuePatch> {
    if before == after {
        return None;
    }
    Some(match (before, after) {
        (Value::Object(was), Value::Object(now)) => ValuePatch::Fields {
            changed: now
                .iter()
                .filter_map(|(name, value)| match was.get(name) {
                    Some(old) => diff(old, value).map(|patch| (name.clone(), patch)),
                    None => Some((name.clone(), ValuePatch::Set(value.clone()))),
                })
                .collect(),
            removed: was.keys().filter(|name| !now.contains_key(*name)).cloned().collect(),
        },
        (Value::Array(was), Value::Array(now)) => items(was, now).unwrap_or_else(|| ValuePatch::Set(after.clone())),
        _ => ValuePatch::Set(after.clone()),
    })
}

/// The id an array item is found by: its `id` or `key` member when it is an object holding one.
fn identity(item: &Value) -> Option<&str> {
    let o = item.as_object()?;
    o.get("id").or_else(|| o.get("key")).and_then(Value::as_str)
}

fn same_item(a: &Value, b: &Value) -> bool {
    match (identity(a), identity(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

fn items(was: &[Value], now: &[Value]) -> Option<ValuePatch> {
    let drop = match (was.first(), now.first()) {
        (Some(first), Some(head)) if !same_item(first, head) => was.iter().position(|item| same_item(item, head))?,
        _ => 0,
    };
    let kept = &was[drop..];
    if now.len() < kept.len() {
        return None;
    }
    let changed = kept.iter().zip(now).enumerate().filter_map(|(at, (old, new))| diff(old, new).map(|patch| (at, patch))).collect();
    Some(ValuePatch::Items { len: was.len(), drop, changed, push: now[kept.len()..].to_vec() })
}

/// Why a patch did not fit the value it was laid over (the value is then not the one the patch was made from).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch;

impl ValuePatch {
    /// Lays the patch over `value`, which must be what it was made from: an array of another length, a changed member or item the
    /// value does not hold, fails (the value may then be half patched).
    pub fn apply(&self, value: &mut Value) -> Result<(), Mismatch> {
        match self {
            ValuePatch::Set(now) => *value = now.clone(),
            ValuePatch::Fields { changed, removed } => {
                let Value::Object(map) = value else { return Err(Mismatch) };
                for (name, patch) in changed {
                    match (patch, map.get_mut(name)) {
                        (ValuePatch::Set(now), _) => {
                            map.insert(name.clone(), now.clone());
                        }
                        (patch, Some(member)) => patch.apply(member)?,
                        (_, None) => return Err(Mismatch),
                    }
                }
                for name in removed {
                    map.shift_remove(name);
                }
            }
            ValuePatch::Items { len, drop, changed, push } => {
                let Value::Array(list) = value else { return Err(Mismatch) };
                if list.len() != *len || *drop > *len {
                    return Err(Mismatch);
                }
                list.drain(..*drop);
                for (at, patch) in changed {
                    patch.apply(list.get_mut(*at).ok_or(Mismatch)?)?;
                }
                list.extend(push.iter().cloned());
            }
        }
        Ok(())
    }

    /// Read as [`ValuePatch::write`] writes it.
    pub fn read(value: &Value) -> R<ValuePatch> {
        let o = Obj::of(value, "a value patch")?;
        if let Some(now) = o.get("set") {
            return Ok(ValuePatch::Set(now.clone()));
        }
        if let Some(fields) = o.get("fields") {
            let Value::Object(fields) = fields else { return json::fail("value patch fields are not an object") };
            let changed = fields.iter().map(|(name, patch)| Ok((name.clone(), ValuePatch::read(patch)?))).collect::<R<_>>()?;
            let removed = match o.get("removed") {
                None => vec![],
                Some(Value::Array(names)) => names
                    .iter()
                    .map(|name| name.as_str().map(str::to_string).ok_or_else(|| json::ReadError("a removed member without a name".into())))
                    .collect::<R<_>>()?,
                Some(_) => return json::fail("value patch removed is not a list"),
            };
            return Ok(ValuePatch::Fields { changed, removed });
        }
        let count = |name: &str| o.get(name).and_then(json::as_integer).and_then(|n| usize::try_from(n).ok());
        let len = count("len").ok_or_else(|| json::ReadError("a value patch without len".into()))?;
        let drop = count("drop").unwrap_or(0);
        let changed = match o.get("items") {
            None => vec![],
            Some(Value::Array(list)) => list
                .iter()
                .map(|item| {
                    let at = item
                        .get("at")
                        .and_then(json::as_integer)
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or_else(|| json::ReadError("a patched item without at".into()))?;
                    Ok((at, ValuePatch::read(item)?))
                })
                .collect::<R<_>>()?,
            Some(_) => return json::fail("value patch items are not a list"),
        };
        let push = match o.get("push") {
            None => vec![],
            Some(Value::Array(list)) => list.clone(),
            Some(_) => return json::fail("value patch push is not a list"),
        };
        Ok(ValuePatch::Items { len, drop, changed, push })
    }

    pub fn write(&self, out: &mut JsonOut) {
        out.begin_object();
        self.write_members(out);
        out.end_object();
    }

    fn write_members(&self, out: &mut JsonOut) {
        match self {
            ValuePatch::Set(now) => {
                out.name("set");
                out.value(now);
            }
            ValuePatch::Fields { changed, removed } => {
                out.name("fields");
                out.begin_object();
                for (name, patch) in changed {
                    out.name(name);
                    patch.write(out);
                }
                out.end_object();
                if !removed.is_empty() {
                    out.prop_strings("removed", Some(removed));
                }
            }
            ValuePatch::Items { len, drop, changed, push } => {
                out.prop_int("len", *len as i64);
                if *drop > 0 {
                    out.prop_int("drop", *drop as i64);
                }
                if !changed.is_empty() {
                    out.name("items");
                    out.begin_array();
                    for (at, patch) in changed {
                        out.begin_object();
                        out.prop_int("at", *at as i64);
                        patch.write_members(out);
                        out.end_object();
                    }
                    out.end_array();
                }
                if !push.is_empty() {
                    out.name("push");
                    out.begin_array();
                    for value in push {
                        out.value(value);
                    }
                    out.end_array();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(before: Value, after: Value) -> ValuePatch {
        let patch = diff(&before, &after).expect("a change");
        let mut out = JsonOut::new();
        patch.write(&mut out);
        let read = ValuePatch::read(&serde_json::from_str(&out.finish()).unwrap()).unwrap();
        assert_eq!(read, patch);
        let mut value = before;
        read.apply(&mut value).unwrap();
        assert_eq!(value, after);
        patch
    }

    #[test]
    fn a_patch_lays_the_change_over_the_value_it_was_made_from() {
        let before = json!({"id": "r", "status": "running", "usage": {"in": 1, "out": 2}, "gone": true,
            "rootEntries": [{"id": "a", "text": "A"}, {"id": "b", "text": "B"}, {"id": "c", "text": "C"}]});
        let after = json!({"id": "r", "status": "completed", "usage": {"in": 1, "out": 3}, "new": [1],
            "rootEntries": [{"id": "b", "text": "B"}, {"id": "c", "text": "C!"}, {"id": "d", "text": "D"}]});
        let patch = round_trip(before, after);
        let ValuePatch::Fields { changed, removed } = &patch else { panic!("{patch:?}") };
        assert_eq!(removed, &["gone".to_string()]);
        let entries = &changed.iter().find(|(name, _)| name == "rootEntries").unwrap().1;
        assert_eq!(
            entries,
            &ValuePatch::Items {
                len: 3,
                drop: 1,
                changed: vec![(1, ValuePatch::Fields { changed: vec![("text".into(), ValuePatch::Set(json!("C!")))], removed: vec![] })],
                push: vec![json!({"id": "d", "text": "D"})],
            }
        );
    }

    #[test]
    fn an_array_changed_other_than_at_its_ends_is_set_whole() {
        let patch = round_trip(json!([{"id": "a"}, {"id": "b"}, {"id": "c"}]), json!([{"id": "a"}, {"id": "c"}]));
        assert!(matches!(patch, ValuePatch::Set(_)));
        let patch = round_trip(json!([1, 2, 3]), json!([9, 1]));
        assert!(matches!(patch, ValuePatch::Set(_)));
        // Items without ids are found by their value.
        let patch = round_trip(json!([1, 2, 3]), json!([2, 3, 4]));
        assert_eq!(patch, ValuePatch::Items { len: 3, drop: 1, changed: vec![], push: vec![json!(4)] });
        round_trip(json!({"a": [1]}), json!({"a": "now a text"}));
    }

    #[test]
    fn a_patch_over_another_value_fails() {
        let patch = diff(&json!({"list": [1, 2]}), &json!({"list": [1, 2, 3]})).unwrap();
        let mut other = json!({"list": [1, 2, 9, 9]});
        assert_eq!(patch.apply(&mut other), Err(Mismatch));
        let patch = diff(&json!({"o": {"x": 1}}), &json!({"o": {"x": 2}})).unwrap();
        assert_eq!(patch.apply(&mut json!({"p": 1})), Err(Mismatch));
        assert_eq!(patch.apply(&mut json!({"o": [1]})), Err(Mismatch));
    }
}
