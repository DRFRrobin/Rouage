//! Carnet d'adresses : garages, centres de contrôle technique, assureurs.

use rouage_core::input::non_empty;
use rouage_core::provider::is_plausible_email;
use rouage_core::{Provider, ProviderKind};
use slint::{ModelRc, SharedString, VecModel};

use super::{Ctx, Editor, Msg, State, done};
use crate::{AppWindow, ProviderForm, ProviderRow};

pub(super) fn install(ui: &AppWindow, ctx: &Ctx) {
    ui.on_email_ok(|e| e.trim().is_empty() || is_plausible_email(&e));

    let c = ctx.clone();
    ui.on_show_address_book(move || {
        c.run(|st, ui| {
            ui.set_editor(Editor::NONE);
            ui.set_section(1);
            refresh(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_filter_providers(move |text, kind| {
        c.run(|st, ui| {
            st.provider_search = text.to_string();
            st.provider_kind = usize::try_from(kind - 1)
                .ok()
                .and_then(|i| ProviderKind::ALL.get(i).copied());
            refresh(st, ui);
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_new_provider(move || {
        c.run(|st, ui| {
            let kind = st.provider_kind.unwrap_or(ProviderKind::Garage);
            ui.set_provider_form(form_from(&Provider::new(kind, ""), 0));
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_edit_provider(move |id| {
        c.run(|st, ui| {
            let p = st.store.get_provider(i64::from(id))?;
            let uses = st.store.provider_usage(i64::from(id))?;
            ui.set_provider_form(form_from(&p, uses));
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_cancel_provider(move || {
        c.run(|_, ui| {
            ui.set_provider_form(ProviderForm {
                id: -1,
                ..Default::default()
            });
            Ok(None)
        })
    });

    let c = ctx.clone();
    ui.on_save_provider(move || {
        c.run(|st, ui| {
            let f = ui.get_provider_form();
            let Some(name) = non_empty(&f.name) else {
                return Ok(None);
            };
            let mut p = Provider::new(ProviderKind::from_index(f.kind.max(0) as usize), name);
            p.address = non_empty(&f.address);
            p.phone = non_empty(&f.phone);
            p.email = non_empty(&f.email);
            p.notes = non_empty(&f.notes);
            let id = if f.id > 0 {
                p.id = Some(i64::from(f.id));
                st.store.update_provider(&p)?;
                i64::from(f.id)
            } else {
                st.store.insert_provider(&p)?
            };
            p.id = Some(id);
            let uses = st.store.provider_usage(id)?;
            ui.set_provider_form(form_from(&p, uses));
            refresh(st, ui);
            done(Msg::ProviderSaved)
        })
    });

    let c = ctx.clone();
    ui.on_delete_provider(move || {
        c.run(|st, ui| {
            let id = ui.get_provider_form().id;
            if id > 0 {
                super::keep_for_undo(st, "provider", i64::from(id))?;
                st.store.delete_provider(i64::from(id))?;
            }
            ui.set_provider_form(ProviderForm {
                id: -1,
                ..Default::default()
            });
            refresh(st, ui);
            done(Msg::ProviderDeleted)
        })
    });
}

fn form_from(p: &Provider, uses: i64) -> ProviderForm {
    let text = |s: &Option<String>| SharedString::from(s.clone().unwrap_or_default());
    ProviderForm {
        id: p.id.unwrap_or_default() as i32,
        kind: p.kind.index() as i32,
        name: p.name.as_str().into(),
        address: text(&p.address),
        phone: text(&p.phone),
        email: text(&p.email),
        notes: text(&p.notes),
        uses: uses as i32,
    }
}

/// Recharge la liste du carnet et les suggestions de garages.
pub(super) fn refresh(st: &State, ui: &AppWindow) {
    let rows: Vec<ProviderRow> = st
        .store
        .list_providers(st.provider_kind)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.matches(&st.provider_search))
        .map(|p| {
            let id = p.id.unwrap_or_default();
            let detail = p
                .phone
                .clone()
                .or_else(|| {
                    p.address
                        .as_deref()
                        .and_then(|a| a.lines().last())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            ProviderRow {
                id: id as i32,
                kind: p.kind.index() as i32,
                name: p.name.into(),
                detail: detail.into(),
                uses: st.store.provider_usage(id).unwrap_or(0) as i32,
            }
        })
        .collect();
    st.providers.set_vec(rows);
    refresh_names(st, ui);
}

/// Suggestions de garages de la saisie des entretiens.
pub(super) fn refresh_names(st: &State, ui: &AppWindow) {
    let names: Vec<SharedString> = st
        .store
        .provider_names(ProviderKind::Garage)
        .unwrap_or_default()
        .into_iter()
        .map(Into::into)
        .collect();
    ui.set_garage_names(ModelRc::new(VecModel::from(names)));
}

/// Remet le carnet à zéro (changement de fichier).
pub(super) fn reset(st: &mut State, ui: &AppWindow) {
    st.provider_search.clear();
    st.provider_kind = None;
    ui.set_provider_search(SharedString::default());
    ui.set_provider_kind_filter(0);
    ui.set_provider_form(ProviderForm {
        id: -1,
        ..Default::default()
    });
    refresh(st, ui);
}
