use eframe::egui;
use hayro::{hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render, PixmapSettings, RenderCache, RenderSettings};
use hayro::vello_cpu::color::palette::css::WHITE;
use lopdf::Document;
use std::{fs, path::{Path, PathBuf}};

#[derive(Default)]
pub struct PedofilApp {
    path: String,
    status: String,
    page: usize,
    page_count: usize,
    texture: Option<egui::TextureHandle>,
    loaded_path: Option<PathBuf>,
    copy_preview: String,
    find_text: String,
    replace_text: String,
}

impl PedofilApp {
    fn open_pdf(&mut self, ctx: &egui::Context) {
        let path = PathBuf::from(self.path.trim());
        match fs::read(&path) {
            Ok(bytes) => match Pdf::new(bytes) {
                Ok(pdf) => {
                    self.page_count = pdf.pages().len();
                    self.page = 0;
                    self.loaded_path = Some(path);
                    self.render_current(ctx);
                    self.status = format!("PDF opened · {} pages", self.page_count);
                }
                Err(e) => self.status = format!("PDF parse error: {e}"),
            },
            Err(e) => self.status = format!("Cannot open file: {e}"),
        }
    }

    fn render_current(&mut self, ctx: &egui::Context) {
        let Some(path) = self.loaded_path.as_ref() else { return; };
        let Ok(bytes) = fs::read(path) else { self.status = "Cannot read PDF".into(); return; };
        let Ok(pdf) = Pdf::new(bytes) else { self.status = "Invalid PDF".into(); return; };
        let Some(page) = pdf.pages().get(self.page) else { return; };
        let cache = RenderCache::new();
        let rendered = render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &PixmapSettings {
            x_scale: 1.35,
            y_scale: 1.35,
            bg_color: WHITE,
        });
        match rendered.into_png() {
            Ok(png) => match image::load_from_memory(&png) {
                Ok(image) => {
                    let rgba = image.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                    self.texture = Some(ctx.load_texture("pdf-page", color, egui::TextureOptions::LINEAR));
                }
                Err(e) => self.status = format!("Image decode error: {e}"),
            },
            Err(e) => self.status = format!("PNG encode error: {e}"),
        }
    }

    fn copy_page_text(&mut self, ctx: &egui::Context) {
        let Some(path) = self.loaded_path.as_ref() else { return; };
        match Document::load(path) {
            Ok(doc) => match doc.extract_text(&[(self.page + 1) as u32]) {
                Ok(text) if !text.is_empty() => {
                    ctx.copy_text(text.clone());
                    self.copy_preview = text;
                    self.status = "Page text copied".into();
                }
                Ok(_) => self.status = "No selectable text found on this page (it may be scanned)".into(),
                Err(e) => self.status = format!("Text extraction failed: {e}"),
            },
            Err(e) => self.status = format!("Cannot parse text: {e}"),
        }
    }

    fn replace_on_page(&mut self) {
        let Some(path) = self.loaded_path.as_ref() else { return; };
        if self.find_text.is_empty() || self.replace_text.is_empty() {
            self.status = "Enter both the original and replacement text".into();
            return;
        }
        match Document::load(path) {
            Ok(mut doc) => {
                // lopdf performs stream-level replacement; it cannot reflow text or guarantee font/layout fidelity.
                doc.replace_text((self.page + 1) as u32, &self.find_text, &self.replace_text, None);
                let output = output_path(path);
                match doc.save(&output) {
                    Ok(_) => self.status = format!("Saved copy: {}. Check the result; PDF text replacement may affect layout.", output.display()),
                    Err(e) => self.status = format!("Save failed: {e}"),
                }
            }
            Err(e) => self.status = format!("Cannot edit PDF: {e}"),
        }
    }
}

fn output_path(input: &Path) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("document");
    input.with_file_name(format!("{stem}_edited.pdf"))
}

impl eframe::App for PedofilApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Pedofil");
                ui.separator();
                ui.label("Rust PDF viewer");
            });
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.path).hint_text("PDF file path"));
                if ui.button("Open").clicked() { self.open_pdf(ctx); }
            });
            ui.horizontal(|ui| {
                if ui.button("◀ Previous").clicked() && self.page > 0 {
                    self.page -= 1; self.render_current(ctx);
                }
                ui.label(if self.page_count == 0 { "No document".into() } else { format!("Page {} / {}", self.page + 1, self.page_count) });
                if ui.button("Next ▶").clicked() && self.page + 1 < self.page_count {
                    self.page += 1; self.render_current(ctx);
                }
                if ui.button("Copy page text").clicked() { self.copy_page_text(ctx); }
            });
        });

        egui::SidePanel::right("tools").resizable(true).default_width(190.0).show(ctx, |ui| {
            ui.heading("Replace text");
            ui.label("Current page only");
            ui.add(egui::TextEdit::singleline(&mut self.find_text).hint_text("Find exact text"));
            ui.add(egui::TextEdit::singleline(&mut self.replace_text).hint_text("Replace with"));
            if ui.button("Save edited copy").clicked() { self.replace_on_page(); }
            ui.separator();
            ui.label("Text extraction preview");
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.label(if self.copy_preview.is_empty() { "Copy a page's text to preview it." } else { &self.copy_preview });
            });
            ui.separator();
            ui.label("Replacement is stream-level. It may not preserve spacing, fonts, or line wrapping in every PDF.");
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(texture) = &self.texture {
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    let available = ui.available_width().max(200.0);
                    let tex_size = texture.size_vec2();
                    let width = available.min(tex_size.x);
                    let height = tex_size.y * (width / tex_size.x);
                    ui.add(egui::Image::new(texture).fit_to_exact_size(egui::vec2(width, height)));
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.vertical_centered(|ui| {
                        ui.heading("Open a PDF");
                        ui.label("Minimal · Offline · Rust");
                    });
                });
            }
        });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| { ui.label(&self.status); });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info));
    let options = eframe::NativeOptions { android_app: Some(app), renderer: eframe::Renderer::Glow, ..Default::default() };
    let _ = eframe::run_native("Pedofil", options, Box::new(|_cc| Ok(Box::new(PedofilApp::default()))));
}
