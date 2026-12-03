use super::{Theme, ThemePackPalette};
use clash_client_core::config::theme_pack::{self, Color, Pack};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::path::Path;

fn color(Color([red, green, blue, alpha]): Color) -> slint::Color {
    slint::Color::from_argb_u8(alpha, red, green, blue)
}

fn image(picture: theme_pack::Picture) -> Image {
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        &picture.premultiplied_rgba,
        picture.width,
        picture.height,
    ))
}

pub(crate) fn apply(theme: &Theme<'_>, root: Option<&Path>, revision: i32, example_active: bool) {
    if theme.get_pack_revision() == revision && theme.get_pack_example_active() == example_active {
        return;
    }
    let pack = root
        .filter(|_| revision != 0)
        .and_then(|root| theme_pack::load(root).ok())
        .or_else(|| {
            example_active
                .then(|| theme_pack::parse(theme_pack::EXAMPLE).ok())
                .flatten()
        });
    theme.set_pack_revision(revision);
    theme.set_pack_example_active(example_active);
    set_resources(theme, pack);
}

fn set_resources(theme: &Theme<'_>, pack: Option<Pack>) {
    theme.set_pack_name(pack.as_ref().map_or("", |pack| pack.name.as_str()).into());
    theme.set_seasonal(pack.is_some());
    let Some(pack) = pack else {
        theme.set_pack_palette(ThemePackPalette::default());
        theme.set_pack_cat(Image::default());
        theme.set_pack_wordmark(Image::default());
        theme.set_pack_landscape(Image::default());
        theme.set_pack_sprig(Image::default());
        theme.set_pack_postmark(Image::default());
        return;
    };
    let colors = pack.palette;
    theme.set_pack_palette(ThemePackPalette {
        canvas: color(colors.canvas),
        canvas_bottom: color(colors.canvas_bottom),
        sidebar: color(colors.sidebar),
        sidebar_bottom: color(colors.sidebar_bottom),
        surface: color(colors.surface),
        inset: color(colors.inset),
        raised: color(colors.raised),
        panel_top: color(colors.panel_top),
        panel_bottom: color(colors.panel_bottom),
        ink: color(colors.ink),
        secondary: color(colors.secondary),
        muted: color(colors.muted),
        trim: color(colors.trim),
        line: color(colors.line),
        subtle_line: color(colors.subtle_line),
        chrome_hover: color(colors.chrome_hover),
        accent: color(colors.accent),
        accent_wash: color(colors.accent_wash),
        primary: color(colors.primary),
        primary_bottom: color(colors.primary_bottom),
        success: color(colors.success),
        success_wash: color(colors.success_wash),
    });
    let [cat, wordmark, landscape, sprig, postmark] = pack.pictures;
    theme.set_pack_cat(self::image(cat));
    theme.set_pack_wordmark(self::image(wordmark));
    theme.set_pack_landscape(self::image(landscape));
    theme.set_pack_sprig(self::image(sprig));
    theme.set_pack_postmark(self::image(postmark));
}
