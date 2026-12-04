//! The Help menu (the ? button on the application bar): Documentation (the online book), About
//! SolidCraft (version, commit, build date, licences, attributions, fonts), the keyboard shortcuts
//! (read only), Messages (every status message of the run, #2763), and Report an Issue, which
//! opens a local editable report draft.

use crate::SolveApp;
use crate::ui_kit;
use crate::ui_kit::{Container, Surface};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const COMMIT: &str = env!("SOLIDCRAFT_COMMIT");
pub const BUILD_DATE: &str = env!("SOLIDCRAFT_BUILD_DATE");
/// The user and developer guide (docs/book). It lives in the public source repository, which
/// stays readable after the closed-source switch, so this link keeps working without a new
/// guide site. Move it to the public guide when that is published (docs/releasing.md).
pub const DOCS_URL: &str = "https://github.com/intgral-ai/intcad/blob/main/docs/book/src/SUMMARY.md";
const ATTRIBUTION: &str = include_str!("../../../ATTRIBUTION.md");
/// The Client-authored attribution statement shared with the CLI and Linux templates. It scopes
/// the pre-existing Engine texts below instead of replacing them or claiming a product-wide SPDX
/// value.
const PRODUCT_ATTRIBUTION: &str = include_str!("../../../PRODUCT-ATTRIBUTION.txt");
/// The pre-existing Engine output is upstream Platform material: keep it verbatim, but label it
/// so its broad preamble is not read as a current Client-wide grant or a complete inventory.
const UPSTREAM_NOTICES_HEADING: &str = "\
================================================================================
HISTORICAL UPSTREAM LICENCE AND NOTICE TEXTS
================================================================================
Preserved verbatim from the existing Engine calls. This is upstream Platform material,
not a Client-wide licence grant. It is not a current exhaustive inventory.
";
use solidcraft_engine::licences::{LICENSE_APACHE, LICENSE_MIT, NOTICE, THIRD_PARTY};
/// What the Assistant's page holds that is not Intcad's own (Mastra's components, the npm
/// packages they import, the fonts), with the licence texts each part ships:
/// packages/assistant-web/THIRD-PARTY-NOTICES.txt, written by that folder's build. Built in on the
/// systems whose app carries the page (apps/solidcraft/src/assistant_web.rs), so a single
/// downloaded executable carries these notices as it carries the page.
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
pub const ASSISTANT_PAGE_NOTICES: Option<&str> = Some(include_str!("../../../packages/assistant-web/THIRD-PARTY-NOTICES.txt"));
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub const ASSISTANT_PAGE_NOTICES: Option<&str> = None;

/// The platform libraries the Assistant's web view links: GTK 3 and WebKitGTK 4.1 on Linux,
/// WebView2 on Windows, WKWebView on macOS, with the LGPL/BSD texts each needs. Built in, so a
/// single downloaded executable or an AppImage carries the same notice as the packages that
/// install `packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt`.
#[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
pub const WEB_VIEW_NOTICES: Option<&str> = Some(include_str!("../../../packaging/notices/WEB-VIEW-PLATFORM-NOTICES.txt"));
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub const WEB_VIEW_NOTICES: Option<&str> = None;

/// Every licence text the program carries, as one text: the approved product statement first,
/// then the unchanged upstream Engine notices, then the separate Assistant and WebView notices.
fn all_licences() -> String {
    let mut all = String::from(PRODUCT_ATTRIBUTION);
    all.push_str("\n\n");
    all.push_str(UPSTREAM_NOTICES_HEADING);
    all.push('\n');
    all.push_str(&solidcraft_engine::licences::all());
    for notices in [WEB_VIEW_NOTICES, ASSISTANT_PAGE_NOTICES].into_iter().flatten() {
        all.push('\n');
        all.push_str(&"=".repeat(80));
        all.push('\n');
        all.push_str(notices);
    }
    all
}

#[derive(Default)]
pub struct HelpState {
    pub menu: bool,
    pub about: bool,
    /// The result of Connect AI assistants, one line per client, while its window is open.
    pub connect: Option<Vec<String>>,
    /// The GPU the window renders with (set by the host).
    pub gpu: Option<String>,
}

