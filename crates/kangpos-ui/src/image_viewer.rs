use std::sync::Arc;

use gpui_kit::component::input::EditorState;
use gpui_kit::{AnyElement, Context, Entity, SvgRenderer};
use kangpos_core::http::{HttpResponse, ImageKind as CoreImageKind};
pub use studio_preview::image_viewer::{
    DecodedImage, ImageBackdrop, ImageKind, ImageViewMode, ImageViewerAction, ImageViewerState,
    suggest_image_filename_from_parts,
};

use crate::studio::KangPosView;
use crate::theme::{ArcSpaceTheme, StudioPalette};

pub fn to_preview_image_kind(kind: CoreImageKind) -> ImageKind {
    match kind {
        CoreImageKind::Png => ImageKind::Png,
        CoreImageKind::Jpeg => ImageKind::Jpeg,
        CoreImageKind::Webp => ImageKind::Webp,
        CoreImageKind::Gif => ImageKind::Gif,
        CoreImageKind::Svg => ImageKind::Svg,
        CoreImageKind::Bmp => ImageKind::Bmp,
        CoreImageKind::Tiff => ImageKind::Tiff,
        CoreImageKind::Ico => ImageKind::Ico,
        CoreImageKind::Pnm => ImageKind::Pnm,
        CoreImageKind::Other => ImageKind::Other,
    }
}

pub fn suggest_image_filename(resp: &HttpResponse, kind: CoreImageKind) -> String {
    suggest_image_filename_from_parts(&resp.headers, &resp.final_url, to_preview_image_kind(kind))
}

pub fn decode_image_bytes(
    kind: CoreImageKind,
    content_type: &str,
    bytes: Arc<Vec<u8>>,
    svg_renderer: SvgRenderer,
) -> Result<DecodedImage, String> {
    studio_preview::image_viewer::decode_image_bytes(
        to_preview_image_kind(kind),
        content_type,
        bytes,
        svg_renderer,
    )
}

pub fn render_image_viewer(
    state: &ImageViewerState,
    response_editor: &Entity<EditorState>,
    arc: ArcSpaceTheme,
    palette: StudioPalette,
    cx: &mut Context<KangPosView>,
) -> AnyElement {
    let entity = cx.entity().downgrade();
    studio_preview::image_viewer::render_image_viewer(
        state,
        Some(response_editor),
        arc,
        palette,
        cx,
        move |action, window, cx| {
            let _ = entity.update(cx, |this, cx| match action {
                ImageViewerAction::SetViewMode(mode) => this.image_set_view_mode(mode, cx),
                ImageViewerAction::SetBackdrop(backdrop) => this.image_set_backdrop(backdrop, cx),
                ImageViewerAction::ZoomFit => this.image_zoom_fit(cx),
                ImageViewerAction::ZoomOut => this.image_zoom_out(cx),
                ImageViewerAction::ZoomActual => this.image_zoom_actual(cx),
                ImageViewerAction::ZoomIn => this.image_zoom_in(cx),
                ImageViewerAction::CopyToClipboard => this.image_copy_to_clipboard(cx),
                ImageViewerAction::OpenExternal => this.image_open_externally(cx),
                ImageViewerAction::SaveToDisk => this.image_save_to_disk(window, cx),
            });
        },
    )
}
