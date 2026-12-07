//! 改动标记的测试：行号栏与概览标尺上的标记、回滚、跳转，以及关闭标签时释放。

use super::*;

#[test]
fn closing_a_tab_lets_go_of_its_blame_and_change_marks() {
    let Some((mut app, root)) = git_app("git-close-tab", false) else {
        return;
    };
    app.open_path(&root.join("src/main.rs"));
    paint(&mut app);
    assert!(app.run_action(Action::GitBlame));
    paint(&mut app);
    let doc = app.editor.active().unwrap();
    let (id, path) = (doc.id, doc.path.clone().unwrap());
    assert!(app.git.blame.is_on(id) && app.blame_of(id).is_some());
    assert!(!app.git.changes.hunks(id).is_empty());
    assert!(app.git.changes.base(&path).is_some());

    // 关闭标签后逐行追溯、改动标记和 `HEAD` 中的内容都要释放，不保留到会话结束。
    app.remove_tabs(&[id]);
    assert!(!app.git.blame.is_on(id) && app.blame_of(id).is_none());
    assert!(app.git.changes.hunks(id).is_empty());
    assert!(app.git.changes.base(&path).is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn gutter_marks_show_changes_and_revert_them() {
    let Some((mut app, root)) = git_app("git-gutter", true) else {
        return;
    };
    // `long_repo`：第 6 行改了（`value_5 = 500`），第 51 行删了。
    app.open_path(&root.join("src/main.rs"));
    paint(&mut app);
    let id = app.editor.active().unwrap().id;
    let hunks = app.git.changes.hunks(id).to_vec();
    assert_eq!(hunks.len(), 2, "{hunks:?}");
    assert_eq!(hunks[0].new, 5..6);
    assert!(hunks[1].new.is_empty());

    // 再加一行：新增的块。
    let end = app.editor.active().unwrap().text().end_pos();
    app.select(end, end);
    app.run(winc_editor::Command::Insert("let added = 1;\n".into()));
    paint(&mut app);
    let hunks = app.git.changes.hunks(id).to_vec();
    assert_eq!(hunks.len(), 3);
    assert!(hunks[2].old.is_empty());

    // ⌥F5 在改动之间跳转。
    app.select(0, 0);
    assert!(app.run_action(Action::NextDifference));
    let line = |app: &App| {
        let doc = app.editor.active().unwrap();
        doc.text().line_of(doc.selection.head)
    };
    assert_eq!(line(&app), 5);
    assert!(app.run_action(Action::NextDifference));
    assert!(app.run_action(Action::PreviousDifference));
    assert_eq!(line(&app), 5);

    // 点行号栏的标记：打开卡片；点「回滚」：第 6 行恢复为 `HEAD` 中的内容。
    app.select(0, 0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    paint(&mut app);
    let l = app.layout;
    let y = l.text.y + 5.5 * app.fonts.line_height;
    let x = crate::app::mark_x(l.gutter, true) + 1.0;
    assert_eq!(app.hover_at(x, y), Hover::ChangeMark(0));
    click(&mut app, (x, y));
    assert!(app.git.changes.popup.is_some());
    paint(&mut app);
    // 卡片贴在第 6 行下面，上边落在行与行的分界上，高度是行高的整数倍。
    let lh = app.fonts.line_height;
    let card = app.hits.changes_card.unwrap();
    assert_eq!(card.y - 1.0, l.text.y + 6.0 * lh);
    assert_eq!(((card.h + 2.0) / lh).fract(), 0.0);
    // 卡片遮挡下方的文字：在卡片上右键不弹出编辑区的菜单，光标也不移到卡片下方。
    let caret = app.editor.active().unwrap().selection;
    right_click(&mut app, (card.x + card.w / 2.0, card.y + card.h / 2.0));
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.active().unwrap().selection, caret);
    let revert = app
        .hits
        .changes
        .iter()
        .find(|(_, t)| *t == ChangeTarget::Revert)
        .unwrap()
        .0;
    click(&mut app, (revert.x + 4.0, revert.y + 4.0));
    assert!(app.git.changes.popup.is_none());
    let text = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    assert!(text.contains("let value_5 = 5;\n"), "{text}");
    paint(&mut app);
    assert_eq!(app.git.changes.hunks(id).len(), 2);

    // 是一次普通的修改：⌘Z 撤销。
    app.run(winc_editor::Command::Undo);
    paint(&mut app);
    assert_eq!(app.git.changes.hunks(id).len(), 3);

    // 命令「回滚光标所在的改动」：光标放在新加的那一行。
    let last = app.editor.active().unwrap().text().line_count() - 2;
    let pos = app.editor.active().unwrap().text().line_start(last);
    app.select(pos, pos);
    assert!(app.run_action(Action::GitRevertChange));
    paint(&mut app);
    assert_eq!(app.git.changes.hunks(id).len(), 2);
    let _ = std::fs::remove_dir_all(&root);
}

/// 不在仓库中的文件：默认不标；开启「标记未保存的修改」后与已保存的版本比较，修改、删除、新增的
/// 行都有标记，卡片可以回滚；没有未保存的修改（撤销回去、保存之后）时不标，保存后按新的版本比较。
#[test]
fn unsaved_changes_are_marked_against_the_saved_version_when_turned_on() {
    let dir = sample_folder("unsaved-marks");
    let path = dir.join("notes.txt");
    let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
    std::fs::write(&path, &text).unwrap();
    let mut app = app_with(&path, false);
    let settle = |app: &mut App| {
        paint(app);
        paint(app);
    };
    let edit_at = |app: &mut App, line: usize, inserted: &str| {
        let pos = app.editor.active().unwrap().text().line_start(line);
        app.select(pos, pos);
        app.run(winc_editor::Command::Insert(inserted.into()));
        settle(app);
    };
    settle(&mut app);
    let id = app.editor.active().unwrap().id;
    let hunks = |app: &App| app.git.changes.hunks(id).to_vec();

    edit_at(&mut app, 2, "x");
    assert!(hunks(&app).is_empty());
    assert!(!app.switch_on(Setting::UnsavedChanges));
    app.settings_toggle(Setting::UnsavedChanges);
    assert!(app.switch_on(Setting::UnsavedChanges));
    assert_eq!(app.config.mark_unsaved_changes, Some(true));
    settle(&mut app);
    let found = hunks(&app);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0].old.clone(), found[0].new.clone()), (2..3, 2..3));
    assert!(app.git.changes.against_saved(id));

    // 新增一行、删掉最后一行：各是一处改动。
    edit_at(&mut app, 10, "added\n");
    let end = app.editor.active().unwrap().text().end_pos();
    let last = app.editor.active().unwrap().text().line_start(20);
    app.select(last, end);
    app.run(winc_editor::Command::Insert(String::new()));
    settle(&mut app);
    let found = hunks(&app);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found[1].old.is_empty() && found[2].new.is_empty());

    // 卡片：说明是已保存的版本；回滚第一处，第 3 行恢复为已保存的内容。
    app.select(0, 0);
    app.editor.active_mut().unwrap().scroll_line = 0.0;
    settle(&mut app);
    let l = app.layout;
    let (x, y) = (
        crate::app::mark_x(l.gutter, true) + 1.0,
        l.text.y + 2.5 * app.fonts.line_height,
    );
    assert_eq!(app.hover_at(x, y), Hover::ChangeMark(0));
    click(&mut app, (x, y));
    assert!(app.git.changes.popup.is_some());
    app.press_change(ChangeTarget::Revert);
    settle(&mut app);
    let now = app
        .editor
        .active()
        .unwrap()
        .text_range(0, usize::MAX)
        .unwrap();
    assert!(now.starts_with("line 0\nline 1\nline 2\n"), "{now}");
    assert_eq!(hunks(&app).len(), 2);

    // 撤销回已保存的内容：没有未保存的修改，不标。
    while app.editor.active().unwrap().is_dirty() {
        app.run(winc_editor::Command::Undo);
    }
    settle(&mut app);
    assert!(hunks(&app).is_empty());

    // 保存之后不标；再改，按新保存的版本比较。
    edit_at(&mut app, 0, "y");
    assert_eq!(hunks(&app).len(), 1);
    assert!(app.run_action(Action::Save));
    settle(&mut app);
    assert!(!app.editor.active().unwrap().is_dirty());
    assert!(hunks(&app).is_empty());
    edit_at(&mut app, 5, "z");
    let found = hunks(&app);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].new, 5..6);

    // 关掉设置：不再标。
    app.settings_toggle(Setting::UnsavedChanges);
    settle(&mut app);
    assert!(hunks(&app).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// 仓库中、`HEAD` 里有的文件仍与 `HEAD` 比较，开启「标记未保存的修改」也一样；尚未提交的新文件
/// 改为与已保存的版本比较。
#[test]
fn files_in_head_keep_git_marks_and_new_files_fall_back_to_the_saved_version() {
    let Some((mut app, root)) = git_app("git-unsaved-marks", true) else {
        return;
    };
    app.config.mark_unsaved_changes = Some(true);
    app.open_path(&root.join("src/main.rs"));
    paint(&mut app);
    paint(&mut app);
    let id = app.editor.active().unwrap().id;
    assert_eq!(app.git.changes.hunks(id).len(), 2);
    assert!(!app.git.changes.against_saved(id));

    let new = root.join("src/fresh.rs");
    std::fs::write(&new, "fn fresh() {}\n").unwrap();
    app.open_path(&new);
    paint(&mut app);
    paint(&mut app);
    let id = app.editor.active().unwrap().id;
    assert!(app.git.changes.hunks(id).is_empty());
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("// note\n".into()));
    paint(&mut app);
    paint(&mut app);
    assert_eq!(app.git.changes.hunks(id).len(), 1);
    assert!(app.git.changes.against_saved(id));
    let _ = std::fs::remove_dir_all(&root);
}

