use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::{env, fs};
use toml::{Table, Value};

/// A language the pages speak: what the code calls it, the locale its file
/// in `locales` is named after, and what it is.
struct Language {
    variant: &'static str,
    tag: &'static str,
    doc: &'static str,
}

const fn language(variant: &'static str, tag: &'static str, doc: &'static str) -> Language {
    Language { variant, tag, doc }
}

/// The languages, in the order the language page lists them.
const LANGUAGES: &[Language] = &[
    language("Hans", "zh-Hans", "Chinese in simplified characters, as mainland China writes it."),
    language("Hant", "zh-Hant", "Chinese in traditional characters, as Taiwan writes it."),
    language("En", "en", "English."),
    language("Tr", "tr", "Turkish."),
    language("Ru", "ru", "Russian."),
    language("Uk", "uk", "Ukrainian."),
    language("Es", "es", "Spanish, as Spain and Latin America both read it."),
    language("PtBr", "pt-BR", "Portuguese, as Brazil writes it."),
    language("Id", "id", "Indonesian."),
    language("Vi", "vi", "Vietnamese."),
    language("De", "de", "German."),
    language("Fr", "fr", "French."),
    language("It", "it", "Italian."),
    language("Pl", "pl", "Polish."),
    language("Ja", "ja", "Japanese."),
];

/// The language every other is held to: each has its texts, with the same
/// values named in them, and the code that is written shows its words.
const REFERENCE: &str = "en";

/// The count a text that differs by number is chosen and written with.
const COUNT: &str = "n";

/// What a language file gives under a name.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Message {
    /// A text, with the values it names in braces.
    Text(String),
    /// A text for each of the forms the language's numbers take, by the
    /// form's name in CLDR.
    Plural(BTreeMap<String, String>),
    /// Something the language does or does not do.
    Flag(bool),
}

/// A language file: the language's name written in it, and its messages by
/// the tables they are under and their own names.
struct Catalog {
    name: String,
    messages: BTreeMap<Vec<String>, Message>,
}

/// The forms CLDR knows numbers to take, as language files and
/// `PluralCategory` name them.
const FORMS: [(&str, PluralCategory); 6] = [
    ("zero", PluralCategory::Zero),
    ("one", PluralCategory::One),
    ("two", PluralCategory::Two),
    ("few", PluralCategory::Few),
    ("many", PluralCategory::Many),
    ("other", PluralCategory::Other),
];

/// Select the About hero for this build.
///
/// `Main_About.png` is required. PD2141 builds use `2141_About.png` when a
/// valid per-model image is supplied; missing or malformed per-model images
/// fall back to `Main_About`. `SKYWARD_ABOUT_IMAGE`, when set, is strict.
pub fn select_about_asset(manifest_dir: &Path, out_dir: &Path, env: &BTreeMap<String, String>) -> Result<PathBuf, String> {
    let images = manifest_dir.join("resources").join("images");
    let main_source = images.join("Main_About.png");
    if !main_source.is_file() {
        return Err(format!("Main_About.png is required at {}", main_source.display()));
    }
    if !valid_png(&main_source) {
        return Err(format!("Main_About.png is not a supported PNG at {}", main_source.display()));
    }

    let explicit = env.get("SKYWARD_ABOUT_IMAGE").map(|s| s.trim()).filter(|s| !s.is_empty()).map(PathBuf::from);
    let source = if let Some(explicit) = explicit {
        let explicit = if explicit.is_absolute() { explicit } else { manifest_dir.join(explicit) };
        if !explicit.is_file() {
            return Err(format!("SKYWARD_ABOUT_IMAGE does not name an existing file: {}", explicit.display()));
        }
        if !valid_png(&explicit) {
            return Err(format!("SKYWARD_ABOUT_IMAGE is not a supported PNG: {}", explicit.display()));
        }
        explicit
    } else if is_pd2141_build(env) {
        per_model_2141_candidates(&images, env).into_iter().find(|p| p.is_file()).filter(|p| valid_png(p)).unwrap_or(main_source.clone())
    } else {
        main_source.clone()
    };

    fs::create_dir_all(out_dir).map_err(|e| format!("make {}: {e}", out_dir.display()))?;
    let output = out_dir.join("about-hero.png");
    fs::copy(&source, &output).map_err(|e| format!("copy {} to {}: {e}", source.display(), output.display()))?;
    Ok(output)
}

