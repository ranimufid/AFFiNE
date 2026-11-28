//! Edgeless canvas clipboard paste for BlockSuite surface snapshots (including Web
//! double-encoded LZ-String `data-blocksuite-snapshot` HTML with `blocksuite/surface`,
//! `mindmap` trees, child `shape`s, `group`s, `connector`s, and `note` blocks) in one
//! atomic undo step and one room sync update.

use std::collections::HashMap;

use blocksuite_playground_doc::{fractional_index::generate_key_between, session::PageDocSession};
use serde_json::{Map, Value};
use ui::{Context, Window};
use y_octo::{Any, SessionValue, TextDeltaOp, TextInsert};

use crate::PlaygroundView;

const PASTE_OFFSET: f64 = 24.0;

struct PastedNote {
    xywh: Option<String>,
    child_texts: Vec<String>,
}

impl PlaygroundView {
    /// Paste BlockSuite surface elements (`mindmap`, `shape`, `group`, `connector`, `text`)
    /// or `note` blocks from the clipboard into the current Edgeless canvas in one atomic
    /// undo step, remapping globally unique IDs, continuing fractional indices after the
    /// current canvas maximum, and offsetting coordinates by `(+24, +24)`.
    pub(crate) fn paste_edgeless_clipboard_item(
        &mut self,
        item: &ui::ClipboardItem,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(payload) = extract_edgeless_payload_from_item(item) else {
            return false;
        };
        let mut surface_elems = Vec::new();
        let mut note_blocks = Vec::new();
        if !collect_edgeless_items(&payload, &mut surface_elems, &mut note_blocks) {
            return false;
        }
        if surface_elems.is_empty() && note_blocks.is_empty() {
            return false;
        }
        if !surface_elems.iter().all(validate_surface_element) {
            return false;
        }

        let now_ms = self.now_ms(cx) as u64;
        let Some(page_id) = self.page_id.clone() else {
            return false;
        };
        let mut prev_index = self.snapshot.as_deref().and_then(super::max_spatial_index);

        // Allocate globally unique IDs via `fresh_block_id()` so back-to-back pastes in the
        // same millisecond or across replicas never collide or overwrite existing elements.
        let mut id_map: HashMap<String, String> = HashMap::new();
        let mut assigned_ids: Vec<String> = Vec::with_capacity(surface_elems.len());
        for elem in &surface_elems {
            let new_id = self.fresh_block_id();
            if let Some(old_id) = elem.get("id").and_then(Value::as_str)
                && !old_id.is_empty()
            {
                id_map.insert(old_id.to_string(), new_id.clone());
            }
            assigned_ids.push(new_id);
        }

        let mut remapped_elems: Vec<(String, Vec<(String, SessionValue)>)> =
            Vec::with_capacity(surface_elems.len());
        for (i, (elem, new_id)) in surface_elems.iter().zip(assigned_ids).enumerate() {
            let next_idx = generate_key_between(prev_index.as_deref(), None)
                .unwrap_or_else(|_| format!("z{i}"));
            prev_index = Some(next_idx.clone());
            let entries = remap_surface_element(elem, &new_id, &next_idx, &id_map);
            remapped_elems.push((new_id, entries));
        }

        let mut prepared_notes: Vec<(String, Option<String>, Vec<(String, String)>)> =
            Vec::with_capacity(note_blocks.len());
        for note in note_blocks {
            let note_id = self.fresh_block_id();
            let shifted_xywh = note.xywh.as_deref().map(offset_xywh_str);
            let mut children = Vec::with_capacity(note.child_texts.len());
            for text in note.child_texts {
                children.push((self.fresh_block_id(), text));
            }
            prepared_notes.push((note_id, shifted_xywh, children));
        }

        let new_surface_id = (!remapped_elems.is_empty()).then(|| self.fresh_block_id());
        let Some(page) = self.state.workspace.page_mut(&page_id) else {
            return false;
        };
        let Ok(commit) =
            page.paste_edgeless_batch(remapped_elems, new_surface_id, prepared_notes, now_ms)
        else {
            return false;
        };
        if let Some(commit) = commit {
            self.send_page_update(&page_id, commit.update);
        }
        self.refresh_document();
        cx.notify();
        true
    }
}

fn extract_edgeless_payload_from_item(item: &ui::ClipboardItem) -> Option<Value> {
    if let Some(meta_str) = item.metadata()
        && let Ok(meta) = serde_json::from_str::<Value>(meta_str)
    {
        for mime in [
            "blocksuite/surface",
            crate::clipboard::SNAPSHOT_MIME,
            "BLOCKSUITE/SNAPSHOT",
        ] {
            if let Some(v) = meta.get(mime)
                && let Some(parsed) = parse_json_or_lz_value(v)
            {
                return Some(parsed);
            }
        }
        if let Some(html) = meta.get("text/html").and_then(Value::as_str)
            && let Some(parsed) = extract_from_html_snapshot(html)
        {
            return Some(parsed);
        }
    }
    let raw = item.text()?;
    extract_from_html_snapshot(&raw).or_else(|| {
        let trimmed = raw.trim();
        let parsed = (trimmed.starts_with('{') || trimmed.starts_with('['))
            .then(|| serde_json::from_str::<Value>(trimmed).ok())
            .flatten()?;
        is_explicit_blocksuite_envelope(&parsed).then_some(parsed)
    })
}