/// 固定旧提交后，已经提交的新增文件同时出现在基准列表和行号栏。点击列表或色条
/// 都以同一份原文和未保存的缓冲区比较；暂存列表仍只包含当前的待提交改动。
#[test]
fn pinned_diff_list_and_gutter_share_the_editor_buffer() {
    let Some((mut app, root)) = git_app("pinned-diff", false) else {
        return;
    };
    git_in(&root, &["tag", "baseline"]);
    let path = root.join("src/new.rs");
    std::fs::write(&path, "committed\n").unwrap();
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-qm", "second"]);
    std::fs::write(root.join("untracked.txt"), "left alone").unwrap();

    assert!(app.run_action(Action::GitPinRevision));
    app.overlays
        .form_dialog
        .as_mut()
        .unwrap()
        .name
        .set_text("baseline");
    app.submit_form_dialog();
    let pin = app.pinned_diff().unwrap();
    let file = pin
        .files
        .iter()
        .position(|f| f.path == path && f.change == Change::Added)
        .unwrap();
    assert!(!pin.files.iter().any(|f| f.path.ends_with("untracked.txt")));
    assert!(
        !app.git
            .status
            .as_ref()
            .unwrap()
            .entries
            .iter()
            .any(|f| f.path == path)
    );

    app.open_path(&path);
    let id = app.editor.active().unwrap().id;
    app.select(0, 0);
    app.run(winc_editor::Command::Insert("unsaved\n".into()));
    paint(&mut app);
    assert_eq!(app.git.changes.base(&path), Some(""));
    assert!(!app.git.changes.hunks(id).is_empty());
    app.show_commit();
    app.open_change_popup(0);
    shoot_if_asked(&mut app, "git-pinned-diff");
    app.press_change(ChangeTarget::ShowDiff);
    let check = |app: &App| {
        let view = app.editor.active().unwrap().diff.as_ref().unwrap();
        assert!(view.old.missing && view.old.text.len_chars() == 0);
        assert_eq!(view.new.text.to_string(), "unsaved\ncommitted\n");
        assert!(view.repo_path.is_none());
    };
    check(&app);
    paint(&mut app);
    assert!(
        app.hits
            .commit
            .iter()
            .any(|(_, t)| *t == CommitTarget::PinnedFile(file))
    );
    app.press_commit(CommitTarget::PinnedFile(file));
    check(&app);

    app.pin_revision(root.clone(), "missing-test-ref".into());
    assert_eq!(app.pinned_diff().unwrap().reference, "baseline");
    git_in(&root, &["tag", "-f", "baseline", "HEAD"]);
    app.git_refresh();
    assert!(app.pinned_diff().unwrap().files.is_empty());
    assert!(app.run_action(Action::GitClearPin));
    app.open_path(&path);
    paint(&mut app);
    assert!(app.pinned_diff().is_none());
    assert_eq!(app.git.changes.base(&path), Some("committed\n"));
    let _ = std::fs::remove_dir_all(root);
}

