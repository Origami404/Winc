//! 每个仓库在本窗口中固定的比较基准。与 Git 状态一起在后台解析引用、读取净改动；
//! 文件列表只用于浏览，不参与暂存、回滚文件或提交。
use super::*;
use winc_editor::git::CommitFile;

#[derive(Default)]
pub(super) struct Pins {
    repositories: HashMap<PathBuf, Selection>,
    pub(super) view_request: u64,
}

#[derive(Default)]
struct Selection {
    requested: Option<String>,
    shown: Option<Pinned>,
    folded: bool,
}

/// 当前仓库已经读完的一份比较；文件按工作树路径排序。
pub(crate) struct Pinned {
    pub reference: String,
    pub oid: String,
    pub files: Vec<CommitFile>,
}

impl Selection {
    fn reference(&self) -> Option<&str> {
        self.requested
            .as_deref()
            .or_else(|| self.shown.as_ref().map(|p| p.reference.as_str()))
    }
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
    previous_oid: Option<String>,
}

impl Pins {
    pub(super) fn query(&self, root: &Path) -> Option<Query> {
        let selection = self.repositories.get(root)?;
        let shown = selection.shown.as_ref();
        let reference = selection.reference()?;
        Some(Query {
            reference: reference.to_owned(),
            previous_oid: shown
                .filter(|p| p.reference == reference)
                .map(|p| p.oid.clone()),
        })
    }
}

pub(super) struct Loaded {
    reference: String,
    result: Result<Pinned, String>,
}

impl Query {
    pub(super) fn read(self, git: &Git, root: &Path, cancel: &Cancel) -> Loaded {
        let result = (|| {
            // 分支、标签移动后跟随；引用消失时仍可用上次解析好的对象。
            let oid = git
                .resolve_revision(root, &self.reference, cancel)
                .or_else(|err| self.previous_oid.ok_or(err))?;
            let files = git.worktree_files(root, &oid, cancel)?;
            Ok(Pinned {
                reference: self.reference.clone(),
                oid,
                files,
            })
        })();
        Loaded {
            reference: self.reference,
            result,
        }
    }
}

impl App {
    pub(crate) fn pinned_diff(&self) -> Option<&Pinned> {
        self.git
            .pins
            .repositories
            .get(self.git.root.as_ref()?)?
            .shown
            .as_ref()
    }

    pub(crate) fn pinned_folded(&self) -> bool {
        self.git
            .root
            .as_ref()
            .and_then(|root| self.git.pins.repositories.get(root))
            .is_some_and(|s| s.folded)
    }

    pub(in crate::app) fn toggle_pinned_files(&mut self) {
        if let Some(s) = self
            .git
            .root
            .as_ref()
            .and_then(|root| self.git.pins.repositories.get_mut(root))
        {
            s.folded = !s.folded;
            self.request_redraw();
        }
    }

    pub(in crate::app) fn open_pin_dialog(&mut self) {
        let Some(root) = self.git.root.clone() else {
            self.flash(t!("git-not-a-repository"));
            return;
        };
        let mut field = crate::field::TextField::default();
        if let Some(pin) = self.pinned_diff() {
            field.set_text(&pin.reference);
            field.select_all();
        }
        self.show_form_dialog(
            form::FormKind::PinRevision(root),
            field,
            crate::layout::DialogPart::Branch,
        );
    }

    pub(in crate::app) fn pin_revision(&mut self, root: PathBuf, reference: String) {
        if self.git.root.as_ref() != Some(&root) {
            return;
        }
        self.git
            .pins
            .repositories
            .entry(root)
            .or_default()
            .requested = Some(reference);
        self.git_refresh_status();
    }

    pub(in crate::app) fn clear_pin(&mut self) {
        if let Some(root) = &self.git.root
            && self.git.pins.repositories.remove(root).is_some()
        {
            self.git.pins.view_request += 1;
            self.git.changes.forget();
            self.flash(t!("git-pin-cleared"));
            self.request_redraw();
        }
    }

    pub(super) fn accept_pin(&mut self, root: &Path, loaded: Loaded) {
        let Some(selection) = self.git.pins.repositories.get_mut(root) else {
            return;
        };
        if selection.reference() != Some(&loaded.reference) {
            return;
        }
        let requested = selection.requested.take().is_some();
        match loaded.result {
            Ok(pin) => {
                let previous = selection.shown.as_ref();
                let moved = previous.is_none_or(|p| p.oid != pin.oid);
                let changed = moved || previous.is_none_or(|p| p.files != pin.files);
                if moved {
                    self.git.pins.view_request += 1;
                }
                let notice = requested.then(|| t!("git-pin-base", commit = pin.label()));
                selection.shown = Some(pin);
                if changed {
                    self.git.changes.forget();
                }
                if let Some(message) = notice {
                    self.flash(message);
                }
            }
            Err(error) if requested => self.notify(
                NoticeKind::Error,
                t!(
                    "git-compare-failed",
                    revision = loaded.reference,
                    error = error
                ),
            ),
            Err(error) => self.flash(error),
        }
    }

    pub(super) fn pin_request_current(&self, request: u64, root: &Path, oid: &str) -> bool {
        self.git.pins.view_request == request
            && self.git.root.as_deref() == Some(root)
            && self.pinned_diff().is_some_and(|pin| pin.oid == oid)
    }
}