/// One line per fact, for bug reports.
pub fn diagnostics(app: &SolveApp) -> String {
    let renderer = if app.viewport.gpu.is_some() { "GPU" } else { "CPU" };
    let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    format!(
        "Intcad {VERSION} ({COMMIT}, built {BUILD_DATE})\nOS: {} {}\nRenderer: {renderer}{}\nWindow: {}\nDesign: {} ({}, {})",
        std::env::consts::OS,
        std::env::consts::ARCH,
        app.help.gpu.as_ref().map(|g| format!(", {g}")).unwrap_or_default(),
        if app.custom_titlebar { "custom title bar" } else { "system title bar" },
        app.session.doc.name,
        count(app.session.doc.features.len(), "feature", "features"),
        count(crate::open_meshing::session_world(&app.session).bodies.len(), "body", "bodies"),
    )
}

/// Whether a Help menu item can run now: behind an open bug report, the items that open a
/// window would cover it (#7188). Report an Issue… shows the report.
pub fn available(app: &SolveApp, item: &str) -> bool {
    app.issue_report.draft.is_none() || !matches!(item, "about" | "shortcuts" | "messages" | "crashes" | "connect" | "updates")
}

pub(crate) fn open_url(ctx: &egui::Context, url: impl ToString) {
    ctx.open_url(egui::OpenUrl::new_tab(url));
}

/// Run a Help menu item: `docs`, `about`, `updates`, `version` (the release notes), `shortcuts`, `messages`, `report`, `crashes`,
/// `connect`, `install_cli` (macOS).
pub fn run(app: &mut SolveApp, ctx: &egui::Context, item: &str) {
    app.help.menu = false;
    if !available(app, item) {
        return;
    }
    match item {
        "docs" => open_url(ctx, DOCS_URL),
        "about" => app.help.about = true,
        "version" => open_url(ctx, crate::update::release_notes_url(crate::update::current_version(), crate::update::release_build())),
        "updates" => crate::update::check_now(app, ctx),
        "shortcuts" => {
            app.keymap.open = true;
            app.keymap.read_only = true;
        }
        "crashes" => crate::crash_ui::open(app),
        "connect" => app.help.connect = Some(connect_assistants()),
        "install_cli" => {
            let (msg, error) = crate::cli_link::install_from_menu();
            app.set_status(msg, error);
        }
        "messages" => app.messages.open = true,
        "report" => {
            let dialog = app.dialog.clone();
            let error = dialog.as_ref().and_then(|d| d.error.clone()).or_else(|| app.preview.error.clone());
            crate::issue_report::begin(app, ctx, dialog.as_ref(), error.as_deref());
        }
        _ => {}
    }
}

