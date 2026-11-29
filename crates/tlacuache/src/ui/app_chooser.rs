//! «Abrir con → Otra aplicación…» para carpetas (10.1). El selector del
//! sistema (portal) solo ofrece las apps que declaran abrir carpetas
//! (`inode/directory`), y editores como VS Code no lo hacen: aquí se
//! muestran todas las apps instaladas.

// shortcut: GtkAppChooserWidget está obsoleto desde GTK 4.10 sin reemplazo;
// si GTK lo quita, cambiarlo por una lista propia de `gio::AppInfo::all()`.
#![allow(deprecated)]

use adw::prelude::*;
use gtk::{gio, glib};

use crate::strings;

/// Pide una app para abrir algo de tipo `content_type` y llama a
/// `on_chosen` con la elegida (doble clic o «Abrir»).
pub fn choose_app(
    parent: &impl IsA<gtk::Widget>,
    content_type: &str,
    on_chosen: impl Fn(gio::AppInfo) + 'static,
) {
    let chooser = gtk::AppChooserWidget::new(content_type);
    chooser.set_show_default(true);
    chooser.set_show_recommended(true);
    chooser.set_show_all(true);
    chooser.set_vexpand(true);

    let dialog = adw::Dialog::builder()
        .title(strings::OPEN_WITH)
        .content_width(420)
        .content_height(520)
        .build();
    let open = gtk::Button::with_label(strings::ACTION_OPEN);
    open.add_css_class("suggested-action");
    let header = adw::HeaderBar::new();
    header.pack_end(&open);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&chooser));
    dialog.set_child(Some(&toolbar));

    let on_chosen = std::rc::Rc::new(on_chosen);
    let choose = glib::clone!(
        #[weak]
        dialog,
        #[weak]
        chooser,
        #[strong]
        on_chosen,
        move || {
            if let Some(app) = chooser.app_info() {
                dialog.close();
                on_chosen(app);
            }
        }
    );
    let activate = choose.clone();
    chooser.connect_application_activated(move |_, _| activate());
    open.connect_clicked(move |_| choose());
    dialog.present(Some(parent));
}
