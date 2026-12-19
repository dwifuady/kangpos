// Nested folder tree builder for templates (used by the Templates Pane).

use std::collections::{HashMap, HashSet};

use crate::storage::{Template, normalize_folder_path};

#[derive(Debug, Clone)]
pub struct FolderNode {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub templates: Vec<Template>,
    pub children: Vec<FolderNode>,
    pub total: usize,
}

pub fn folder_parent(path: &str) -> String {
    let normalized = normalize_folder_path(path);
    let mut segs: Vec<&str> = normalized.split(" / ").filter(|s| !s.is_empty()).collect();
    segs.pop();
    segs.join(" / ")
}

pub fn folder_name(path: &str) -> String {
    let normalized = normalize_folder_path(path);
    normalized
        .split(" / ")
        .filter(|s| !s.is_empty())
        .last()
        .unwrap_or("")
        .to_string()
}

pub fn is_same_or_inside_folder(path: &str, parent: &str) -> bool {
    if path.is_empty() || parent.is_empty() {
        return false;
    }
    path == parent || path.starts_with(&format!("{parent} / "))
}

fn add_path_with_ancestors(raw: &str, seen: &mut HashSet<String>, order: &mut Vec<String>) {
    let path = normalize_folder_path(raw);
    if path.is_empty() || seen.contains(&path) {
        return;
    }
    let parent = {
        let mut segs: Vec<&str> = path.split(" / ").filter(|s| !s.is_empty()).collect();
        segs.pop();
        segs.join(" / ")
    };
    if !parent.is_empty() {
        add_path_with_ancestors(&parent, seen, order);
    }
    seen.insert(path.clone());
    order.push(path);
}

fn sort_templates(templates: &mut [Template]) {
    templates.sort_by(|a, b| {
        a.sort_order.cmp(&b.sort_order).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
}

fn compute_totals(node: &mut FolderNode) -> usize {
    sort_templates(&mut node.templates);
    let child_total: usize = node.children.iter_mut().map(compute_totals).sum();
    node.total = node.templates.len() + child_total;
    node.total
}

/// Build the nested folder tree plus a trailing root bucket (`path == ""`) if
/// any templates have no folder.
pub fn build_folder_tree(
    templates: &[Template],
    folder_order: &[String],
) -> (Vec<FolderNode>, Vec<Template>) {
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    for path in folder_order {
        add_path_with_ancestors(path, &mut seen, &mut order);
    }
    for t in templates {
        add_path_with_ancestors(&t.folder, &mut seen, &mut order);
    }

    let mut direct_templates: HashMap<String, Vec<Template>> = HashMap::new();
    let mut loose = Vec::new();
    for t in templates {
        let path = normalize_folder_path(&t.folder);
        if path.is_empty() {
            loose.push(t.clone());
        } else {
            direct_templates.entry(path).or_default().push(t.clone());
        }
    }
    sort_templates(&mut loose);

    let mut child_paths: HashMap<String, Vec<String>> = HashMap::new();
    let mut root_paths = Vec::new();
    for path in &order {
        let mut segs: Vec<&str> = path.split(" / ").filter(|s| !s.is_empty()).collect();
        segs.pop();
        let parent = segs.join(" / ");
        if parent.is_empty() {
            root_paths.push(path.clone());
        } else {
            child_paths.entry(parent).or_default().push(path.clone());
        }
    }

    fn build_node(
        path: &str,
        depth: usize,
        child_paths: &HashMap<String, Vec<String>>,
        direct_templates: &mut HashMap<String, Vec<Template>>,
    ) -> FolderNode {
        let children = child_paths
            .get(path)
            .map(|kids| {
                kids.iter()
                    .map(|k| build_node(k, depth + 1, child_paths, direct_templates))
                    .collect()
            })
            .unwrap_or_default();
        let templates = direct_templates.remove(path).unwrap_or_default();
        let mut node = FolderNode {
            path: path.to_string(),
            name: folder_name(path),
            depth,
            templates,
            children,
            total: 0,
        };
        compute_totals(&mut node);
        node
    }

    let roots = root_paths
        .iter()
        .map(|p| build_node(p, 0, &child_paths, &mut direct_templates))
        .collect();
    (roots, loose)
}