fn is_explicit_blocksuite_envelope(val: &Value) -> bool {
    match val {
        Value::Object(obj) => {
            obj.contains_key("blocksuite/surface")
                || obj.contains_key("BLOCKSUITE/SNAPSHOT")
                || obj.contains_key("surfaceElements")
                || matches!(
                    obj.get("flavour").and_then(Value::as_str),
                    Some("affine:surface" | "affine:note")
                )
        }
        Value::Array(items) => {
            !items.is_empty() && items.iter().all(is_explicit_blocksuite_envelope)
        }
        _ => false,
    }
}

fn validate_surface_element(elem: &Map<String, Value>) -> bool {
    let Some(ty) = elem.get("type").and_then(Value::as_str) else {
        return false;
    };
    let valid_xywh = |v: &Value| v.as_str().is_some_and(|s| super::parse_xywh(s).is_some());
    match ty {
        "shape" | "frame" | "text" | "highlighter" => elem.get("xywh").is_some_and(valid_xywh),
        "connector" => {
            elem.get("xywh").is_none_or(valid_xywh)
                && elem.get("source").is_none_or(Value::is_object)
                && elem.get("target").is_none_or(Value::is_object)
        }
        "brush" => elem.get("xywh").is_none_or(valid_xywh),
        "group" | "mindmap" => {
            elem.get("xywh").is_none_or(valid_xywh)
                && elem.get("children").is_none_or(Value::is_object)
        }
        _ => false,
    }
}

fn extract_from_html_snapshot(raw: &str) -> Option<Value> {
    let idx = raw.find("data-blocksuite-snapshot=")?;
    let rest = &raw[idx + "data-blocksuite-snapshot=".len()..];
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &rest[1..];
    let end = inner.find(quote)?;
    let attr = &inner[..end];
    // 1. Web BlockSuite encodes `data-blocksuite-snapshot` with LZ-String URI compression.
    if let Some(decoded) = crate::clipboard::decode_html_snapshot(attr)
        && let Ok(v) = serde_json::from_str::<Value>(&decoded)
    {
        return Some(v);
    }
    // 2. Fallback for plain HTML-entity-escaped JSON snapshots.
    let unescaped = crate::clipboard::sanitize::decode_html_entities(attr);
    serde_json::from_str::<Value>(&unescaped).ok()
}

fn parse_json_or_lz_value(v: &Value) -> Option<Value> {
    match v {
        Value::String(s) => serde_json::from_str::<Value>(s).ok().or_else(|| {
            crate::clipboard::decode_html_snapshot(s)
                .and_then(|d| serde_json::from_str::<Value>(&d).ok())
        }),
        Value::Object(_) | Value::Array(_) => Some(v.clone()),
        _ => None,
    }
}

fn collect_edgeless_items(
    root: &Value,
    surface_out: &mut Vec<Map<String, Value>>,
    notes_out: &mut Vec<PastedNote>,
) -> bool {
    match root {
        Value::Array(items) => {
            for item in items {
                if !collect_edgeless_items(item, surface_out, notes_out) {
                    return false;
                }
            }
            true
        }
        Value::Object(obj) => {
            // Unwrap outer MIME dictionary keys produced by Web BlockSuite clipboard:
            // `{"blocksuite/surface": "<JSON string>", "BLOCKSUITE/SNAPSHOT": "<JSON string>"}`.
            let mut unwrapped_envelope = false;
            for key in ["blocksuite/surface", "BLOCKSUITE/SNAPSHOT", "snapshot"] {
                if let Some(inner) = obj.get(key)
                    && let Some(parsed) = parse_json_or_lz_value(inner)
                {
                    unwrapped_envelope = true;
                    if !collect_edgeless_items(&parsed, surface_out, notes_out) {
                        return false;
                    }
                }
            }
            if unwrapped_envelope {
                return true;
            }

            // Direct surface element object (`{ id, type: "mindmap" | "shape" | ... }`).
            if obj.get("flavour").is_none() && obj.get("type").and_then(Value::as_str).is_some() {
                surface_out.push(obj.clone());
                return true;
            }

            // BlockSuite block node (`affine:surface` or `affine:note`).
            if let Some(flavour) = obj.get("flavour").and_then(Value::as_str) {
                if flavour == "affine:surface" {
                    if let Some(el_val) = obj
                        .get("props")
                        .and_then(|p| p.get("elements"))
                        .and_then(|e| e.get("value").or(Some(e)))
                    {
                        return push_surface_elements_collection(el_val, surface_out);
                    }
                    return true;
                }
                if flavour == "affine:note" {
                    let xywh = obj
                        .get("props")
                        .and_then(|p| p.get("xywh"))
                        .and_then(Value::as_str)
                        .map(String::from);
                    let mut child_texts = Vec::new();
                    if let Some(children) = obj.get("children").and_then(Value::as_array) {
                        collect_note_child_texts(children, &mut child_texts);
                    }
                    notes_out.push(PastedNote { xywh, child_texts });
                    return true;
                }
            }

            // Container object holding `surfaceElements`, `elements`, `blocks`, `content`, or `children`.
            if let Some(elems) = obj.get("surfaceElements").or_else(|| obj.get("elements"))
                && !push_surface_elements_collection(elems, surface_out)
            {
                return false;
            }
            for list_key in ["blocks", "content", "children"] {
                if let Some(arr) = obj.get(list_key).and_then(Value::as_array) {
                    for item in arr {
                        if !collect_edgeless_items(item, surface_out, notes_out) {
                            return false;
                        }
                    }
                }
            }
            true
        }
        _ => true,
    }
}