fn per_model_2141_candidates(images: &Path, env: &BTreeMap<String, String>) -> Vec<PathBuf> {
    let mut candidates = vec![
        images.join("models").join("PD2141").join("2141_About.png"),
        images.join("PD2141").join("2141_About.png"),
        images.join("PD2141_2141_About.png"),
        images.join("PD2141_About.png"),
    ];
    if let Some(asset_dir) = env.get("SKYWARD_ABOUT_ASSET_DIR").map(|s| s.trim()).filter(|s| !s.is_empty()).map(PathBuf::from) {
        let asset_dir = if asset_dir.is_absolute() { asset_dir } else { images.join(asset_dir) };
        candidates.extend([
            asset_dir.join("PD2141").join("2141_About.png"),
            asset_dir.join("PD2141_2141_About.png"),
            asset_dir.join("PD2141_About.png"),
            asset_dir.join("2141_About.png"),
            asset_dir.join("PD2141").join("PD2141_2141_About.png"),
        ]);
    }
    candidates
}

fn is_pd2141_build(env: &BTreeMap<String, String>) -> bool {
    ["SKYWARD_MODEL", "SKYWARD_DEVICE", "SKYWARD_TARGET", "PRODUCT", "DEVICE", "TARGET_PRODUCT"]
        .iter()
        .filter_map(|key| env.get(*key))
        .any(|value| is_pd2141_value(value))
}

/// Conservative model-name normalization shared with runtime recognition.
pub fn normalize_model(value: &str) -> String { model_tokens(value).join(" ") }

fn model_tokens(value: &str) -> Vec<String> {
    value
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_lowercase())
        .collect()
}

fn is_pd2141_value(value: &str) -> bool {
    let tokens = model_tokens(value);
    let has = |wanted: &str| tokens.iter().any(|token| token == wanted);
    let pd2141 = has("pd2141")
        || has("pd2141a")
        || tokens.windows(2).any(|w| w == ["pd", "2141"])
        || tokens.iter().any(|token| token == "2141")
        || has("vivo2141"); // harmless fallback; punctuation splits `vivo`,`2141` above.
    let v2141a = has("v2141a");
    let iqoo8pro = has("iqoo8pro")
        || tokens.windows(3).any(|w| w == ["iqoo", "8", "pro"]);
    // `vivo/2141` and `vivo/PD2141` reach the checks above; no other vendor alias matches.
    pd2141 || v2141a || iqoo8pro || tokens.windows(2).any(|w| w[0] == "vivo" && w[1] == "2141")
}

fn valid_png(path: &Path) -> bool {
    let Ok(data) = fs::read(path) else { return false };
    let Ok(mut reader) = png::Decoder::new(std::io::Cursor::new(data)).read_info() else { return false };
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let Ok(info) = reader.next_frame(&mut buf) else { return false };
    info.bit_depth == png::BitDepth::Eight
        && matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        && info.width > 0
        && info.height > 0
        && buf.len() >= info.buffer_size()
}

