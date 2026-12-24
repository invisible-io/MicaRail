use super::{Group, Kind, Profile, Proxies, exclusions};
use crate::{ProxyApp, ProxyData, ProxyView, Settings};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;

fn show(ui: &Settings, p: &Proxies) {
    let v = ui.global::<ProxyView>();
    v.set_profiles(ModelRc::new(VecModel::from(
        p.profiles
            .iter()
            .map(|p| {
                let shared = p.all.as_deref().and_then(|raw| super::endpoint(raw).ok());
                let simple = shared.as_ref().unwrap_or(p);
                ProxyData {
                    split: p.split(),
                    http: p.http.as_deref().unwrap_or_default().into(),
                    https: p.https.as_deref().unwrap_or_default().into(),
                    socks: p.socks5.as_deref().unwrap_or_default().into(),
                    name: p.name.as_str().into(),
                    host: simple.host.as_str().into(),
                    port: simple.port.to_string().into(),
                    user: p.user.as_str().into(),
                    kind: simple.kind as i32,
                }
            })
            .collect::<Vec<_>>(),
    )));
    v.set_groups(ModelRc::new(VecModel::from(
        p.groups
            .iter()
            .map(|g| crate::ProxyApp {
                id: g.name.as_str().into(),
                name: g.name.as_str().into(),
                route: super::direct(&g.profile).into(),
                ..Default::default()
            })
            .collect::<Vec<_>>(),
    )));
    v.set_default_name(super::direct(&p.default).into());
    v.set_bypass(p.excluded().into());
    v.set_local_file(p.file_storage());
}

fn error(v: &ProxyView<'_>, field: &str, reason: &str) {
    v.set_invalid(field.into());
    v.set_status(reason.into());
}

