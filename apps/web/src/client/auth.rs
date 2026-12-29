use super::icon::icon;
use leptos::prelude::*;

#[component]
pub fn Auth(mode: RwSignal<String>) -> impl IntoView {
    let c = expect_context::<Client>();
    let theme = state::theme();
    view! {
        <main class="auth-layout">
            <section class="auth-art">
                <div class="brand">
                    <img src="assets/lumina.svg" alt="" />
                    "Lumina"
                </div>
                <div class="art-title">
                    <div class="eyebrow">"THE DAILY PLANNER"</div>
                    <h1>"A little room"<br /><em>"for today."</em></h1>
                </div>
                <div
                    class="auth-landscape"
                    role="img"
                    aria-label="Layered coastal headlands and light reflected on the water"
                ></div>
            </section>
            <section class="auth-main">
                <label class="theme-control">
                    "Appearance"
                    <select
                        id="auth-theme"
                        on:change=move |ev| state::appearance(&event_target_value(&ev))
                        aria-label="Appearance"
                    >
                        <option value="system" selected=theme == "system">
                            "System"
                        </option>
                        <option value="light" selected=theme == "light">
                            "Light"
                        </option>
                        <option value="dark" selected=theme == "dark">
                            "Dark"
                        </option>
                    </select>
                </label>
                {move || {
                    let m = mode.get();
                    let (title, sub, cta) = match m.as_str() {
                        "register" => {
                            (
                                "Join Lumina",
                                "Create your account with a beta invitation.",
                                "Create account",
                            )
                        }
                        "forgot" => {
                            (
                                "Reset your password",
                                "Enter the email you use for Lumina.",
                                "Send reset email",
                            )
                        }
                        "reset" => {
                            (
                                "Choose a password",
                                "Use the code from your recovery email.",
                                "Save new password",
                            )
                        }
                        "verify" => {
                            (
                                "Verify your email",
                                "Enter the verification code from your email.",
                                "Verify email",
                            )
                        }
                        _ => ("Welcome back.", "Sign in to your planner.", "Sign in"),
                    };
                    view! {
                        <div class="auth-box">
                            <span class="eyebrow auth-kicker">
                                <span></span>
                                "INVITATION-ONLY BETA"
                            </span>
                            <h2>{title}</h2>
                            <p>{sub}</p>
                            <form
                                id="auth-form"
                                method="post"
                                data-mode=m.clone()
                                on:submit=move |ev| authenticate(c, Fields::submit(ev))
                            >
                                {matches!(m.as_str(), "register")
                                    .then(|| {
                                        view! {
                                            <label>
                                                "Your name"
                                                <input
                                                    name="name"
                                                    autocomplete="name"
                                                    required
                                                    maxlength="100"
                                                />
                                            </label>
                                        }
                                    })}
                                {matches!(m.as_str(), "login" | "register" | "forgot")
                                    .then(|| {
                                        view! {
                                            <label>
                                                "Email address"
                                                <input
                                                    name="email"
                                                    type="email"
                                                    autocomplete="email"
                                                    required
                                                />
                                            </label>
                                        }
                                    })}
                                {matches!(m.as_str(), "register" | "reset" | "verify")
                                    .then(|| {
                                        view! {
                                            <label>
                                                {if m == "register" {
                                                    "Invitation code"
                                                } else {
                                                    "Email code"
                                                }}
                                                <input
                                                    name="token"
                                                    prop:value=code(c, &m)
                                                    autocomplete="one-time-code"
                                                    required
                                                />
                                            </label>
                                        }
                                    })}
                                {matches!(m.as_str(), "login" | "register" | "reset")
                                    .then(|| {
                                        view! {
                                            <label>
                                                <span>
                                                    "Password"
                                                    {if m == "login" {
                                                        view! {
                                                            <button
                                                                type="button"
                                                                class="link"
                                                                data-nav="auth:forgot"
                                                                on:click=move |_| c.navigate("auth:forgot")
                                                            >
                                                                "Forgot password?"
                                                            </button>
                                                        }
                                                            .into_any()
                                                    } else {
                                                        ().into_any()
                                                    }}
                                                </span>
                                                <input
                                                    name="password"
                                                    type="password"
                                                    autocomplete=if m == "login" {
                                                        "current-password"
                                                    } else {
                                                        "new-password"
                                                    }
                                                    required
                                                />
                                            </label>
                                        }
                                    })}
                                <button class="primary auth-submit" disabled=move || c.busy.get()>
                                    {cta}
                                    {icon("arrow")}
                                </button>
                            </form>
                            <div class="auth-links">
                                {if m == "login" {
                                    view! {
                                        <span>
                                            "Have an invitation? "
                                            <button
                                                class="link"
                                                data-nav="auth:register"
                                                on:click=move |_| c.navigate("auth:register")
                                            >
                                                "Create account"
                                            </button>
                                        </span>
                                        <button
                                            class="link"
                                            data-nav="auth:verify"
                                            on:click=move |_| c.navigate("auth:verify")
                                        >
                                            "Verify email"
                                        </button>
                                    }
                                        .into_any()
                                } else {
                                    view! {
                                        <button
                                            class="link"
                                            data-nav="auth:login"
                                            on:click=move |_| c.navigate("auth:login")
                                        >
                                            "Back to sign in"
                                        </button>
                                    }
                                        .into_any()
                                }}
                            </div>
                        </div>
                    }
                }}
                <div class="auth-foot">{icon("lock")}"Private workspace"</div>
            </section>
        </main>
    }
}