fn collect_note_child_texts(children: &[Value], out: &mut Vec<String>) {
    for child in children {
        if let Some(text) = extract_block_plain_text(child) {
            out.push(text);
        }
        if let Some(nested) = child.get("children").and_then(Value::as_array) {
            collect_note_child_texts(nested, out);
        }
    }
}

fn push_surface_elements_collection(val: &Value, out: &mut Vec<Map<String, Value>>) -> bool {
    if let Some(arr) = val.as_array() {
        for item in arr {
            let Some(m) = item.as_object() else {
                return false;
            };
            out.push(m.clone());
        }
        true
    } else if let Some(map) = val.as_object() {
        if let Some(inner) = map.get("value")
            && (inner.is_object() || inner.is_array())
        {
            return push_surface_elements_collection(inner, out);
        }
        for (k, v) in map {
            let Some(mut m) = v.as_object().cloned() else {
                return false;
            };
            m.entry("id".to_string())
                .or_insert_with(|| Value::String(k.clone()));
            out.push(m);
        }
        true
    } else {
        false
    }
}

fn extract_block_plain_text(block: &Value) -> Option<String> {
    let text_prop = block.get("props")?.get("text")?;
    if let Some(s) = text_prop.as_str() {
        return Some(s.to_string());
    }
    let delta = text_prop.get("delta")?.as_array()?;
    let mut out = String::new();
    for op in delta {
        if let Some(s) = op.get("insert").and_then(Value::as_str) {
            out.push_str(s);
        }
    }
    Some(out)
}

fn offset_xywh_str(raw: &str) -> String {
    match super::parse_xywh(raw) {
        Some(r) => PageDocSession::format_xywh([
            f64::from(r.x) + PASTE_OFFSET,
            f64::from(r.y) + PASTE_OFFSET,
            f64::from(r.w),
            f64::from(r.h),
        ]),
        None => raw.to_string(),
    }
}

fn remap_surface_element(
    elem: &Map<String, Value>,
    new_id: &str,
    new_index: &str,
    id_map: &HashMap<String, String>,
) -> Vec<(String, SessionValue)> {
    let elem_type = elem.get("type").and_then(Value::as_str).unwrap_or("");
    let mut entries = Vec::new();
    for (k, v) in elem {
        match k.as_str() {
            "id" => entries.push((
                "id".to_string(),
                SessionValue::Any(Any::String(new_id.to_string())),
            )),
            "index" => entries.push((
                "index".to_string(),
                SessionValue::Any(Any::String(new_index.to_string())),
            )),
            "xywh" => {
                let shifted = v.as_str().map(offset_xywh_str).unwrap_or_default();
                entries.push(("xywh".to_string(), SessionValue::Any(Any::String(shifted))));
            }
            "children" if elem_type == "mindmap" => {
                entries.push(("children".to_string(), remap_mindmap_children(v, id_map)));
            }
            "children" if elem_type == "group" => {
                entries.push(("children".to_string(), remap_group_children(v, id_map)));
            }
            "source" | "target" if elem_type == "connector" => {
                entries.push((k.clone(), remap_connector_endpoint(v, id_map)));
            }
            _ => {
                entries.push((k.clone(), json_to_session_value(v)));
            }
        }
    }
    if !elem.contains_key("id") {
        entries.push((
            "id".to_string(),
            SessionValue::Any(Any::String(new_id.to_string())),
        ));
    }
    if !elem.contains_key("index") {
        entries.push((
            "index".to_string(),
            SessionValue::Any(Any::String(new_index.to_string())),
        ));
    }
    entries
}

