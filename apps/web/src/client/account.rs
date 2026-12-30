use super::{
    api,
    forms::*,
    state::{Client, appearance},
};
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

pub fn render(c: Client, panel: Panel) -> Content {
    let Some(profile) = c.profile() else {
        return content("Signed out", ());
    };
    match panel {
        Panel::Account => content(
            profile.name,
            view! {
                {menu(
                    c,
                    vec![
                        ("Preferences", Panel::Preferences),
                        ("Profile picture", Panel::Avatar),
                        ("Accept invitation", Panel::Accept),
                        ("Security & devices", Panel::Security),
                        ("Help & feedback", Panel::Feedback),
                    ],
                )}
                <div class="menu-list">
                    <button on:click=move |_| c.submit(api::export())>"Export private data"</button>
                    {link(c, "Delete account", Panel::DeleteAccount)}
                    <button on:click=move |_| {
                        c.submit(async move {
                            api::post("/auth/logout", &()).await?;
                            c.sign_out();
                            Ok(())
                        })
                    }>"Sign out"</button>
                </div>
            },
        ),
        Panel::Preferences => preferences(c, profile),
        Panel::Security => content(
            "Security & devices",
            menu(
                c,
                vec![
                    ("Signed-in devices", Panel::Devices),
                    ("Change password", Panel::Password),
                    ("Change email", Panel::Email),
                    ("Verify email change", Panel::Verify),
                ],
            ),
        ),
        Panel::Avatar => content(
            "Profile picture",
            form(
                c,
                "Upload",
                view! {
                    <label>
                        "PNG or JPEG"
                        <input type="file" name="image" accept="image/png,image/jpeg" required />
                    </label>
                },
                |f| async move {
                    let file = f.0.get("image").dyn_into::<web_sys::File>()?;
                    api::upload(file).await
                },
            ),
        ),
        Panel::Devices => devices(c),
        Panel::Password => content(
            "Change password",
            form(
                c,
                "Update password",
                view! {
                    <label>
                        "Current password"
                        <input
                            type="password"
                            name="current_password"
                            autocomplete="current-password"
                            required
                        />
                    </label>
                    <label>
                        "New password"
                        <input
                            type="password"
                            name="new_password"
                            autocomplete="new-password"
                            required
                        />
                    </label>
                },
                move |f| async move {
                    api::post(
                        "/me/password",
                        &PasswordChange {
                            current_password: f.get("current_password"),
                            new_password: f.get("new_password"),
                        },
                    )
                    .await?;
                    c.notify("Password updated.");
                    Ok(())
                },
            ),
        ),
        Panel::Email => content(
            "Change email",
            form(
                c,
                "Send verification code",
                view! {
                    <label>
                        "New email address"
                        <input type="email" name="email" autocomplete="email" required />
                    </label>
                    <label>
                        "Current password"
                        <input
                            type="password"
                            name="password"
                            autocomplete="current-password"
                            required
                        />
                    </label>
                },
                move |f| async move {
                    api::post(
                        "/me/email",
                        &Credentials {
                            email: f.get("email"),
                            password: f.get("password"),
                        },
                    )
                    .await?;
                    c.open(Panel::Verify);
                    Ok(())
                },
            ),
        ),
        Panel::Verify => content(
            "Verify email",
            form(
                c,
                "Verify",
                view! {
                    <label>
                        "Verification code"
                        <input name="token" prop:value=c.links.get_value().verify required />
                    </label>
                },
                move |f| async move {
                    api::post(
                        "/auth/verify",
                        &Code {
                            token: f.get("token"),
                        },
                    )
                    .await?;
                    c.links.update_value(|l| l.verify.clear());
                    c.notify("Email verified.");
                    Ok(())
                },
            ),
        ),
        Panel::Accept => content(
            "Join a project",
            form(
                c,
                "Accept invitation",
                view! {
                    <label>
                        "Project invitation code"
                        <input name="token" prop:value=c.links.get_value().invite required />
                    </label>
                    <p>
                        <small>
                            "For project invitations only. You can close this window for a beta-only code."
                        </small>
                    </p>
                },
                move |f| async move {
                    let project: Project = api::send(
                        "POST",
                        "/invitations/accept",
                        &Code {
                            token: f.get("token"),
                        },
                    )
                    .await?;
                    c.links.update_value(|l| l.invite.clear());
                    c.refresh().await?;
                    c.select_project(&project.id);
                    Ok(())
                },
            ),
        ),
        Panel::Feedback => content(
            "Help & feedback",
            form(
                c,
                "Send feedback",
                view! {
                    <p>
                        "Press C to capture a task, / to search, and Esc to close. Use the sliders in Focus to link a task or choose a break."
                    </p>
                    <label>
                        "Topic"<select name="category">
                            <option value="feedback">"Feedback"</option>
                            <option value="bug">"Report a bug"</option>
                            <option value="help">"Get help"</option>
                        </select>
                    </label>
                    <label>"Message"<textarea name="body" required></textarea></label>
                },
                move |f| async move {
                    let _: IdResult = api::send(
                        "POST",
                        "/feedback",
                        &FeedbackInput {
                            category: f.get("category"),
                            body: f.get("body"),
                        },
                    )
                    .await?;
                    c.notify("Feedback submitted.");
                    Ok(())
                },
            ),
        ),
        Panel::DeleteAccount => content(
            "Delete account?",
            form(
                c,
                "Permanently delete account",
                view! {
                    <p>
                        "This permanently deletes your account and private records. Transfer shared projects first."
                    </p>
                    <label>
                        "Confirm your password"
                        <input
                            type="password"
                            name="password"
                            autocomplete="current-password"
                            required
                        />
                    </label>
                },
                move |f| async move {
                    api::post(
                        "/me/delete",
                        &Confirm {
                            password: f.get("password"),
                        },
                    )
                    .await?;
                    c.sign_out();
                    Ok(())
                },
            ),
        ),
        _ => unreachable!(),
    }
}