fn main() {
    let manifest_dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).to_path_buf();
    let out_dir = Path::new(&env::var("OUT_DIR").unwrap()).to_path_buf();
    let environment: BTreeMap<String, String> = env::vars().collect();
    let images = manifest_dir.join("resources").join("images");
    let main_about = images.join("Main_About.png");
    println!("cargo:rerun-if-changed={}", main_about.display());
    println!("cargo:rerun-if-changed={}", images.join("models").display());
    println!("cargo:rerun-if-changed={}", images.join("models").join("PD2141").join("2141_About.png").display());
    println!("cargo:rerun-if-changed={}", images.join("PD2141").join("2141_About.png").display());
    for key in [
        "SKYWARD_MODEL",
        "SKYWARD_DEVICE",
        "SKYWARD_TARGET",
        "PRODUCT",
        "DEVICE",
        "TARGET_PRODUCT",
        "SKYWARD_ABOUT_IMAGE",
        "SKYWARD_ABOUT_ASSET_DIR",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    if let Some(path) = environment.get("SKYWARD_ABOUT_IMAGE").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let path = PathBuf::from(path);
        println!("cargo:rerun-if-changed={}", if path.is_absolute() { path.display().to_string() } else { manifest_dir.join(path).display().to_string() });
    }
    if let Some(dir) = environment.get("SKYWARD_ABOUT_ASSET_DIR").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let dir = PathBuf::from(dir);
        let dir = if dir.is_absolute() { dir } else { images.join(dir) };
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    select_about_asset(&manifest_dir, &out_dir, &environment).unwrap_or_else(|e| panic!("select About asset: {e}"));

    let folder = manifest_dir.join("locales");
    println!("cargo:rerun-if-changed={}", folder.display());
    let known: BTreeSet<String> = LANGUAGES.iter().map(|l| format!("{}.toml", l.tag)).collect();
    for entry in fs::read_dir(&folder).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(known.contains(&name), "locales/{name} is not the file of a language the pages speak");
    }
    let catalogs: Vec<Catalog> = LANGUAGES.iter().map(|l| read(&folder.join(format!("{}.toml", l.tag)), l.tag)).collect();
    let reference = &catalogs[LANGUAGES.iter().position(|l| l.tag == REFERENCE).unwrap()];
    for (language, catalog) in LANGUAGES.iter().zip(&catalogs) {
        check(language, catalog, reference);
    }
    let out = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out).join("lang.rs"), languages(&catalogs).to_string()).unwrap();
    fs::write(Path::new(&out).join("texts.rs"), texts(&catalogs, reference).to_string()).unwrap();
}

/// Read the file of the language `tag`.
fn read(path: &Path, tag: &str) -> Catalog {
    let source = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let mut table: Table = source.parse().unwrap_or_else(|e| panic!("{tag}.toml: {e}"));
    let name = match table.remove("name") {
        Some(Value::String(name)) => name,
        other => panic!("{tag}.toml: `name` is to be the language's name, written in it, and is {other:?}"),
    };
    let mut messages = BTreeMap::new();
    for (key, value) in &table {
        match value {
            Value::Table(inner) if !is_plural(inner) => flatten(tag, &mut vec![key.clone()], inner, &mut messages),
            _ => panic!("{tag}.toml: `{key}` is to be a table of texts"),
        }
    }
    Catalog { name, messages }
}

/// Whether a table gives one text in the forms numbers take, and not texts
/// under their names.
fn is_plural(table: &Table) -> bool {
    table.contains_key("other") && table.iter().all(|(key, value)| FORMS.iter().any(|(form, _)| *form == key.as_str()) && value.is_str())
}

fn flatten(tag: &str, path: &mut Vec<String>, table: &Table, out: &mut BTreeMap<Vec<String>, Message>) {
    for (key, value) in table {
        path.push(key.clone());
        let at = path.join(".");
        assert!(syn::parse_str::<syn::Ident>(key).is_ok(), "{tag}.toml: `{at}` is not a name the code can call it by");
        assert!(*key == key.to_lowercase(), "{tag}.toml: `{at}` is to be written in small letters");
        match value {
            Value::String(text) => {
                out.insert(path.clone(), Message::Text(text.clone()));
            }
            Value::Boolean(flag) => {
                out.insert(path.clone(), Message::Flag(*flag));
            }
            Value::Table(inner) if is_plural(inner) => {
                let forms = inner.iter().map(|(form, text)| (form.clone(), text.as_str().unwrap().to_string())).collect();
                out.insert(path.clone(), Message::Plural(forms));
            }
            Value::Table(inner) => flatten(tag, path, inner, out),
            other => panic!("{tag}.toml: `{at}` is neither a text, a switch nor a table, but {other:?}"),
        }
        path.pop();
    }
}

/// The values a text names in braces, in the order it first names each. A
/// brace written twice stands for itself.
fn values(tag: &str, at: &str, text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
            }
            '{' => {
                let name: String = chars.by_ref().take_while(|&c| c != '}').collect();
                assert!(syn::parse_str::<syn::Ident>(&name).is_ok(), "{tag}.toml: `{at}` names {{{name}}}, which is not a value's name");
                if !names.contains(&name) {
                    names.push(name);
                }
            }
            '}' => panic!("{tag}.toml: `{at}` closes a brace it did not open"),
            _ => {}
        }
    }
    names
}

