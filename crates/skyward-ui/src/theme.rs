use crate::color::{over, Rgba};
use crate::glow::{self, Glow};

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Rgba,
    pub card: Rgba,
    pub text: Rgba,
    pub subtitle: Rgba,
    pub value: Rgba,
    pub section: Rgba,
    pub chevron: Rgba,
    pub accent: Rgba,
    pub track: Rgba,
    pub switch_off: Rgba,
    pub search: Rgba,
    pub search_icon: Rgba,
    pub placeholder: Rgba,
    pub badge: Rgba,
    pub avatar: Rgba,
    pub avatar_glyph: Rgba,
    pub status: Rgba,
    pub battery: BatteryInk,
    pub mono_icon: Rgba,
    pub danger: Rgba,
    pub danger_soft: Rgba,
    /// Titles and values on the parameters page and captions inside cards, a
    /// step softer than `text`.
    pub info: Rgba,
    /// Line icons on the parameters page.
    pub outline: Rgba,
    /// Captions under the About page's spec values.
    pub spec_label: Rgba,
    /// Laid over the card behind a row a finger holds down, under the
    /// row's words and icon.
    pub row_press: Rgba,
    /// Laid over the `<`, the search page's round button and the home
    /// page's search bar while a finger holds them down.
    pub button_press: Rgba,
    /// The round button at the end of a WLAN network's row, and the arrow
    /// in it.
    pub round: Rgba,
    pub round_mark: Rgba,
    /// The arrows up and down after the value of a row that opens a list of
    /// choices.
    pub updown: Rgba,
    /// A list of choices open over the page, and the shadow it casts where
    /// the shadow is whole.
    pub popup: Rgba,
    pub shadow: Rgba,
    /// The hairline between rows inside a grouped card.
    pub hairline: Rgba,
}

/// The status bar battery's inks, partly see-through as the stock status
/// bar's are, so they sit on whatever page is under them.
#[derive(Clone, Copy)]
pub struct BatteryInk {
    /// What the level fills while the cable is in, charging or full.
    pub charging: Rgba,
    /// What a low level fills with the cable out.
    pub low: Rgba,
    /// What any other level fills; the digits are cut out of it.
    pub level: Rgba,
    /// The empty part, cap included.
    pub empty: Rgba,
    pub bolt: Rgba,
}

/// Where an About page shows its moving field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeroField {
    /// Skyward: the field covers the whole page under the cards.
    FullPage,
    /// VIrigin: the field lives inside the rounded hero card only.
    OceanCard,
}

/// The About page in a theme: the moving field behind it, the version
/// line under the wordmark, and the cards that scroll over the field.
#[derive(Clone, Copy)]
pub struct Hero {
    pub glow: &'static Glow,
    pub wordmark: &'static str,
    pub field: HeroField,
    /// The hero card's box on screen; unused for `FullPage`.
    pub card_rect: crate::geom::Rect,
    /// The version line: black or white, partly see-through.
    pub version: Rgba,
    pub card: Rgba,
    pub title: Rgba,
    pub value: Rgba,
    pub chevron: Rgba,
}

/// Thresholds and caps for wide and landscape tablet layouts, in dp.
const SPLIT_MIN_W_DP: f32 = 840.0;
const SPLIT_MIN_H_DP: f32 = 520.0;
const WIDE_THRESHOLD_DP: f32 = 600.0;
const CONTENT_MAX_W_DP: f32 = 720.0;
const SIDEBAR_W_DP: f32 = 384.0;

/// Whether a panel of `w` × `h` pixels at `px_per_dp` uses the landscape split-pane
/// layout.
pub fn is_split(w: u32, h: u32, px_per_dp: f32) -> bool {
    let (w_dp, h_dp) = (w as f32 / px_per_dp, h as f32 / px_per_dp);
    w > h && w_dp >= SPLIT_MIN_W_DP && h_dp >= SPLIT_MIN_H_DP
}