/// Add SolidCraft's MCP server to the AI assistants installed here (`intcad-cli mcp setup`),
/// with the `intcad-cli` beside this program. One line per client.
#[cfg(not(target_arch = "wasm32"))]
fn connect_assistants() -> Vec<String> {
    use intcad_agent_setup as setup;
    let Some(cli) = crate::agent_chat::find_cli() else {
        return vec!["intcad-cli was not found next to Intcad; run `intcad-cli mcp setup` from a terminal.".into()];
    };
    let cli = cli.canonicalize().unwrap_or(cli).to_string_lossy().trim_start_matches(r"\\?\").to_owned();
    match setup::setup(&[], &setup::Env::from_process(), &cli) {
        Ok((lines, _)) => lines,
        Err(e) => vec![e],
    }
}

#[cfg(target_arch = "wasm32")]
fn connect_assistants() -> Vec<String> {
    vec!["Connecting AI assistants needs the desktop app.".into()]
}

/// The Connect AI assistants result window.
fn connect(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(lines) = app.help.connect.clone() else {
        return;
    };
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_connect_assistants"), "help", crate::i18n::tr_label("Connect AI assistants"))
        .cards(2.0)
        .actions("", "Close", None)
        .show(ctx, true, |ui| {
            ui_kit::text(
                ui,
                crate::i18n::tr_label("Restart each assistant to load the Intcad server. Each file was backed up as .bak before it changed."),
                ui_kit::Text::Note("connect_note"),
            );
            ui_kit::text(ui, &lines.join("\n"), ui_kit::Text::Report("connect", false));
        });
    if closed || action == ui_kit::Action::Cancel {
        app.help.connect = None;
    }
}

/// The Help menu under the ? button, and the About window.
pub fn show(app: &mut SolveApp, ctx: &egui::Context, anchor: egui::Pos2) {
    if app.help.menu {
        let mut pick: Option<&str> = None;
        let resp = Container::new(ctx, Surface::Popup)
            .area(egui::Id::new("sc_help_menu"))
            .fixed_pos(anchor)
            .constrain(true)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::context_menu::menu_frame(ui, |ui| {
                    for (id, label, icon) in [
                        ("docs", "Documentation", "library"),
                        ("about", "About Intcad", "help"),
                        ("updates", crate::i18n::tr("update.check_for_updates"), "update"),
                        ("shortcuts", "Keyboard Shortcuts", "list"),
                        ("messages", "Messages…", "list"),
                        ("report", "Report an Issue…", "bug_report"),
                        ("crashes", "Crash Reports…", "status_error"),
                        ("connect", "Connect AI assistants…", "settings"),
                        ("install_cli", "Install intcad-cli command", "settings"),
                    ]
                    .into_iter()
                    .filter(|(id, ..)| *id != "install_cli" || cfg!(target_os = "macos"))
                    {
                        let item = crate::context_menu::Item::action(id, label, icon).on_if(available(app, id));
                        if crate::context_menu::list_row(ui, &item).is_some() {
                            pick = Some(id);
                        }
                        // A layout without the version in the application bar lists it here.
                        if id == "about" && app.header.version == crate::toolbar::VersionPlace::HelpMenu {
                            let label = crate::i18n::format("help.version", &[("version", crate::update::current_version())]);
                            if crate::context_menu::list_row(ui, &crate::context_menu::Item::action("version", &label, "update")).is_some() {
                                pick = Some("version");
                            }
                        }
                    }
                })
            });
        if let Some(p) = pick {
            run(app, ctx, p);
        } else if ctx.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape)) && !resp.response.contains_pointer() {
            // Pressed elsewhere (the ? button toggles it itself).
            if !ctx.data(|d| d.get_temp::<bool>(egui::Id::new("sc_help_opened")).unwrap_or(false)) {
                app.help.menu = false;
            }
        }
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("sc_help_opened"), false));
    }
    about(app, ctx);
    connect(app, ctx);
    crate::crash_ui::show(app, ctx);
    crate::messages::show(app, ctx);
}