/// 纯改名的两侧文字相同，列表仍可打开；删除的文件保留其旧内容，右侧标明不存在。
#[test]
fn pinned_diff_opens_renamed_and_deleted_files_in_a_clean_worktree() {
    let Some((mut app, root)) = git_app("pinned-diff-paths", false) else {
        return;
    };
    git_in(&root, &["add", "."]);
    git_in(&root, &["commit", "-qm", "before rename"]);
    git_in(&root, &["mv", "src/main.rs", "src/renamed.rs"]);
    git_in(&root, &["rm", "-q", "src/new.rs"]);
    git_in(&root, &["commit", "-qm", "rename and delete"]);
    app.git_refresh();
    assert!(app.run_action(Action::GitShowLog));
    paint(&mut app);
    let oid = app.log_view().unwrap().commits[1].oid.clone();
    app.open_context_menu(MenuTarget::LogCommit(oid.clone()), (0.0, 0.0));
    app.run_menu_command(crate::app::MenuCommand::LogPinRevision);
    assert_eq!(app.pinned_diff().unwrap().oid, oid);
    let pin = app.pinned_diff().unwrap();
    assert_eq!(pin.files.len(), 2);
    assert!(app.git.status.as_ref().unwrap().entries.is_empty());
    let renamed = root.join("src/renamed.rs");
    let old = root.join("src/main.rs");
    let deleted = root.join("src/new.rs");
    app.open_path(&renamed);
    paint(&mut app);
    assert_eq!(app.git.changes.base(&renamed), Some("fn main() {}\n"));
    assert!(
        app.git
            .changes
            .hunks(app.editor.active().unwrap().id)
            .is_empty()
    );
    app.open_pinned_file(&renamed);
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert!(view.is_identical());
    assert_eq!(view.old.blame.as_ref().unwrap().path, old);
    app.open_pinned_file(&deleted);
    let view = app.editor.active().unwrap().diff.as_ref().unwrap();
    assert_eq!(view.old.text.to_string(), "\n");
    assert!(view.new.missing);
    let _ = std::fs::remove_dir_all(root);
}