pub fn bind(ui: &Settings, initial: &Proxies) {
    let view = ui.global::<ProxyView>();
    show(ui, initial);
    let list = Rc::new(RefCell::new(Vec::<(String, String)>::new()));
    let data = list.clone();
    let owner = ui.as_weak();
    view.on_load(move || {
        let owner = owner.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("proxy-catalog".into())
            .spawn(move || {
                let entries = crate::launcher::Catalog::installed_apps()
                    .entries
                    .iter()
                    .map(|e| (e.id.clone(), e.name.clone()))
                    .collect::<Vec<_>>();
                let wrapper = std::env::var_os("PATH").is_some_and(|p| {
                    std::env::split_paths(&p).any(|dir| {
                        ["proxychains4", "proxychains"]
                            .iter()
                            .any(|name| dir.join(name).is_file())
                    })
                });
                let _ = owner.upgrade_in_event_loop(move |ui| {
                    let v = ui.global::<ProxyView>();
                    v.set_wrapper(wrapper);
                    v.invoke_loaded(ModelRc::new(VecModel::from(
                        entries
                            .into_iter()
                            .map(|(id, name)| ProxyApp {
                                id: id.into(),
                                name: name.into(),
                                ..Default::default()
                            })
                            .collect::<Vec<_>>(),
                    )));
                });
            })
        {
            eprintln!("Cannot load applications: {e}");
        }
    });
    let owner = ui.as_weak();
    view.on_loaded(move |rows| {
        use slint::Model;
        *data.borrow_mut() = rows
            .iter()
            .map(|row| (row.id.to_string(), row.name.to_string()))
            .collect();
        if let Some(ui) = owner.upgrade() {
            ui.global::<ProxyView>().invoke_filter();
        }
    });
    let owner = ui.as_weak();
    view.on_filter(move || {
        let Some(ui) = owner.upgrade() else { return };
        let v = ui.global::<ProxyView>();
        let term = v.get_search().to_lowercase();
        crate::CURRENT.with_borrow(|a| {
            let Some(d) = a.as_ref().and_then(|a| a.dialog.as_ref()) else {
                return;
            };
            let p = &d.draft.proxies;
            let rows = list
                .borrow()
                .iter()
                .filter(|(id, name)| {
                    name.to_lowercase().contains(&term) || id.to_lowercase().contains(&term)
                })
                .map(|(id, name)| ProxyApp {
                    id: id.as_str().into(),
                    name: name.as_str().into(),
                    route: p.assigned(id).into(),
                    group: p
                        .group(id)
                        .map(|g| g.name.as_str())
                        .unwrap_or_default()
                        .into(),
                    custom: p.apps.contains_key(id),
                })
                .collect::<Vec<_>>();
            v.set_apps(ModelRc::new(VecModel::from(rows)));
        });
    });
    let owner = ui.as_weak();
    view.on_change(move |op, id, name| {
        let Some(ui) = owner.upgrade() else { return };
        let v = ui.global::<ProxyView>();
        crate::with_app(|app| {
            let Some(d) = app.dialog.as_mut().filter(|d| !d.saving()) else {
                return Ok(());
            };
            let p = &mut d.draft.proxies;
            match op {
                0 => p.default = name.to_string(),
                1 => {
                    p.remove(&id, "");
                    d.passwords.remove(id.as_str());
                }
                2 => {
                    p.apps.remove(id.as_str());
                }
                3 => {
                    p.apps.insert(id.to_string(), name.to_string());
                }
                4 => {
                    if let Err(reason) = exclusions(&name) {
                        error(&v, "bypass", reason);
                        return Ok(());
                    }
                    p.no_proxy.clear();
                    p.bypass = name.to_string();
                }
                5 => {
                    let group = id.trim();
                    if group.is_empty() || group.chars().any(char::is_control) {
                        error(&v, "group", "Enter a unique group name");
                        return Ok(());
                    }
                    if let Some(g) = p.groups.iter_mut().find(|g| g.name == group) {
                        g.profile = name.to_string();
                    } else {
                        p.groups.push(Group {
                            name: group.to_owned(),
                            profile: name.to_string(),
                            apps: vec![],
                        });
                    }
                }
                6 => {
                    if !name.is_empty() && !p.groups.iter().any(|g| g.name == name.as_str()) {
                        error(&v, "group", "Choose a group");
                        return Ok(());
                    }
                    for g in &mut p.groups {
                        g.apps.retain(|a| a != id.as_str());
                        if g.name == name.as_str() {
                            g.apps.push(id.to_string());
                        }
                    }
                    p.apps.remove(id.as_str());
                }
                7 => {
                    p.groups.retain(|g| g.name != id.as_str());
                }
                _ => return Ok(()),
            }
            show(&ui, p);
            error(&v, "", "Updated. Save changes to apply");
            Ok(())
        });
        v.invoke_filter();
    });
    let owner = ui.as_weak();
    view.on_submit(move |original, input, password, clear, test| {
        let Some(ui) = owner.upgrade() else { return };
        let v = ui.global::<ProxyView>();
        crate::with_app(|app| {
            let Some(d) = app.dialog.as_mut().filter(|d| !d.saving()) else {
                return Ok(());
            };
            let p = &mut d.draft.proxies;
            let mut profile = Profile {
                name: input.name.trim().to_owned(),
                host: input.host.trim().to_owned(),
                user: input.user.trim().to_owned(),
                port: input.port.trim().parse().unwrap_or_default(),
                kind: match input.kind {
                    0 => Kind::Http,
                    1 => Kind::Https,
                    2 => Kind::Socks5,
                    _ => {
                        error(&v, "type", "Choose a proxy type");
                        return Ok(());
                    }
                },
                credential: None,
                ..Default::default()
            };
            let optional = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
            if input.split {
                profile.host.clear();
                profile.port = 0;
                profile.user.clear();
                profile.http = optional(&input.http);
                profile.https = optional(&input.https);
                profile.socks5 = optional(&input.socks);
                if !profile.split() {
                    error(&v, "http", "Enter at least one address");
                    return Ok(());
                }
                for (field, raw) in [
                    ("http", &profile.http),
                    ("https", &profile.https),
                    ("socks", &profile.socks5),
                ] {
                    if let Some(url) = raw {
                        match super::endpoint(url) {
                            Err(reason) => {
                                error(&v, field, reason);
                                return Ok(());
                            }
                            Ok(proxy) if (field == "socks") != (proxy.kind == Kind::Socks5) => {
                                error(&v, field, "Check the proxy protocol");
                                return Ok(());
                            }
                            _ => {}
                        }
                    }
                }
            }
            if profile.name.is_empty() && !profile.split() {
                profile.name = format!("{}:{}", profile.host, profile.port);
            }
            if profile.name != original.as_str() && p.find(&profile.name).is_some() {
                error(&v, "name", "Choose a unique name");
                return Ok(());
            }
            if let Err(reason) = profile.validate() {
                let field = if reason.contains("host") {
                    "host"
                } else if reason.contains("port") {
                    "port"
                } else if reason.contains("username") {
                    "user"
                } else {
                    "name"
                };
                error(&v, field, reason);
                return Ok(());
            }
            let mut pending = None;
            if !password.is_empty() {
                if profile.user.is_empty()
                    || password.len() > 4096
                    || password.chars().any(char::is_control)
                {
                    error(&v, "user", "Enter a login and a valid password");
                    return Ok(());
                }
                pending = Some(password.to_string());
            } else if !clear && let Some(old) = p.find(&original) {
                if old.endpoint(true) == profile.endpoint(true) && old.user == profile.user {
                    profile.credential.clone_from(&old.credential);
                    pending = d.passwords.get(original.as_str()).cloned();
                } else if old.credential.is_some() || d.passwords.contains_key(original.as_str()) {
                    error(
                        &v,
                        "password",
                        "Re-enter or clear password for the new endpoint",
                    );
                    return Ok(());
                }
            }
            if test {
                if app.options.demo {
                    error(&v, "", "Network tests disabled in simulation");
                    return Ok(());
                }
                let file = app.options.file.clone();
                v.invoke_reset();
                let weak = ui.as_weak();
                error(&v, "", "Checking example.com through the proxy…");
                v.set_busy(true);
                if std::thread::Builder::new()
                    .name("proxy-test".into())
                    .spawn(move || {
                        let result = profile.routes().map(|routes| {
                            routes
                                .into_iter()
                                .map(|(slot, route)| {
                                    let label = if profile.split() {
                                        match slot {
                                            "http" => "HTTP",
                                            "https" => "HTTPS",
                                            _ => "SOCKS5",
                                        }
                                    } else {
                                        match route.kind {
                                            Kind::Http => "HTTP",
                                            Kind::Https => "HTTPS",
                                            Kind::Socks5 => "SOCKS5",
                                        }
                                    };
                                    let status = route
                                        .check(file.as_deref(), pending.as_deref(), slot)
                                        .err()
                                        .unwrap_or("Connected");
                                    (label, status)
                                })
                                .collect::<Vec<_>>()
                        });
                        let _ = weak.upgrade_in_event_loop(move |win| {
                            let v = win.global::<ProxyView>();
                            v.set_busy(false);
                            match result {
                                Ok(checks) => {
                                    error(&v, "", "");
                                    v.set_checks(ModelRc::new(VecModel::from(
                                        checks
                                            .into_iter()
                                            .map(|(protocol, result)| crate::ProxyCheck {
                                                protocol: protocol.into(),
                                                result: result.into(),
                                            })
                                            .collect::<Vec<_>>(),
                                    )));
                                }
                                Err(reason) => error(&v, "", reason),
                            }
                        });
                    })
                    .is_err()
                {
                    v.set_busy(false);
                    error(&v, "", "Could not start proxy test");
                }
                return Ok(());
            }
            if !original.is_empty() {
                p.remove(&original, &profile.name);
                d.passwords.remove(original.as_str());
            }
            if let Some(secret) = pending {
                d.passwords.insert(profile.name.clone(), secret);
            }
            p.profiles.push(profile);
            show(&ui, p);
            v.set_editing(false);
            error(&v, "", "Updated. Save changes to apply");
            Ok(())
        });
        if !test {
            v.invoke_filter();
        }
    });
}