fn about(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.help.about {
        return;
    }
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_about"), "help", crate::i18n::tr_label("About SolidCraft"))
        .cards(2.0)
        .actions("", "Close", None)
        .show(ctx, true, |ui| {
            ui_kit::text(
                ui,
                &crate::i18n::format("help.build", &[("version", VERSION), ("commit", COMMIT), ("date", BUILD_DATE)]),
                ui_kit::Text::Report("version", false),
            );
            ui_kit::text(ui, PRODUCT_ATTRIBUTION, ui_kit::Text::Note("description"));
            let copy = ui_kit::button(ui, crate::i18n::tr_label("Copy diagnostic information"), ui_kit::Button::Normal);
            crate::scenario::publish_target("about:copy_diagnostics", copy.rect);
            if copy.clicked() {
                ctx.copy_text(diagnostics(app));
            }
            egui::ScrollArea::vertical().max_height(crate::theme::Tokens::get().control_height * 15.0).show(ui, |ui| {
                ui_kit::section(ui, "attributions", crate::i18n::tr("help.attributions"), false, |ui| {
                    ui_kit::text(ui, ATTRIBUTION, ui_kit::Text::Report("attributions", false));
                });
                ui_kit::section(ui, "fonts", crate::i18n::tr("help.fonts"), false, |ui| {
                    ui_kit::text(ui, crate::i18n::tr("help.font_details"), ui_kit::Text::Report("fonts", false));
                });
                ui_kit::section(ui, "licences", crate::i18n::tr("help.licences"), false, |ui| {
                    ui_kit::section(ui, "notice", crate::i18n::tr("help.notice"), false, |ui| {
                        ui_kit::text(ui, UPSTREAM_NOTICES_HEADING, ui_kit::Text::Note("historical_notice"));
                        ui_kit::text(ui, NOTICE, ui_kit::Text::Report("notice", false));
                    });
                    for (id, title, text) in [("mit", "help.mit", LICENSE_MIT), ("apache", "help.apache", LICENSE_APACHE)] {
                        ui_kit::section(ui, id, crate::i18n::tr(title), false, |ui| {
                            ui_kit::text(ui, text, ui_kit::Text::Report(id, false));
                        });
                    }
                    ui_kit::section(ui, "third_party", crate::i18n::tr("help.third_party"), false, |ui| {
                        ui_kit::text(ui, UPSTREAM_NOTICES_HEADING, ui_kit::Text::Note("historical_third_party"));
                        if ui_kit::button(ui, crate::i18n::tr_label("Copy all licences"), ui_kit::Button::Normal).clicked() {
                            ctx.copy_text(all_licences());
                        }
                        ui_kit::text_lines(ui, "sc_third_party", THIRD_PARTY);
                    });
                });
                if ASSISTANT_PAGE_NOTICES.is_some() {
                    ui_kit::section(ui, "assistant_page_notices", crate::i18n::tr_label("Assistant page notices"), false, |ui| {
                        if let Some(notices) = ASSISTANT_PAGE_NOTICES {
                            ui_kit::text_lines(ui, "sc_assistant_page_notices", notices);
                        }
                    });
                }
                if WEB_VIEW_NOTICES.is_some() {
                    ui_kit::section(ui, "web_view_notices", crate::i18n::tr_label("Web view notices"), false, |ui| {
                        if let Some(notices) = WEB_VIEW_NOTICES {
                            ui_kit::text_lines(ui, "sc_web_view_notices", notices);
                        }
                    });
                }
            });
        });
    if closed || action == ui_kit::Action::Cancel {
        app.help.about = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_knows_its_build_and_diagnostics_say_where_it_runs() {
        assert!(!COMMIT.is_empty() && BUILD_DATE.len() == 10, "{COMMIT} {BUILD_DATE}");
        assert!(ATTRIBUTION.contains("ATTRIBUTION") || ATTRIBUTION.contains("Attribution"));
        let app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        let d = diagnostics(&app);
        assert!(d.contains(VERSION) && d.contains(std::env::consts::OS) && d.contains("Renderer: CPU"), "{d}");
    }

    /// The app that carries the Assistant's page carries the page's third-party notices too.
    #[test]
    fn the_assistant_pages_notices_are_built_in_where_the_page_is() {
        let carries = cfg!(any(target_os = "windows", target_os = "linux", target_os = "macos"));
        assert_eq!(ASSISTANT_PAGE_NOTICES.is_some(), carries);
        if let Some(notices) = ASSISTANT_PAGE_NOTICES {
            assert!(notices.contains("Apache License") && notices.contains("SIL Open Font License"));
            assert!(all_licences().ends_with(notices));
        }
    }

    /// The approved statement leads the copied notice text; the upstream Engine body and the
    /// separate Assistant and WebView notices remain byte-for-byte substrings of it.
    #[test]
    fn the_product_statement_leads_unchanged_upstream_and_gui_notices() {
        let all = all_licences();
        assert!(all.starts_with(PRODUCT_ATTRIBUTION));
        assert!(all.contains("HISTORICAL UPSTREAM LICENCE AND NOTICE TEXTS"));
        assert!(all.contains("not a current exhaustive inventory"));
        let upstream = solidcraft_engine::licences::all();
        assert!(all.contains(upstream.as_str()), "upstream Engine notices changed");
        for notices in [WEB_VIEW_NOTICES, ASSISTANT_PAGE_NOTICES].into_iter().flatten() {
            assert!(all.contains(notices), "a separate GUI notice was changed or dropped");
        }
    }

    /// One feature and one body are counted in the singular (#9085), more in the plural.
    #[test]
    fn diagnostics_count_one_feature_and_one_body_in_the_singular() {
        let mut app = SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        assert!(diagnostics(&app).ends_with("(0 features, 0 bodies)"), "{}", diagnostics(&app));
        app.session.execute("solid.box", &serde_json::json!({"length": 10, "width": 10, "height": 10})).unwrap();
        assert!(diagnostics(&app).ends_with("(1 feature, 1 body)"), "{}", diagnostics(&app));
        app.session.execute("solid.box", &serde_json::json!({"length": 10, "width": 10, "height": 10, "corner": [30, 0, 0]})).unwrap();
        assert!(diagnostics(&app).ends_with("(2 features, 2 bodies)"), "{}", diagnostics(&app));
    }
}