use super::{
    api,
    forms::{Fields, Panel},
    state::{self, Client},
};
use js_sys::{Array, Intl, Object, Reflect};
use lumina_contracts::*;

fn timezone() -> String {
    let options = Intl::DateTimeFormat::new(&Array::new(), &Object::new()).resolved_options();
    Reflect::get(&options, &"timeZone".into())
        .ok()
        .and_then(|s| s.as_string())
        .unwrap_or_else(|| "UTC".into())
}
pub fn read_link(c: Client) {
    let location = window().location();
    let Ok(hash) = location.hash() else { return };
    let Ok(params) = web_sys::UrlSearchParams::new_with_str(hash.trim_start_matches('#')) else {
        return;
    };
    if !["invite", "reset", "verify"]
        .iter()
        .any(|key| params.has(key))
    {
        return;
    }
    let url = location.pathname().unwrap_or_default() + &location.search().unwrap_or_default();
    if let Ok(history) = window().history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
    }
    c.links.update_value(|links| {
        if let Some(value) = params.get("invite") {
            links.invite = value
        }
        if let Some(value) = params.get("reset") {
            links.reset = value
        }
        if let Some(value) = params.get("verify") {
            links.verify = value
        }
    });
}
pub fn show_link(c: Client) {
    let links = c.links.get_value();
    if let Some(profile) = c.profile() {
        if !links.verify.is_empty() {
            c.open(Panel::Verify)
        } else if !links.invite.is_empty() && profile.onboarded {
            c.open(Panel::Accept)
        }
    } else {
        let mode = if !links.reset.is_empty() {
            "reset"
        } else if !links.verify.is_empty() {
            "verify"
        } else if !links.invite.is_empty() {
            "register"
        } else {
            "login"
        };
        c.auth_page.set(mode.into())
    }
}
fn code(c: Client, mode: &str) -> String {
    let links = c.links.get_value();
    match mode {
        "register" => links.invite,
        "verify" => links.verify,
        "reset" => links.reset,
        _ => String::new(),
    }
}
fn authenticate(c: Client, fields: Fields) {
    let mode = c.auth_page.get_untracked();
    let email = fields.get("email").trim().to_lowercase();
    let password = fields.get("password");
    let token = fields.get("token");
    c.status.set(String::new());
    c.submit(async move {
        match mode.as_str() {
            "login" => {
                let _: Login =
                    api::send("POST", "/auth/login", &Credentials { email, password }).await?;
                c.refresh().await?;
            }
            "register" => {
                api::post(
                    "/auth/register",
                    &Registration {
                        email,
                        password,
                        name: fields.get("name"),
                        invitation: token.clone(),
                        timezone: timezone(),
                    },
                )
                .await?;
                c.links.update_value(|l| l.invite = token);
                c.navigate("auth:verify");
                c.notify("Check your inbox for a verification code.");
            }
            "forgot" => {
                api::post("/auth/forgot", &EmailInput { email }).await?;
                c.navigate("auth:reset");
                c.notify("Check your email for a reset code.");
            }
            "reset" => {
                api::post("/auth/reset", &Reset { token, password }).await?;
                c.links.update_value(|l| l.reset.clear());
                c.navigate("auth:login");
                c.notify("Password updated. Sign in to continue.");
            }
            "verify" => {
                api::post("/auth/verify", &Code { token }).await?;
                c.links.update_value(|l| l.verify.clear());
                c.navigate("auth:login");
                c.notify("Email verified. Sign in to continue.");
            }
            _ => return Err("Unknown authentication method.".into()),
        }
        Ok(())
    });
}
