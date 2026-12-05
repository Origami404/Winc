//! 当前窗口内各仓库的差异基准。文件列表随 Git 状态一起在后台刷新。
use super::*;
use winc_editor::git::CommitFile;

#[derive(Default)]
pub(super) struct Selection {
    requested: String,
    shown: Option<Pinned>,
}

/// 已解析的基准及其到工作树的净改动，文件按路径排序。
pub(crate) struct Pinned {
    pub reference: String,
    pub oid: String,
    pub files: Vec<CommitFile>,
}

impl Pinned {
    pub(crate) fn label(&self) -> &str {
        if self.reference == self.oid {
            log::short(&self.oid)
        } else {
            &self.reference
        }
    }

    pub(super) fn file(&self, path: &Path) -> Option<&CommitFile> {
        let at = self
            .files
            .binary_search_by(|f| f.path.as_path().cmp(path))
            .ok()?;
        self.files.get(at)
    }
}

pub(super) struct Query {
    reference: String,
    fallback: Option<String>,
}

impl Selection {
    pub(super) fn query(&self) -> Query {
        Query {
            reference: self.requested.clone(),
            // 引用被删除后仍可用上次解析好的对象。
            fallback: self
                .shown
                .as_ref()
                .filter(|p| p.reference == self.requested)
                .map(|p| p.oid.clone()),
        }
    }
}

pub(super) struct Loaded {
    reference: String,
    result: Result<Pinned, String>,
}

impl Query {
    pub(super) fn read(self, git: &Git, root: &Path, cancel: &Cancel) -> Loaded {
        let reference = self.reference;
        let result = git
            .resolve_revision(root, &reference, cancel)
            .or_else(|e| self.fallback.ok_or(e))
            .and_then(|oid| {
                Ok(Pinned {
                    files: git.worktree_files(root, &oid, cancel)?,
                    oid,
                    reference: reference.clone(),
                })
            });
        Loaded { reference, result }
    }
}

impl App {
    pub(crate) fn pinned_diff(&self) -> Option<&Pinned> {
        self.git.pins.get(self.git.root.as_ref()?)?.shown.as_ref()
    }

    pub(super) fn open_pin_dialog(&mut self) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        let mut field = crate::field::TextField::default();
        if let Some(pin) = self.git.pins.get(&root) {
            field.set_text(&pin.requested);
            field.select_all();
        }
        self.show_form_dialog(
            form::FormKind::PinRevision(root),
            field,
            crate::layout::DialogPart::Branch,
        );
    }

    pub(super) fn pin_revision(&mut self, root: PathBuf, reference: String) {
        if self.git.root.as_ref() != Some(&root) {
            return;
        }
        if reference.is_empty() {
            self.git.pins.remove(&root);
            self.git.pin_request += 1;
            self.git.changes.forget();
            self.request_redraw();
        } else {
            self.git.pins.entry(root).or_default().requested = reference;
            self.git_refresh_status();
        }
    }

    pub(super) fn accept_pin(&mut self, root: &Path, loaded: Loaded) {
        let Some(selection) = self.git.pins.get_mut(root) else {
            return;
        };
        if selection.requested != loaded.reference {
            return;
        }
        match loaded.result {
            Ok(pin) => {
                let changed = selection
                    .shown
                    .as_ref()
                    .is_none_or(|prev| prev.oid != pin.oid || prev.files != pin.files);
                if changed {
                    self.git.pin_request += 1;
                    self.git.changes.forget();
                }
                selection.shown = Some(pin);
            }
            Err(error) => {
                if let Some(prev) = &selection.shown {
                    selection.requested.clone_from(&prev.reference);
                } else {
                    self.git.pins.remove(root);
                }
                self.flash(t!(
                    "git-compare-failed",
                    revision = loaded.reference,
                    error = error
                ));
            }
        }
    }
}
