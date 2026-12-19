use gpui_kit::{AnyElement, Context};
use kangpos_core::http::HttpResponse;
pub use studio_preview::pdf_viewer::{
    MAX_CONTINUOUS_PAGES, PdfPageMode, PdfViewerAction, PdfViewerState, parse_and_render_pdf,
    suggest_pdf_filename_from_parts,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

pub fn suggest_pdf_filename(resp: &HttpResponse) -> String {
    suggest_pdf_filename_from_parts(&resp.headers, &resp.final_url)
}

pub fn render_pdf_viewer(
    state: &PdfViewerState,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let entity = cx.entity().downgrade();
    studio_preview::pdf_viewer::render_pdf_viewer(
        state,
        arc,
        palette,
        cx,
        move |action, window, cx| {
            let _ = entity.update(cx, |this, cx| match action {
                PdfViewerAction::PrevPage => this.pdf_prev_page(cx),
                PdfViewerAction::NextPage => this.pdf_next_page(cx),
                PdfViewerAction::SetMode(mode) => this.pdf_set_mode(mode, cx),
                PdfViewerAction::ZoomOut => this.pdf_zoom_out(cx),
                PdfViewerAction::ResetZoom => this.pdf_reset_zoom(cx),
                PdfViewerAction::ZoomIn => this.pdf_zoom_in(cx),
                PdfViewerAction::OpenExternal => this.pdf_open_externally(cx),
                PdfViewerAction::SaveToDisk => this.pdf_save_to_disk(window, cx),
            });
        },
    )
}
