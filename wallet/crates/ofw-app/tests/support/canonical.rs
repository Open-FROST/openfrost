use ofw_ui::{A11yKey, A11ySnapshot, NodeId, NodeIdMap, Relations};
use std::collections::BTreeMap;

// Process-wide allocation order varies with test scheduling. Keep every
// relationship but number nodes in publication order.
pub fn canonical(mut snap: A11ySnapshot) -> String {
    let mut map = NodeIdMap::new();
    let mut ids = BTreeMap::new();
    for node in &snap.nodes {
        ids.insert(
            node.id,
            map.id_for_key(A11yKey::model("snapshot", node.id.raw())),
        );
    }
    let rename = |id: NodeId| ids[&id];
    snap.root = rename(snap.root);
    snap.focus = snap.focus.map(rename);
    snap.active_descendant = snap.active_descendant.map(rename);
    // The fixture describes the current screen independently of how it was reached.
    snap.events.clear();
    snap.revision = 0;
    for node in &mut snap.nodes {
        node.id = rename(node.id);
        node.parent = node.parent.map(rename);
        replace(&mut node.children, &ids);
        relations(&mut node.relations, &ids);
    }
    snap.validate().unwrap();
    compact(&snap.to_json())
}

fn relations(r: &mut Relations, ids: &BTreeMap<NodeId, NodeId>) {
    r.active_descendant = r.active_descendant.map(|id| ids[&id]);
    for v in [
        &mut r.labelled_by,
        &mut r.described_by,
        &mut r.controls,
        &mut r.owns,
        &mut r.flows_to,
        &mut r.headers,
        &mut r.error_message,
        &mut r.details,
    ] {
        replace(v, ids);
    }
}

fn replace(list: &mut [NodeId], ids: &BTreeMap<NodeId, NodeId>) {
    for id in list {
        *id = ids[id];
    }
}

// One node per line keeps the tree diff readable. Strings in the
// serializer have escaped newlines, so only indentation is removed.
fn compact(json: &str) -> String {
    let mut out = String::new();
    for line in json.lines() {
        if line == "    {" || line == "  ]," {
            out.push('\n');
        }
        out.push_str(line.trim());
    }
    out.push('\n');
    out
}