/// Pixel width of the left navigation sidebar on a split-pane panel `w` wide.
pub fn sidebar_width(w: u32, px_per_dp: f32) -> u32 {
    ((SIDEBAR_W_DP * px_per_dp).round() as u32).min(((w as f32) * 0.36).round() as u32)
}

/// Layout metrics measured on a Xiaomi 17 Ultra's stock settings, in dp,
/// converted at the panel's density.
#[derive(Clone, Copy)]
pub struct Metrics {
    pub w: u32,
    pub h: u32,
    pub px_per_dp: f32,
    pub margin: f32,
    pub bottom_margin: f32,
    pub card_radius: f32,
    pub card_gap: f32,
    /// VIrigin settings rows are flat and this tall; Skyward keeps `row_h`.
    pub settings_row_h: f32,
    /// The hairline between flat rows.
    pub divider: f32,
    /// Padding above and below the rows in a grouped card (VI).
    pub group_pad: f32,
    /// Where a row's icon starts, from the card's left edge.
    pub icon_inset: f32,
    /// The side margin of the About hero.
    pub hero_margin: f32,
    /// The coloured bar after a right-aligned About value.
    pub accent_bar_w: f32,
    /// About hero card top and height, in pixels from the screen top.
    pub about_card_top: f32,
    pub about_card_h: f32,
    pub about_wordmark_w: f32,
    pub about_model_top: f32,
    pub about_divider_1: f32,
    pub about_divider_2: f32,
    pub about_version_top: f32,
    pub section_block: f32,
    pub section_label_top: f32,
    pub row_h: f32,
    pub row_pad_v: f32,
    pub inner: f32,
    pub icon: f32,
    pub icon_gap: f32,
    pub title_px: f32,
    pub title_x: f32,
    pub title_top: f32,
    /// Back chevron: tip x, centre y, width, height and stroke.
    pub back_x: f32,
    pub back_cy: f32,
    pub back_w: f32,
    pub back_h: f32,
    pub back_stroke: f32,
    pub stroke: f32,
    pub content_top: f32,
    /// Where the home page's search bar stands; VI puts the first card
    /// lower than its pill, so the two tops differ there.
    pub search_top: f32,
    pub search_h: f32,
    pub search_text_inset: f32,
    pub after_search: f32,
    pub row_title_px: f32,
    pub sub_px: f32,
    pub sub_gap: f32,
    pub sub_pitch: f32,
    pub label_px: f32,
    pub account_title_px: f32,
    pub account_row_h: f32,
    pub avatar: f32,
    pub avatar_inset: f32,
    pub badge_px: f32,
    pub badge_w: f32,
    pub badge_h: f32,
    pub chevron_w: f32,
    pub chevron_h: f32,
    pub chevron_inset: f32,
    pub chevron_stroke: f32,
    pub value_gap: f32,
    pub switch_w: f32,
    pub switch_h: f32,
    pub knob: f32,
    pub slider_h: f32,
    pub slider_knob: f32,
    pub status_x: f32,
    /// Where the battery ends, from the right edge; with the cable in, the
    /// bolt's box ends at `status_bolt_right` instead and the battery moves
    /// left.
    pub status_right: f32,
    pub status_bolt_right: f32,
    pub status_cy: f32,
    pub status_px: f32,
}

impl Metrics {
    pub fn dp(&self, v: f32) -> f32 {
        v * self.px_per_dp
    }
}

/// A family of visual geometry. Brightness picks a palette; the style picks
/// corners, settings rows and the About-page layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Skyward,
    Virigin,
}

/// A selectable visual identity. These names are persisted and must remain
/// stable across releases.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeId {
    #[default]
    SkywardLight,
    SkywardDark,
    ViriginLight,
    ViriginDark,
}

/// The brand shown in UI titles and brand lines. Legal and licence text is
/// deliberately not rebranded.
pub struct Brand;