fn preferences(c: Client, p: Profile) -> Content {
    let onboarding = !p.onboarded;
    let title = if onboarding {
        "Make Lumina yours"
    } else {
        "Preferences"
    };
    let label = if onboarding {
        "Open my planner"
    } else {
        "Save preferences"
    };
    let fields = view! {
        {onboarding.then(|| view! { <p>"Choose your local day and how Lumina looks."</p> })}
        <label>"Name"<input name="name" prop:value=p.name maxlength=100 required /></label>
        <label>
            "Time zone"<input name="timezone" prop:value=p.timezone list="zones" required />
        </label>
        <datalist id="zones">
            {chrono_tz::TZ_VARIANTS
                .iter()
                .map(|zone| view! { <option value=zone.name()></option> })
                .collect_view()}
        </datalist>
        <label>
            "Appearance"
            <select name="theme" on:change=move |event| appearance(&event_target_value(&event))>
                {["System", "Light", "Dark"]
                    .into_iter()
                    .map(|label| {
                        view! {
                            <option
                                selected=p.theme == label.to_lowercase()
                                value=label.to_lowercase()
                            >
                                {label}
                            </option>
                        }
                    })
                    .collect_view()}
            </select>
        </label>
        <label>
            "Week starts on"<select name="week_start">
                <option value=1 selected=p.week_start == 1>
                    "Monday"
                </option>
                <option value=0 selected=p.week_start == 0>
                    "Sunday"
                </option>
            </select>
        </label>
        <label class="check-label">
            <input name="notifications" type="checkbox" checked=p.notifications />
            "Focus and reminder notifications"
        </label>
    };
    let edit = form(c, label, fields, move |f| async move {
        let notifications = f.0.has("notifications");
        if notifications {
            let permission = web_sys::Notification::request_permission()
                .map_err(|_| "Notifications unavailable in this browser.")?;
            if JsFuture::from(permission).await?.as_string().as_deref() != Some("granted") {
                return Err("Allow browser notifications or turn them off here.".into());
            }
        }
        let saved: Profile = api::send(
            "PUT",
            "/me",
            &Preferences {
                name: f.get("name"),
                timezone: f.get("timezone"),
                theme: f.get("theme"),
                week_start: f.number("week_start"),
                notifications,
                onboarded: true,
                version: p.version,
            },
        )
        .await?;
        appearance(&saved.theme);
        c.data.update(|d| d.profile = Some(saved));
        if onboarding && !c.links.get_value().invite.is_empty() {
            c.open(Panel::Accept)
        }
        Ok(())
    });
    content(
        title,
        view! {
            {edit}
            <button
                class="link"
                on:click=move |_| {
                    c.submit(async move {
                        c.refresh().await?;
                        c.open(Panel::Preferences);
                        Ok(())
                    })
                }
            >
                "Reload preferences"
            </button>
        },
    )
}

fn devices(c: Client) -> Content {
    let rows = RwSignal::new(None::<Vec<Device>>);
    spawn_local(async move {
        match api::get::<Devices>("/me/devices").await {
            Ok(devices) => {
                rows.try_set(Some(devices.items));
            }
            Err(err) => {
                if !rows.is_disposed() {
                    c.fail(err)
                }
            }
        }
    });
    content("Signed-in devices", move || {
        let Some(items) = rows.get() else {
            return "Loading devices…".into_any();
        };
        items
            .into_iter()
            .map(|item| {
                let id = item.id;
                view! {
                    <div class="history">
                        <strong>{item.name}</strong>
                        <small>{item.last_seen_at}</small>
                        {if item.current {
                            "This device".into_any()
                        } else {
                            view! {
                                <button
                                    class="quiet"
                                    on:click=move |_| {
                                        let id = id.clone();
                                        c.submit(async move {
                                            api::delete(&format!("/me/devices/{id}")).await?;
                                            c.open(Panel::Devices);
                                            Ok(())
                                        })
                                    }
                                >
                                    "Sign out"
                                </button>
                            }
                                .into_any()
                        }}
                    </div>
                }
            })
            .collect_view()
            .into_any()
    })
}
