//! The framebuffer libmpv renders into, shown as an egui texture.

use eframe::egui::{self, Color32, pos2, vec2};
use eframe::glow::{self, HasContext};
use stremflix_rs::player::Player;
use stremflix_rs::tv;

/// Where a video of display size `video` goes in `rect` when it plays on its own Android surface: letterboxed, or
/// (`fill`) covering `rect` and cropped at its edges. `None` until the size is known.
pub(crate) fn surface_rect(rect: egui::Rect, [vw, vh]: [usize; 2], fill: bool) -> Option<egui::Rect> {
    if vw == 0 || vh == 0 {
        return None;
    }
    let (sx, sy) = (rect.width() / vw as f32, rect.height() / vh as f32);
    let scale = if fill { sx.max(sy) } else { sx.min(sy) };
    Some(egui::Rect::from_center_size(rect.center(), vec2(vw as f32, vh as f32) * scale))
}

/// The parts of `rect` around `hole` (top, bottom, left, right), painted black so only the video shows through.
pub(crate) fn bars(rect: egui::Rect, hole: egui::Rect) -> [egui::Rect; 4] {
    let hole = hole.intersect(rect);
    [
        egui::Rect::from_min_max(rect.min, pos2(rect.max.x, hole.min.y)),
        egui::Rect::from_min_max(pos2(rect.min.x, hole.max.y), rect.max),
        egui::Rect::from_min_max(pos2(rect.min.x, hole.min.y), pos2(hole.min.x, hole.max.y)),
        egui::Rect::from_min_max(pos2(hole.max.x, hole.min.y), pos2(rect.max.x, hole.max.y)),
    ]
}

/// The framebuffer mpv renders into, its texture (owned by egui once registered) and pixel size. Kept across playbacks, empty in between.
pub(crate) struct VideoSurface {
    pub(crate) fbo: glow::Framebuffer,
    pub(crate) tex: glow::Texture,
    pub(crate) id: egui::TextureId,
    pub(crate) size: [usize; 2],
    /// Whether the texture holds pixels; `size` can't tell, as [`invalidate`](Self::invalidate) clears it.
    allocated: bool,
}

impl VideoSurface {
    pub(crate) fn new(gl: &glow::Context, frame: &mut eframe::Frame) -> Result<Self, String> {
        // SAFETY: called from `logic` with eframe's GL context current.
        unsafe {
            match (gl.create_framebuffer(), gl.create_texture()) {
                (Ok(fbo), Ok(tex)) => Ok(Self { fbo, tex, id: frame.register_native_glow_texture(tex), size: [0, 0], allocated: false }),
                (a, b) => Err(format!("GL setup failed: {:?}", a.err().or(b.err()))),
            }
        }
    }

    /// The next render redraws even without a new frame, so the previous video's last frame never flashes.
    pub(crate) fn invalidate(&mut self) {
        self.size = [0, 0];
    }

    /// Draws the video in `rect`, letterboxed or (`fill`) cropped; false while there is no picture yet.
    /// mpv renders on the GPU into our framebuffer at on-screen pixel size.
    pub(crate) fn show(&mut self, gl: &glow::Context, ui: &egui::Ui, rect: egui::Rect, player: &mut Player, fill: bool) -> bool {
        let [vw, vh] = player.state.video;
        if vw == 0 || vh == 0 {
            return false;
        }
        // On its own surface the display hardware draws the picture: only put that surface under the hole.
        if player.embedded() {
            if let Some(r) = surface_rect(rect, [vw, vh], fill) {
                let ppp = ui.ctx().pixels_per_point();
                let (x, y) = ((r.min.x * ppp).round() as i32, (r.min.y * ppp).round() as i32);
                let (w, h) = (((r.max.x * ppp).round() as i32 - x).max(1), ((r.max.y * ppp).round() as i32 - y).max(1));
                tv::video_rect([x, y, w, h]);
            }
            return true;
        }
        let fit = (rect.width() / vw as f32).min(rect.height() / vh as f32);
        // Fill renders into the whole window so panscan has something to crop.
        let vrect = if fill { rect } else { egui::Rect::from_center_size(rect.center(), vec2(vw as f32, vh as f32) * fit) };
        let px = vrect.size() * ui.ctx().pixels_per_point();
        let id = self.render(gl, player, [(px.x as usize).max(1), (px.y as usize).max(1)]);
        ui.painter().image(id, vrect, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        true
    }

    /// Frees the texture's pixels (33 MB at 4K) once nothing plays; the next render allocates them again.
    pub(crate) fn release(&mut self, gl: &glow::Context) {
        if !self.allocated {
            return;
        }
        // SAFETY: called from `ui` with eframe's GL context current; the texture is ours.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.allocated = false;
        self.invalidate();
    }

    /// Renders `player`'s frame at `size` pixels and leaves the GL state as egui's painter expects; the texture to draw.
    fn render(&mut self, gl: &glow::Context, player: &mut Player, size: [usize; 2]) -> egui::TextureId {
        let resized = self.size != size;
        // SAFETY: called while drawing a window, with eframe's GL context (shared by all of them) current; the framebuffer and texture are ours.
        unsafe {
            if resized {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex));
                // The default min filter wants mipmaps; without them the texture samples black.
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, size[0] as i32, size[1] as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.tex), 0);
                gl.bind_texture(glow::TEXTURE_2D, None);
            }
            // egui leaves scissor/blend enabled; mpv draws assuming they are off.
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            player.render(self.fbo.0.get(), size, resized);
            // Undo the GL state mpv leaves behind that egui's painter assumes is default.
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        }
        self.size = size;
        self.allocated = true;
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> egui::Rect {
        egui::Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn surface_rect_letterboxes_or_covers() {
        let screen = r(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(surface_rect(screen, [0, 1080], false), None);
        // 2.39:1 film on a 16:9 screen: full width, bars above and below.
        let fit = surface_rect(screen, [2579, 1080], false).unwrap();
        assert_eq!(fit.width(), 1920.0);
        assert!((fit.height() - 804.03).abs() < 0.1 && (fit.center().y - 540.0).abs() < 0.01);
        // Fill covers the height and reaches past the sides.
        let cover = surface_rect(screen, [2579, 1080], true).unwrap();
        assert_eq!(cover.height(), 1080.0);
        assert!(cover.min.x < 0.0 && cover.max.x > 1920.0);
        // 4:3 is pillarboxed.
        let four3 = surface_rect(screen, [1440, 1080], false).unwrap();
        assert_eq!((four3.min.x, four3.max.x, four3.height()), (240.0, 1680.0, 1080.0));
    }

    #[test]
    fn bars_cover_everything_but_the_hole() {
        let screen = r(0.0, 0.0, 100.0, 50.0);
        let [top, bottom, left, right] = bars(screen, r(0.0, 10.0, 100.0, 40.0));
        assert_eq!((top, bottom), (r(0.0, 0.0, 100.0, 10.0), r(0.0, 40.0, 100.0, 50.0)));
        assert!(left.width() <= 0.0 && right.width() <= 0.0);
        // A cropped (larger) hole leaves no bars.
        let all = bars(screen, r(-20.0, 0.0, 120.0, 50.0));
        assert!(all.iter().all(|b| b.width() <= 0.0 || b.height() <= 0.0));
        let [_, _, left, right] = bars(screen, r(25.0, 0.0, 75.0, 50.0));
        assert_eq!((left, right), (r(0.0, 0.0, 25.0, 50.0), r(75.0, 0.0, 100.0, 50.0)));
    }
}