/// The values a message names, in the order it first names each: a text
/// that differs by number names its count first, and the rest as its form
/// for every other number does.
fn message_values(tag: &str, at: &str, message: &Message) -> Vec<String> {
    match message {
        Message::Text(text) => values(tag, at, text),
        Message::Plural(forms) => {
            let mut names = vec![COUNT.to_string()];
            for text in std::iter::once(&forms["other"]).chain(forms.values()) {
                for name in values(tag, at, text) {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            names
        }
        Message::Flag(_) => Vec::new(),
    }
}

/// The forms the numbers of the language `tag` take.
fn forms_of(tag: &str) -> BTreeSet<String> {
    let locale = Locale::try_from_str(tag).unwrap_or_else(|e| panic!("{tag} is not a locale: {e}"));
    let rules = PluralRules::try_new_cardinal(locale.into()).unwrap_or_else(|e| panic!("the plural rules of {tag}: {e}"));
    rules.categories().map(|c| FORMS.iter().find(|(_, form)| *form == c).unwrap().0.to_string()).collect()
}

/// Hold a language's file to the reference's: the same messages, each of
/// the same kind and naming the same values, and a text that differs by
/// number written in just the forms the language's numbers take.
fn check(language: &Language, catalog: &Catalog, reference: &Catalog) {
    let tag = language.tag;
    let name = |path: &Vec<String>| path.join(".");
    let missing: Vec<String> = reference.messages.keys().filter(|k| !catalog.messages.contains_key(*k)).map(name).collect();
    assert!(missing.is_empty(), "{tag}.toml lacks what {REFERENCE}.toml has: {}", missing.join(", "));
    let extra: Vec<String> = catalog.messages.keys().filter(|k| !reference.messages.contains_key(*k)).map(name).collect();
    assert!(extra.is_empty(), "{tag}.toml has what {REFERENCE}.toml lacks: {}", extra.join(", "));
    let forms = forms_of(tag);
    for (path, message) in &catalog.messages {
        let at = name(path);
        let theirs = &reference.messages[path];
        assert!(
            std::mem::discriminant(message) == std::mem::discriminant(theirs),
            "{tag}.toml: `{at}` is not of the kind it is in {REFERENCE}.toml"
        );
        let sorted = |m: &Message, tag: &str| message_values(tag, &at, m).into_iter().collect::<BTreeSet<String>>();
        let (named, wanted) = (sorted(message, tag), sorted(theirs, REFERENCE));
        assert!(named == wanted, "{tag}.toml: `{at}` names {named:?}, and in {REFERENCE}.toml it names {wanted:?}");
        if let Message::Plural(written) = message {
            let written: BTreeSet<String> = written.keys().cloned().collect();
            assert!(written == forms, "{tag}.toml: `{at}` is written for {written:?}, and the language's numbers take the forms {forms:?}");
        }
    }
}

/// The languages as the code has them.
fn languages(catalogs: &[Catalog]) -> TokenStream {
    let count = LANGUAGES.len();
    let variants: Vec<_> = LANGUAGES.iter().map(|l| format_ident!("{}", l.variant)).collect();
    let docs = LANGUAGES.iter().map(|l| l.doc);
    let tags = LANGUAGES.iter().map(|l| l.tag);
    let names = catalogs.iter().map(|c| c.name.as_str());
    quote! {
        /// A language the pages speak.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Lang {
            #(#[doc = #docs] #variants,)*
        }

        impl Lang {
            /// How many languages the pages speak.
            pub const COUNT: usize = #count;

            /// The languages, in the order the language page lists them.
            pub const ALL: [Lang; #count] = [#(Lang::#variants),*];

            /// The language as a locale, which [`Lang::for_locale`] reads
            /// back, and which its file of texts is named after.
            pub const fn tag(self) -> &'static str {
                match self {
                    #(Lang::#variants => #tags,)*
                }
            }

            /// The language's name, written in it.
            pub const fn name(self) -> &'static str {
                match self {
                    #(Lang::#variants => #names,)*
                }
            }
        }
    }
}