impl Brand {
    pub const fn str() -> &'static str {
        if cfg!(feature = "vi") { "VIrigin" } else { "Skyward" }
    }
}

impl ThemeId {
    #[cfg(feature = "vi")]
    pub const ALL: [ThemeId; 2] = [ThemeId::ViriginLight, ThemeId::ViriginDark];
    #[cfg(not(feature = "vi"))]
    pub const ALL: [ThemeId; 2] = [ThemeId::SkywardLight, ThemeId::SkywardDark];

    pub const fn as_str(self) -> &'static str {
        match self {
            ThemeId::SkywardLight => "skyward-light",
            ThemeId::SkywardDark => "skyward-dark",
            ThemeId::ViriginLight => "virigin-light",
            ThemeId::ViriginDark => "virigin-dark",
        }
    }

    pub fn parse(value: &str) -> Option<ThemeId> {
        match value {
            "skyward-light" => Some(ThemeId::SkywardLight),
            "skyward-dark" => Some(ThemeId::SkywardDark),
            "virigin-light" => Some(ThemeId::ViriginLight),
            "virigin-dark" => Some(ThemeId::ViriginDark),
            _ => None,
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, ThemeId::SkywardDark | ThemeId::ViriginDark)
    }

    #[cfg(feature = "vi")]
    pub const fn from_dark(dark: bool) -> ThemeId {
        if dark { ThemeId::ViriginDark } else { ThemeId::ViriginLight }
    }

    #[cfg(not(feature = "vi"))]
    pub const fn from_dark(dark: bool) -> ThemeId {
        if dark { ThemeId::SkywardDark } else { ThemeId::SkywardLight }
    }

    pub const fn family_dark(dark: bool) -> ThemeId {
        ThemeId::from_dark(dark)
    }

    /// A persisted ID from the other family keeps its brightness in this
    /// image; truly unknown IDs fall back through `from_dark` at the caller.
    pub const fn normalize(self) -> ThemeId {
        match self {
            ThemeId::SkywardLight | ThemeId::ViriginLight => ThemeId::from_dark(false),
            ThemeId::SkywardDark | ThemeId::ViriginDark => ThemeId::from_dark(true),
        }
    }

    pub const fn style(self) -> Style {
        match self {
            ThemeId::SkywardLight | ThemeId::SkywardDark => Style::Skyward,
            ThemeId::ViriginLight | ThemeId::ViriginDark => Style::Virigin,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub id: ThemeId,
    pub style: Style,
    pub pal: Palette,
    pub hero: Hero,
    pub m: Metrics,
    pub dark: bool,
}

impl Theme {
    /// `px_per_dp` is the panel density over 160, e.g. 3.0 at 480 dpi.
    pub fn new(id: ThemeId, w: u32, h: u32, px_per_dp: f32) -> Self {
        let id = id.normalize();
        let (pal, hero) = match id {
            ThemeId::SkywardLight => (LIGHT, LIGHT_HERO),
            ThemeId::SkywardDark => (DARK, DARK_HERO),
            ThemeId::ViriginLight => (VIRIGIN_LIGHT, VIRIGIN_LIGHT_HERO),
            ThemeId::ViriginDark => (VIRIGIN_DARK, VIRIGIN_DARK_HERO),
        };
        let style = id.style();
        let m = metrics(w, h, px_per_dp, style);
        let mut hero = hero;
        if hero.field == HeroField::OceanCard {
            hero.card_rect = crate::geom::Rect::new(m.hero_margin, m.about_card_top, m.w as f32 - m.hero_margin * 2.0, m.about_card_h);
        }
        Theme { id, style, pal, hero, m, dark: id.is_dark() }
    }

    pub fn light(w: u32, h: u32, px_per_dp: f32) -> Self {
        Theme::new(ThemeId::SkywardLight, w, h, px_per_dp)
    }

    pub fn dark(w: u32, h: u32, px_per_dp: f32) -> Self {
        Theme::new(ThemeId::SkywardDark, w, h, px_per_dp)
    }

    /// This theme with every card as it shows behind a row held down.
    pub fn pressed(&self) -> Theme {
        let mut t = *self;
        t.pal.card = over(self.pal.row_press, self.pal.card);
        t.hero.card = over(self.pal.row_press, self.hero.card);
        t
    }
}

fn metrics(w: u32, h: u32, px_per_dp: f32, style: Style) -> Metrics {
    let dp = |v: f32| v * px_per_dp;
    let w_dp = w as f32 / px_per_dp;
    // The title and the `<` above it stand as far in from the cards' edge
    // on a wide page as on a phone's.
    let (margin, title_x, back_x) = if w_dp > WIDE_THRESHOLD_DP {
        let content_w_dp = (w_dp - 48.0).min(CONTENT_MAX_W_DP);
        let margin = dp((w_dp - content_w_dp) / 2.0);
        (margin, margin + dp(16.6), margin + dp(14.3))
    } else {
        (dp(12.0), dp(28.6), dp(26.3))
    };
    let mut m = Metrics {
        w,
        h,
        px_per_dp,
        margin,
        bottom_margin: dp(24.0),
        card_radius: dp(20.0),
        card_gap: dp(12.0),
        settings_row_h: dp(55.67),
        divider: dp(0.5),
        group_pad: 0.0,
        icon_inset: dp(16.0),
        hero_margin: dp(12.0),
        accent_bar_w: dp(3.0),
        about_card_top: dp(111.0),
        about_card_h: dp(229.0),
        about_wordmark_w: dp(233.7),
        about_model_top: dp(380.0),
        about_divider_1: dp(450.0),
        about_divider_2: dp(762.0),
        about_version_top: dp(807.0),
        section_block: dp(45.67),
        section_label_top: dp(23.0),
        row_h: dp(55.67),
        row_pad_v: dp(17.0),
        inner: dp(16.0),
        icon: dp(28.0),
        icon_gap: dp(20.67),
        title_px: dp(32.0),
        title_x,
        title_top: dp(117.7),
        back_x,
        back_cy: dp(75.7),
        back_w: dp(11.7),
        back_h: dp(21.0),
        back_stroke: dp(1.8),
        stroke: dp(2.0),
        content_top: dp(167.7),
        search_top: dp(167.7),
        search_h: dp(43.7),
        search_text_inset: dp(43.7),
        after_search: dp(12.7),
        row_title_px: dp(16.9),
        sub_px: dp(14.0),
        sub_gap: dp(6.7),
        sub_pitch: dp(18.7),
        label_px: dp(13.2),
        account_title_px: dp(17.1),
        account_row_h: dp(69.7),
        avatar: dp(34.0),
        avatar_inset: dp(12.8),
        badge_px: dp(14.5),
        badge_w: dp(72.9),
        badge_h: dp(28.9),
        chevron_w: dp(7.7),
        chevron_h: dp(13.3),
        chevron_inset: dp(17.3),
        chevron_stroke: dp(1.15),
        value_gap: dp(11.3),
        switch_w: dp(48.7),
        switch_h: dp(28.0),
        knob: dp(19.3),
        slider_h: dp(27.5),
        slider_knob: dp(18.7),
        status_x: dp(37.0),
        status_right: dp(40.0),
        status_bolt_right: dp(36.0),
        status_cy: dp(25.7),
        status_px: dp(14.1),
    };
    // VIrigin's geometry is measured from the owner's OriginOS 6 screenshots:
    // 20dp page margins, 10dp card corners, 50dp rows with 4dp of padding
    // inside each group, 16dp between groups, a 19dp coloured icon 16dp in,
    // and a 206dp About hero 24dp from either side.
    if style == Style::Virigin {
        m.divider = dp(0.35);
        m.margin = dp(20.0);
        m.card_radius = dp(10.0);
        m.card_gap = dp(16.0);
        m.row_h = dp(50.0);
        m.settings_row_h = dp(50.0);
        m.inner = dp(14.0);
        m.icon = dp(19.0);
        m.icon_inset = dp(16.0);
        m.icon_gap = dp(15.0);
        m.group_pad = dp(4.0);
        m.search_h = dp(32.0);
        m.search_top = dp(94.0);
        m.content_top = dp(106.0);
        m.search_text_inset = dp(36.0);
        m.after_search = dp(12.0);
        m.title_px = dp(16.0);
        m.title_x = dp(24.75);
        m.title_top = dp(58.5);
        m.back_x = dp(24.5);
        m.back_cy = dp(66.0);
        m.back_w = dp(9.0);
        m.back_h = dp(15.5);
        m.back_stroke = dp(2.0);
        m.chevron_w = dp(6.5);
        m.chevron_h = dp(11.5);
        m.chevron_inset = dp(15.75);
        m.chevron_stroke = dp(1.5);
        m.row_title_px = dp(16.0);
        m.sub_px = dp(13.0);
        m.status_x = dp(20.0);
        m.status_right = dp(20.25);
        m.status_bolt_right = dp(16.25);
        m.status_cy = dp(20.5);
        m.status_px = dp(13.0);
        m.section_block = dp(30.0);
        m.section_label_top = dp(16.0);
        m.label_px = dp(13.0);
        m.about_card_top = dp(56.0);
        m.about_card_h = dp(206.0);
        m.about_wordmark_w = dp(195.0);
        m.hero_margin = dp(24.0);
    }
    m
}

// Sampled from the stock Settings on a Xiaomi 17 Ultra.
const LIGHT: Palette = Palette {
    bg: Rgba::rgb(243, 243, 243),
    card: Rgba::rgb(255, 255, 255),
    text: Rgba::rgb(0, 0, 0),
    subtitle: Rgba::rgb(102, 102, 102),
    value: Rgba::rgb(153, 153, 153),
    section: Rgba::rgb(143, 156, 174),
    chevron: Rgba::rgb(178, 178, 178),
    accent: Rgba::rgb(74, 128, 247),
    track: Rgba::rgb(240, 240, 240),
    switch_off: Rgba::rgb(229, 229, 229),
    search: Rgba::rgb(229, 229, 229),
    search_icon: Rgba::rgb(161, 161, 161),
    // Black at 30%: 160 over the search field, and darker blue where it
    // crosses the cursor.
    placeholder: Rgba::rgb(0, 0, 0).with_alpha(77),
    badge: Rgba::rgb(235, 242, 254),
    avatar: Rgba::rgb(221, 223, 226),
    avatar_glyph: Rgba::rgb(255, 255, 255),
    status: Rgba::rgb(61, 61, 61),
    // The stock status bar's dark icons, sampled over light pages.
    battery: BatteryInk {
        charging: Rgba::rgb(29, 205, 58),
        low: Rgba::rgb(250, 56, 46),
        level: Rgba::rgb(0, 0, 0).with_alpha(196),
        empty: Rgba::rgb(0, 0, 0).with_alpha(77),
        bolt: Rgba::rgb(0, 0, 0).with_alpha(172),
    },
    mono_icon: Rgba::rgb(179, 179, 179),
    danger: Rgba::rgb(230, 66, 60),
    danger_soft: Rgba::rgb(253, 236, 235),
    info: Rgba::rgb(51, 51, 51),
    outline: Rgba::rgb(102, 102, 102),
    spec_label: Rgba::rgb(127, 127, 127),
    // A white card held down goes to 225; the page under `<` goes from 243
    // to 219, the search field and its round button from 229 to 206.
    row_press: Rgba::rgb(0, 0, 0).with_alpha(30),
    button_press: Rgba::rgb(0, 0, 0).with_alpha(26),
    // Sampled from the stock WLAN page.
    round: Rgba::rgb(242, 242, 242),
    round_mark: Rgba::rgb(169, 169, 169),
    // Sampled from the stock page that adds a network; the shadow as the
    // grey it leaves on the page beside the list is fitted.
    updown: Rgba::rgb(214, 214, 214),
    popup: Rgba::rgb(255, 255, 255),
    shadow: Rgba::rgb(0, 0, 0).with_alpha(27),
    hairline: Rgba::rgb(0, 0, 0).with_alpha(20),
};

const DARK: Palette = Palette {
    bg: Rgba::rgb(0, 0, 0),
    card: Rgba::rgb(28, 28, 28),
    text: Rgba::rgb(237, 237, 237),
    subtitle: Rgba::rgb(140, 140, 140),
    value: Rgba::rgb(128, 128, 128),
    section: Rgba::rgb(107, 113, 134),
    chevron: Rgba::rgb(77, 77, 77),
    accent: Rgba::rgb(84, 136, 248),
    track: Rgba::rgb(46, 46, 46),
    switch_off: Rgba::rgb(58, 58, 58),
    search: Rgba::rgb(28, 28, 28),
    search_icon: Rgba::rgb(110, 110, 110),
    // White at 36%: 110 over the search field.
    placeholder: Rgba::rgb(255, 255, 255).with_alpha(92),
    badge: Rgba::rgb(29, 40, 64),
    avatar: Rgba::rgb(51, 51, 51),
    avatar_glyph: Rgba::rgb(140, 140, 140),
    status: Rgba::rgb(224, 224, 224),
    // The stock status bar's light icons, sampled over black and over the
    // lock screen's wallpaper.
    battery: BatteryInk {
        // As the stock Settings fill it over black and over a dark grey: the
        // green they fill with over light pages too.
        charging: Rgba::rgb(29, 205, 58),
        low: Rgba::rgb(230, 75, 59),
        level: Rgba::rgb(255, 255, 255).with_alpha(232),
        empty: Rgba::rgb(255, 255, 255).with_alpha(94),
        // As the stock Settings draw it over black and over a dark grey.
        bolt: Rgba::rgb(255, 255, 255).with_alpha(207),
    },
    mono_icon: Rgba::rgb(110, 110, 110),
    danger: Rgba::rgb(255, 92, 84),
    danger_soft: Rgba::rgb(52, 24, 24),
    info: Rgba::rgb(214, 214, 214),
    outline: Rgba::rgb(140, 140, 140),
    spec_label: Rgba::rgb(128, 128, 128),
    // White as strong as the black in the light theme.
    row_press: Rgba::rgb(255, 255, 255).with_alpha(30),
    button_press: Rgba::rgb(255, 255, 255).with_alpha(26),
    // As far from the card as the light theme's are from its own.
    round: Rgba::rgb(41, 41, 41),
    round_mark: Rgba::rgb(118, 118, 118),
    // The arrows as much softer than the chevron as in the light theme; the
    // list a step lighter than the cards it opens over, and its shadow
    // darker, for it to show on them.
    updown: Rgba::rgb(54, 54, 54),
    popup: Rgba::rgb(41, 41, 41),
    shadow: Rgba::rgb(0, 0, 0).with_alpha(77),
    hairline: Rgba::rgb(255, 255, 255).with_alpha(20),
};

// Sampled from the stock「我的设备」page: in light mode the cards are
// the ordinary settings cards; in dark mode they are white at low opacity
// over the field.
const LIGHT_HERO: Hero = Hero {
    glow: &glow::LIGHT,
    wordmark: Brand::str(),
    field: HeroField::FullPage,
    card_rect: crate::geom::Rect::new(0.0, 0.0, 0.0, 0.0),
    version: Rgba::rgb(0, 0, 0).with_alpha(153),
    card: LIGHT.card,
    title: LIGHT.text,
    value: LIGHT.value,
    chevron: LIGHT.chevron,
};

const DARK_HERO: Hero = Hero {
    glow: &glow::DARK,
    wordmark: Brand::str(),
    field: HeroField::FullPage,
    card_rect: crate::geom::Rect::new(0.0, 0.0, 0.0, 0.0),
    version: Rgba::rgb(255, 255, 255).with_alpha(153),
    card: Rgba::rgb(255, 255, 255).with_alpha(36),
    title: Rgba::rgb(244, 245, 248),
    value: Rgba::rgb(157, 161, 188),
    chevron: Rgba::rgb(118, 122, 160),
};

// VIrigin samples the owner's OriginOS 6 Settings: a black page, #202020
// grouped cards, #E9E9E9 titles, #8D8D8D chevrons and one violet-blue ink
// (#6563C8) for every row icon.
const VIRIGIN_LIGHT: Palette = Palette {
    bg: Rgba::rgb(242, 242, 245),
    card: Rgba::rgb(255, 255, 255),
    text: Rgba::rgb(26, 26, 26),
    section: Rgba::rgb(127, 127, 127),
    accent: Rgba::rgb(90, 89, 200),
    track: Rgba::rgb(232, 235, 240),
    switch_off: Rgba::rgb(221, 225, 232),
    search: Rgba::rgb(235, 235, 239),
    search_icon: Rgba::rgb(160, 160, 165),
    badge: Rgba::rgb(232, 232, 250),
    round: Rgba::rgb(240, 242, 245),
    hairline: Rgba::rgb(245, 245, 245),
    ..LIGHT
};

const VIRIGIN_DARK: Palette = Palette {
    bg: Rgba::rgb(0, 0, 0),
    card: Rgba::rgb(32, 32, 32),
    text: Rgba::rgb(233, 233, 233),
    section: Rgba::rgb(142, 142, 142),
    accent: Rgba::rgb(101, 99, 200),
    track: Rgba::rgb(58, 58, 58),
    switch_off: Rgba::rgb(74, 74, 74),
    search: Rgba::rgb(38, 38, 38),
    search_icon: Rgba::rgb(146, 146, 146),
    badge: Rgba::rgb(45, 43, 90),
    round: Rgba::rgb(38, 38, 38),
    popup: Rgba::rgb(38, 38, 38),
    hairline: Rgba::rgb(58, 58, 58),
    ..DARK
};

const VIRIGIN_LIGHT_HERO: Hero = Hero {
    glow: &glow::VIRIGIN_LIGHT,
    wordmark: "originOS 6",
    field: HeroField::OceanCard,
    card: VIRIGIN_LIGHT.card,
    value: VIRIGIN_LIGHT.value,
    chevron: VIRIGIN_LIGHT.chevron,
    ..LIGHT_HERO
};
const VIRIGIN_DARK_HERO: Hero = Hero {
    glow: &glow::VIRIGIN_DARK,
    wordmark: "originOS 6",
    field: HeroField::OceanCard,
    card: Rgba::rgb(255, 255, 255).with_alpha(32),
    value: VIRIGIN_DARK.value,
    chevron: VIRIGIN_DARK.chevron,
    ..DARK_HERO
};

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time pins: a single image carries exactly one style family and
    // its picker has two entries (light/dark).
    const _: () = assert!(ThemeId::ALL.len() == 2);
    const _: () = assert!(crate::widgets::THEME_PICKER_COUNT == 2);

    #[test]
    fn theme_ids_have_stable_names_and_lightness() {
        let cases = [
            (ThemeId::SkywardLight, "skyward-light", false),
            (ThemeId::SkywardDark, "skyward-dark", true),
            (ThemeId::ViriginLight, "virigin-light", false),
            (ThemeId::ViriginDark, "virigin-dark", true),
        ];
        let active = if cfg!(feature = "vi") {
            [ThemeId::ViriginLight, ThemeId::ViriginDark]
        } else {
            [ThemeId::SkywardLight, ThemeId::SkywardDark]
        };
        assert_eq!(ThemeId::ALL, active);
        for (id, name, dark) in cases {
            assert_eq!(id.as_str(), name);
            assert_eq!(ThemeId::parse(name), Some(id));
            assert_eq!(id.is_dark(), dark);
        }
        assert_eq!(ThemeId::parse("future-theme"), None);
    }

    #[test]
    fn every_identity_builds_its_own_theme() {
        let light = Theme::new(ThemeId::ALL[0], 1200, 2608, 3.0);
        let dark = Theme::new(ThemeId::ALL[1], 1200, 2608, 3.0);
        assert_eq!(light.id, ThemeId::ALL[0]);
        assert_eq!(dark.id, ThemeId::ALL[1]);
        assert_ne!(light.pal.bg, dark.pal.bg);
        assert_eq!(Theme::light(1200, 2608, 3.0).id, ThemeId::family_dark(false));
        assert_eq!(Theme::dark(1200, 2608, 3.0).id, ThemeId::family_dark(true));
    }

    #[test]
    fn active_family_owns_its_geometry() {
        let light = Theme::new(ThemeId::ALL[0], 1200, 2608, 3.0);
        #[cfg(feature = "vi")]
        {
            assert_eq!(light.style, Style::Virigin);
            assert_eq!(light.m.margin, light.m.dp(20.0));
            assert_eq!(light.m.settings_row_h, light.m.dp(50.0));
        }
        #[cfg(not(feature = "vi"))]
        {
            assert_eq!(light.style, Style::Skyward);
            assert_eq!(light.m.margin, light.m.dp(12.0));
            assert_ne!(light.m.row_h, light.m.settings_row_h);
        }
    }

    #[cfg(feature = "vi")]
    #[test]
    fn virigin_hairlines_are_lighter_thinner_gray_and_never_white() {
        let light = Theme::new(ThemeId::ViriginLight, 1200, 2608, 3.0);
        let dark = Theme::new(ThemeId::ViriginDark, 1200, 2608, 3.0);
        let hairline = light.pal.hairline;
        assert_eq!((hairline.r, hairline.g, hairline.b), (245, 245, 245));
        assert_eq!(hairline.a, 255);
        assert!(hairline.r == hairline.g && hairline.g == hairline.b);
        assert!(hairline.r > 237 && hairline.r < 255);
        assert!(light.m.divider < light.m.dp(0.5));
        assert!(light.m.divider > 0.0);
        assert_eq!((dark.pal.hairline.r, dark.pal.hairline.g, dark.pal.hairline.b), (58, 58, 58));
        assert!(dark.pal.hairline.r == dark.pal.hairline.g && dark.pal.hairline.g == dark.pal.hairline.b);

        let skyward = Theme::new(ThemeId::SkywardLight, 1200, 2608, 3.0);
        assert_eq!(skyward.m.divider, skyward.m.dp(0.5));
        assert_eq!(skyward.pal.hairline, Rgba::rgb(0, 0, 0).with_alpha(20));
    }

    #[cfg(feature = "vi")]
    #[test]
    fn vi_hero_uses_the_supplied_picture_without_a_drawn_wordmark() {
        let l = Theme::new(ThemeId::ViriginLight, 1200, 2608, 3.0);
        assert!(matches!(l.hero.field, HeroField::OceanCard));
        // The supplied PNG carries this wordmark; nothing draws it as text.
        assert_eq!(l.hero.wordmark, "originOS 6");
    }

    #[test]
    fn brightness_does_not_change_style_geometry() {
        let l = Theme::new(ThemeId::ALL[0], 1200, 2608, 3.0);
        let d = Theme::new(ThemeId::ALL[1], 1200, 2608, 3.0);
        assert_eq!(l.m.card_radius, d.m.card_radius);
        assert_eq!(l.m.margin, d.m.margin);
        assert_ne!(l.pal.bg, d.pal.bg);
        assert_eq!(ThemeId::family_dark(false), ThemeId::ALL[0]);
    }
}
