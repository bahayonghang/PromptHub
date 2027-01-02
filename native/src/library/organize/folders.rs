use std::collections::HashMap;

use super::*;
use nsh_core::{DragEvent, DragValue};

struct Dragged(String);

fn siblings(tree: &[Folder], folder: &Folder) -> Vec<usize> {
    let mut indices: Vec<_> = (0..tree.len())
        .filter(|&i| tree[i].parent_id == folder.parent_id)
        .collect();
    indices.sort_unstable_by_key(|&i| (tree[i].sort_order, &tree[i].name, &tree[i].id));
    indices
}

/// Traverse in sibling order. Keeping a stack avoids imposing a recursion
/// limit on imported trees. A reparent chooser omits the entire source branch.
pub(in crate::library) fn hierarchy(
    folders: &[Folder],
    exclude: Option<&str>,
    mut visit: impl FnMut(&Folder, usize, &str),
) {
    let mut groups: HashMap<_, Vec<&Folder>> = HashMap::new();
    for folder in folders {
        groups
            .entry(folder.parent_id.as_deref())
            .or_default()
            .push(folder);
    }
    for group in groups.values_mut() {
        group.sort_unstable_by_key(|f| (f.sort_order, &f.name, &f.id));
    }
    let mut stack = vec![(groups.remove(&None).unwrap_or_default().into_iter(), 0)];
    let mut path = String::new();
    while let Some((siblings, prefix)) = stack.last_mut() {
        let Some(folder) = siblings.next() else {
            stack.pop();
            continue;
        };
        if Some(folder.id.as_str()) == exclude {
            continue;
        }
        path.truncate(*prefix);
        if !path.is_empty() {
            path.push_str(" / ");
        }
        path.push_str(&folder.name);
        visit(folder, stack.len() - 1, &path);
        if let Some(children) = groups.remove(&Some(folder.id.as_str())) {
            stack.push((children.into_iter(), path.len()));
        }
    }
}

impl Request {
    pub(super) fn folder(&self) -> Option<&Folder> {
        match &self.goal {
            Goal::Folder(Some(id)) | Goal::DeleteFolder(id) => {
                self.tree.iter().find(|f| &f.id == id)
            }
            _ => None,
        }
    }

    pub(super) fn folder_change(&self, name: String, parent_id: Option<String>) -> Write {
        let change = match self.folder() {
            Some(folder) => FolderChange::Update(
                folder.id.clone(),
                UpdateFolderInput {
                    name: Some(name),
                    parent_id: Some(parent_id),
                },
            ),
            None => FolderChange::Create(CreateFolderInput {
                name,
                parent_id,
                icon: None,
            }),
        };
        Write::Folder(self.tree.clone(), change)
    }
}

impl Session {
    pub(in crate::library) fn folder_target(
        self: &Rc<Self>,
        row: View,
        folder: Option<&Folder>,
        colors: Palette,
    ) -> View {
        let id = folder.map(|f| f.id.clone());
        let over = signal(false);
        let live = self.clone();
        let row = if let Some(folder) = folder {
            row.drag_value(DragValue::new(Dragged(folder.id.clone())))
                .drag_preview(
                    text(folder.name.clone())
                        .px_2()
                        .py_1()
                        .bg(rgb(colors.sheet))
                        .text_color(rgb(colors.ink))
                        .max_w(px(240.))
                        .truncate(),
                )
        } else {
            row
        };
        row.can_drop(|value: &DragValue| value.downcast_ref::<Dragged>().is_some())
            .on_drag_enter(move |_: &DragEvent| over.set(true))
            .on_drag_leave(move |_: &DragEvent| over.set(false))
            .style_when(over, |s| {
                s.outline(px(2.)).outline_color(rgb(colors.accent))
            })
            .on_drop(move |event: &DragEvent| {
                over.set(false);
                if let Some(Dragged(source)) = event.value.downcast_ref::<Dragged>() {
                    live.drop_folder(source, id.as_deref());
                }
            })
    }

    fn drop_folder(self: &Rc<Self>, source: &str, target: Option<&str>) {
        if Some(source) == target {
            return;
        }
        let Some(mut request) = self.request_organization(
            Goal::Folder(Some(source.to_owned())),
            TargetScope::Batch { origin: None },
            self.search_field,
        ) else {
            return;
        };
        let Some(folder) = request.folder() else {
            return;
        };
        let change = if folder.parent_id.is_none()
            && let Some(id) = target
            && request
                .tree
                .iter()
                .any(|f| f.id == id && f.parent_id.is_none())
        {
            let mut ordered = siblings(&request.tree, folder);
            let from = ordered
                .iter()
                .position(|&i| request.tree[i].id == source)
                .unwrap();
            let to = ordered
                .iter()
                .position(|&i| request.tree[i].id == id)
                .unwrap();
            let item = ordered.remove(from);
            ordered.insert(to, item);
            FolderChange::Reorder(
                ordered
                    .into_iter()
                    .map(|i| request.tree[i].id.clone())
                    .collect(),
            )
        } else {
            if target == folder.parent_id.as_deref() {
                return;
            }
            FolderChange::Update(
                source.to_owned(),
                UpdateFolderInput {
                    name: None,
                    parent_id: Some(target.map(str::to_owned)),
                },
            )
        };
        request.direct = true;
        let request = Rc::new(request);
        let write = Write::Folder(request.tree.clone(), change);
        batch(|| {
            self.organize.dialog.set(Some(request.clone()));
            self.submit_organization(request, write);
        });
    }

    pub(super) fn reorder_controls(
        self: &Rc<Self>,
        request: &Rc<Request>,
        folder: &Folder,
        name: Signal<String>,
        destination: Signal<Option<String>>,
    ) -> View {
        let w = self.organization_words();
        let tree = &request.tree;
        let siblings = siblings(tree, folder);
        let index = siblings
            .iter()
            .position(|&i| tree[i].id == folder.id)
            .unwrap();
        let siblings = Rc::new(siblings);
        let mut buttons = view().flex_row().flex_wrap().gap_2();
        let busy = self.organize.busy;
        let original = request.clone();
        let disabled = computed(move || {
            let folder = original.folder().unwrap();
            busy.get()
                || name.with(|s| s != &folder.name)
                || destination.with(|id| id != &folder.parent_id)
        });
        for (next, id, label) in [
            (index.checked_sub(1), "folder-up", w.up),
            (
                (index + 1 < siblings.len()).then_some(index + 1),
                "folder-down",
                w.down,
            ),
        ] {
            let Some(next) = next else { continue };
            let live = self.clone();
            let request = request.clone();
            let siblings = siblings.clone();
            buttons = buttons.child(
                action(label, label, self.panel.design, move || {
                    if disabled.get_untracked() {
                        return;
                    }
                    let mut ids: Vec<_> = siblings
                        .iter()
                        .map(|&i| request.tree[i].id.clone())
                        .collect();
                    ids.swap(index, next);
                    live.submit_organization(
                        request.clone(),
                        Write::Folder(request.tree.clone(), FolderChange::Reorder(ids)),
                    );
                })
                .test_id(id)
                .disabled(disabled)
                .disabled_style(|s| s.opacity(0.5)),
            );
        }
        buttons
    }
}