/// The messages under one table: its own, and the tables under it.
#[derive(Default)]
struct Module {
    messages: Vec<TokenStream>,
    modules: BTreeMap<String, Module>,
}

impl Module {
    fn tokens(&self) -> TokenStream {
        let messages = &self.messages;
        let modules = self.modules.iter().map(|(name, module)| {
            let (name, inner) = (format_ident!("{name}"), module.tokens());
            quote! { pub mod #name { #inner } }
        });
        quote! { #(#messages)* #(#modules)* }
    }
}

/// The texts as the code has them: a table as a module, a text that names
/// no value as a constant holding it in every language, one that names
/// values as a function that writes it with them, and a switch as a
/// constant holding how each language has it.
fn texts(catalogs: &[Catalog], reference: &Catalog) -> TokenStream {
    let mut root = Module::default();
    for (path, theirs) in &reference.messages {
        let (key, tables) = path.split_last().unwrap();
        let module = tables.iter().fold(&mut root, |module, table| module.modules.entry(table.clone()).or_default());
        let at = path.join(".");
        let each: Vec<&Message> = catalogs.iter().map(|c| &c.messages[path]).collect();
        module.messages.push(match theirs {
            Message::Flag(_) => {
                let name = format_ident!("{}", key.to_uppercase());
                let flags = each.iter().map(|m| matches!(m, Message::Flag(true)));
                quote! { pub const #name: [bool; crate::lang::Lang::COUNT] = [#(#flags),*]; }
            }
            Message::Text(text) if values(REFERENCE, &at, text).is_empty() => {
                let name = format_ident!("{}", key.to_uppercase());
                let written = each.iter().map(|m| match m {
                    Message::Text(text) => unbraced(text),
                    _ => unreachable!("checked to be a text"),
                });
                quote! {
                    #[doc = #text]
                    pub const #name: crate::lang::Text = [#(#written),*];
                }
            }
            Message::Text(text) => {
                let name = format_ident!("{key}");
                let given = values(REFERENCE, &at, text).into_iter().map(|v| format_ident!("{v}"));
                let arms = LANGUAGES.iter().zip(&each).map(|(l, m)| {
                    let variant = format_ident!("{}", l.variant);
                    let Message::Text(text) = m else { unreachable!("checked to be a text") };
                    quote! { crate::lang::Lang::#variant => format!(#text) }
                });
                quote! {
                    #[doc = #text]
                    pub fn #name(l: crate::lang::Lang, #(#given: impl ::core::fmt::Display),*) -> String {
                        match l {
                            #(#arms,)*
                        }
                    }
                }
            }
            Message::Plural(forms) => {
                let name = format_ident!("{key}");
                let doc = &forms["other"];
                let count = format_ident!("{COUNT}");
                let given = message_values(REFERENCE, &at, theirs).into_iter().skip(1).map(|v| format_ident!("{v}"));
                let arms = LANGUAGES.iter().zip(&each).flat_map(|(l, m)| {
                    let variant = format_ident!("{}", l.variant);
                    let Message::Plural(forms) = m else { unreachable!("checked to differ by number") };
                    let special = forms.iter().filter(|(form, _)| *form != "other").map(|(form, text)| {
                        let form = format_ident!("{}", FORMS.iter().find(|(name, _)| *name == form.as_str()).map(|(_, c)| format!("{c:?}")).unwrap());
                        let written = written(l.tag, &at, text);
                        quote! { (crate::lang::Lang::#variant, ::icu_plurals::PluralCategory::#form) => #written }
                    });
                    let other = written(l.tag, &at, &forms["other"]);
                    special.chain(std::iter::once(quote! { (crate::lang::Lang::#variant, _) => #other })).collect::<Vec<_>>()
                });
                quote! {
                    #[doc = #doc]
                    pub fn #name(l: crate::lang::Lang, #count: u64, #(#given: impl ::core::fmt::Display),*) -> String {
                        match (l, l.plural(#count)) {
                            #(#arms,)*
                        }
                    }
                }
            }
        });
    }
    root.tokens()
}

/// A text that names no value, as it reads: with each brace written twice
/// as the one it stands for.
fn unbraced(text: &str) -> String {
    text.replace("{{", "{").replace("}}", "}")
}

/// The code that writes one form of a text that differs by number: made
/// of the values it names, or as it stands where it names none.
fn written(tag: &str, at: &str, text: &str) -> TokenStream {
    match values(tag, at, text).is_empty() {
        true => {
            let text = unbraced(text);
            quote! { String::from(#text) }
        }
        false => quote! { format!(#text) },
    }
}

#[cfg(test)]
mod about_asset_tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = Path::new(&env::var("OUT_DIR").unwrap()).join(format!("about-asset-{name}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn case(name: &str) -> (PathBuf, PathBuf) {
        let root = scratch(name);
        let manifest = root.join("manifest");
        let images = manifest.join("resources").join("images");
        fs::create_dir_all(&images).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources").join("images").join("Main_About.png");
        fs::copy(source, images.join("Main_About.png")).unwrap();
        let out = root.join("out");
        fs::create_dir_all(&out).unwrap();
        (manifest, out)
    }

    fn per_model_2141() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("images")
            .join("models")
            .join("PD2141")
            .join("2141_About.png")
    }

    fn case_pd2141(name: &str) -> (PathBuf, PathBuf) {
        let (manifest, out) = case(name);
        let model_dir = manifest.join("resources").join("images").join("models").join("PD2141");
        fs::create_dir_all(&model_dir).unwrap();
        fs::copy(per_model_2141(), model_dir.join("2141_About.png")).unwrap();
        (manifest, out)
    }

    #[test]
    fn about_uses_main_asset_by_default() {
        let (manifest, out) = case("default");
        let output = select_about_asset(&manifest, &out, &BTreeMap::new()).unwrap();
        assert_eq!(output, out.join("about-hero.png"));
        let main = manifest.join("resources").join("images").join("Main_About.png");
        assert_eq!(fs::read(output).unwrap(), fs::read(main).unwrap());
    }

    #[test]
    fn about_selects_2141_for_pd2141() {
        let (manifest, out) = case_pd2141("pd2141");
        let mut env = BTreeMap::new();
        env.insert("SKYWARD_MODEL".into(), "PD2141".into());
        let output = select_about_asset(&manifest, &out, &env).unwrap();
        let wanted = per_model_2141();
        assert_eq!(fs::read(output).unwrap(), fs::read(wanted).unwrap());
    }

    #[test]
    fn about_pd2141_aliases_and_environment_keys() {
        let aliases = [
            "PD2141",
            "V2141A",
            "iQOO 8 Pro",
            "2141",
            "pd2141",
            "PD-2141",
            "pd_2141",
            "vivo/PD2141",
            "PD2141/PD2141",
            "PD2141:14",
            "V2141A",
            "PD2141_A",
        ];
        let keys = ["SKYWARD_MODEL", "SKYWARD_DEVICE", "SKYWARD_TARGET", "PRODUCT", "DEVICE", "TARGET_PRODUCT"];
        let wanted = fs::read(per_model_2141()).unwrap();
        for key in keys {
            for alias in aliases {
                let (manifest, out) = case_pd2141(&format!("{key}-{alias}").replace(['/', ' ', ':', '-', '_'], "-"));
                let mut env = BTreeMap::new();
                env.insert(key.into(), alias.into());
                let output = select_about_asset(&manifest, &out, &env).unwrap();
                assert_eq!(fs::read(output).unwrap(), wanted, "{key}={alias}");
            }
        }
    }

    #[test]
    fn about_unknown_model_falls_back_to_main() {
        let unknown = ["PD2408", "socrates", "nezha", "ishtar", "houji", "dada", "", "garbage", "V2408A", "PD2141X"];
        let (manifest, _) = case("unknown-source");
        let main = manifest.join("resources").join("images").join("Main_About.png");
        let wanted = fs::read(main).unwrap();
        for value in unknown {
            let (manifest, out) = case(&format!("unknown-{}", value.replace(['/', ' ', ':', '-', '_'], "-")));
            let mut env = BTreeMap::new();
            env.insert("SKYWARD_MODEL".into(), value.into());
            let output = select_about_asset(&manifest, &out, &env).unwrap();
            assert_eq!(fs::read(output).unwrap(), wanted, "value={value}");
        }
    }

    #[test]
    fn about_per_model_directory_and_explicit_override() {
        let (manifest, out) = case("overrides");
        let root = out.parent().unwrap();
        let asset_dir = root.join("assets");
        let model_dir = asset_dir.join("PD2141");
        fs::create_dir_all(&model_dir).unwrap();
        fs::copy(per_model_2141(), model_dir.join("2141_About.png")).unwrap();
        let wanted_per_model = fs::read(per_model_2141()).unwrap();

        let mut env = BTreeMap::new();
        env.insert("SKYWARD_MODEL".into(), "PD2141".into());
        env.insert("SKYWARD_ABOUT_ASSET_DIR".into(), asset_dir.to_string_lossy().into_owned());
        let output = select_about_asset(&manifest, &out, &env).unwrap();
        assert_eq!(fs::read(output).unwrap(), wanted_per_model);

        let flat_per_model = asset_dir.join("PD2141_2141_About.png");
        fs::copy(per_model_2141(), &flat_per_model).unwrap();
        fs::remove_file(model_dir.join("2141_About.png")).unwrap();
        let output = select_about_asset(&manifest, &out, &env).unwrap();
        assert_eq!(fs::read(output).unwrap(), wanted_per_model);

        let explicit = root.join("explicit.png");
        let wanted_explicit = fs::read(manifest.join("resources").join("images").join("Main_About.png")).unwrap();
        fs::write(&explicit, &wanted_explicit).unwrap();
        let mut explicit_env = env.clone();
        explicit_env.insert("SKYWARD_ABOUT_IMAGE".into(), explicit.to_string_lossy().into_owned());
        let output = select_about_asset(&manifest, &out, &explicit_env).unwrap();
        assert_eq!(fs::read(output).unwrap(), wanted_explicit);
    }

    #[test]
    fn about_per_model_malformed_or_missing_falls_back_to_main_but_explicit_override_errors() {
        let (manifest, out) = case("malformed");
        let main = manifest.join("resources").join("images").join("Main_About.png");
        let wanted_main = fs::read(&main).unwrap();
        let asset_dir = out.parent().unwrap().join("assets");
        let model_dir = asset_dir.join("PD2141");
        fs::create_dir_all(&model_dir).unwrap();

        let mut env = BTreeMap::new();
        env.insert("SKYWARD_MODEL".into(), "PD2141".into());
        env.insert("SKYWARD_ABOUT_ASSET_DIR".into(), asset_dir.to_string_lossy().into_owned());

        // Missing per-model asset.
        let output = select_about_asset(&manifest, &out, &env).unwrap();
        assert_eq!(fs::read(output).unwrap(), wanted_main);

        // Malformed per-model asset.
        fs::write(model_dir.join("2141_About.png"), b"not a png").unwrap();
        let output = select_about_asset(&manifest, &out, &env).unwrap();
        assert_eq!(fs::read(output).unwrap(), wanted_main);

        // Explicit overrides are strict.
        let bad = out.parent().unwrap().join("bad-explicit.png");
        fs::write(&bad, b"not a png").unwrap();
        let mut explicit_env = env.clone();
        explicit_env.insert("SKYWARD_ABOUT_IMAGE".into(), bad.to_string_lossy().into_owned());
        assert!(select_about_asset(&manifest, &out, &explicit_env).is_err());

        let mut missing_env = env.clone();
        missing_env.insert("SKYWARD_ABOUT_IMAGE".into(), out.parent().unwrap().join("missing.png").to_string_lossy().into_owned());
        assert!(select_about_asset(&manifest, &out, &missing_env).is_err());
    }

    #[test]
    fn about_main_asset_missing_or_malformed_reports_error_and_source_is_rgba() {
        let (manifest, out) = case("main-required");
        let main = manifest.join("resources").join("images").join("Main_About.png");
        let original = fs::read(&main).unwrap();

        // Real source PNG is RGBA; preserve it byte-for-byte.
        let mut reader = png::Decoder::new(std::io::Cursor::new(&original)).read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgba);
        assert_eq!(info.bit_depth, png::BitDepth::Eight);
        assert_eq!((info.width, info.height), (1248, 824));

        fs::remove_file(&main).unwrap();
        assert!(select_about_asset(&manifest, &out, &BTreeMap::new()).is_err());
    }
}