fn remap_mindmap_children(val: &Value, id_map: &HashMap<String, String>) -> SessionValue {
    let inner = val
        .as_object()
        .and_then(|o| o.get("value").and_then(Value::as_object).or(Some(o)));
    let Some(map) = inner else {
        return json_to_session_value(val);
    };
    let mut remapped: Vec<(String, SessionValue)> = Vec::new();
    for (old_child_id, entry_val) in map {
        let new_child_id = id_map
            .get(old_child_id)
            .cloned()
            .unwrap_or_else(|| old_child_id.clone());
        let entry_session = if let Some(entry_obj) = entry_val.as_object() {
            let mut fields = Vec::new();
            for (fk, fv) in entry_obj {
                if fk == "parent" {
                    let remapped_parent = fv
                        .as_str()
                        .and_then(|p| id_map.get(p).cloned().or_else(|| Some(p.to_string())));
                    fields.push((
                        "parent".to_string(),
                        SessionValue::Any(remapped_parent.map_or(Any::Null, Any::String)),
                    ));
                } else {
                    fields.push((fk.clone(), json_to_session_value(fv)));
                }
            }
            SessionValue::Map(fields)
        } else {
            json_to_session_value(entry_val)
        };
        remapped.push((new_child_id, entry_session));
    }
    SessionValue::Map(remapped)
}

fn remap_group_children(val: &Value, id_map: &HashMap<String, String>) -> SessionValue {
    let inner = val
        .as_object()
        .and_then(|o| o.get("value").and_then(Value::as_object).or(Some(o)));
    let Some(map) = inner else {
        return json_to_session_value(val);
    };
    let mut remapped: Vec<(String, SessionValue)> = Vec::new();
    for (old_id, v) in map {
        let new_id = id_map
            .get(old_id)
            .cloned()
            .unwrap_or_else(|| old_id.clone());
        remapped.push((new_id, json_to_session_value(v)));
    }
    SessionValue::Map(vec![
        (
            "type".to_string(),
            SessionValue::Any(Any::String("$blocksuite:internal:native$".to_string())),
        ),
        ("isFireFox".to_string(), SessionValue::Any(Any::False)),
        ("value".to_string(), SessionValue::Map(remapped)),
    ])
}

fn remap_connector_endpoint(val: &Value, id_map: &HashMap<String, String>) -> SessionValue {
    let Some(obj) = val.as_object() else {
        return json_to_session_value(val);
    };
    let mut out = HashMap::new();
    for (k, v) in obj {
        if k == "id"
            && let Some(old_id) = v.as_str()
            && let Some(new_id) = id_map.get(old_id)
        {
            out.insert(k.clone(), Any::String(new_id.clone()));
            continue;
        }
        out.insert(k.clone(), json_to_any(v));
    }
    SessionValue::Any(Any::Object(Box::new(out.into_iter().collect())))
}

fn json_to_session_value(v: &Value) -> SessionValue {
    match v {
        Value::Object(map) => {
            // Preserve `{ delta: [...] }` rich-text formatting attributes (bold/italic/code/color/link).
            if let Some(delta) = map.get("delta").and_then(Value::as_array) {
                let mut ops = Vec::with_capacity(delta.len());
                for op in delta {
                    if let Some(s) = op.get("insert").and_then(Value::as_str) {
                        let format = op
                            .get("attributes")
                            .and_then(Value::as_object)
                            .map(|attrs| {
                                attrs
                                    .iter()
                                    .map(|(ak, av)| (ak.clone(), json_to_any(av)))
                                    .collect()
                            });
                        ops.push(TextDeltaOp::Insert {
                            insert: TextInsert::Text(s.to_string()),
                            format,
                        });
                    }
                }
                return SessionValue::Text(ops);
            }
            SessionValue::Map(
                map.iter()
                    .map(|(k, val)| (k.clone(), json_to_session_value(val)))
                    .collect(),
            )
        }
        _ => SessionValue::Any(json_to_any(v)),
    }
}

fn json_to_any(v: &Value) -> Any {
    match v {
        Value::Null => Any::Null,
        Value::Bool(b) => {
            if *b {
                Any::True
            } else {
                Any::False
            }
        }
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if let Ok(i32_val) = i32::try_from(i) {
                    Any::Integer(i32_val)
                } else {
                    Any::BigInt64(i)
                }
            } else {
                Any::Float64(n.as_f64().unwrap_or(0.0).into())
            }
        }
        Value::String(s) => Any::String(s.clone()),
        Value::Array(arr) => Any::Array(arr.iter().map(json_to_any).collect()),
        Value::Object(map) => Any::Object(Box::new(
            map.iter()
                .map(|(k, val)| (k.clone(), json_to_any(val)))
                .collect(),
        )),
    }
}
