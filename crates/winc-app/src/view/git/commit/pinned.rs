//! 提交列表末尾的只读分组。固定版本与工作树的净变化独立于待提交的更改。
use super::*;

pub(super) fn draw(
    app: &App,
    frame: &mut Frame<'_>,
    list: Rect,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let (Some(pin), Some(root)) = (app.pinned_diff(), app.git.root.as_deref()) else {
        return;
    };
    let folded = app.pinned_folded();
    let rows = app.commit_block_len() + app.commit_other_rows().len();
    let y = list.y + rows as f32 * COMMIT_ROW - drawn_scroll(app.git.commit.scroll);
    let band = |n: usize| {
        Rect::new(
            list.x + 8.0,
            y + n as f32 * COMMIT_ROW,
            (list.w - 16.0).max(0.0),
            COMMIT_ROW,
        )
    };
    let head = band(0);
    if head.bottom() > list.y && head.y < list.bottom() {
        if app.pointer.hover == Hover::Commit(CommitTarget::PinnedGroup) {
            frame.rect_clipped(head, RADIUS_ROW, app.palette.hover, list);
        }
        hits.push((head.intersect(list), CommitTarget::PinnedGroup));
        icons::chevron_turned(
            frame,
            (head.x + ARROW, head.y + head.h / 2.0),
            6.0,
            if folded { 0.0 } else { FRAC_PI_2 },
            app.palette.text_dim,
            list,
        );
        let title = t!(
            "git-pin-files",
            revision = pin.label(),
            count = pin.files.len()
        );
        ui_text_small(
            frame,
            app,
            head.x + STASH_TITLE,
            head,
            &title,
            app.palette.text,
            list,
        );
    }
    if folded {
        return;
    }
    // 只绘制视口中的文件；比较跨越许多提交时列表可能很长。
    let first = ((list.y - y) / COMMIT_ROW).floor().max(0.0) as usize;
    let start = first.saturating_sub(1).min(pin.files.len());
    for (offset, file) in pin.files[start..].iter().enumerate() {
        let i = start + offset;
        let rect = band(i + 1);
        if rect.y >= list.bottom() {
            break;
        }
        if rect.bottom() <= list.y {
            continue;
        }
        let target = CommitTarget::PinnedFile(i);
        if app.pointer.hover == Hover::Commit(target) {
            frame.rect_clipped(rect, RADIUS_ROW, app.palette.hover, list);
        }
        let path = file.path.strip_prefix(root).unwrap_or(&file.path);
        let name = path.to_string_lossy();
        ui_text_small(
            frame,
            app,
            rect.x + ARROW,
            rect,
            &file.change.letter().to_string(),
            git_color(&app.palette, file.change),
            list,
        );
        ui_text_small(
            frame,
            app,
            rect.x + STASH_TITLE + 7.0,
            rect,
            &name,
            app.palette.text,
            list,
        );
        hits.push((rect.intersect(list), target));
    }
}
