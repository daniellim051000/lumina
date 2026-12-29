use super::icon::icon;
use leptos::prelude::*;

#[component]
pub fn Auth(mode: RwSignal<String>) -> impl IntoView {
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
                    "Appearance"<select id="auth-theme" aria-label="Appearance">
                        <option value="system">"System"</option>
                        <option value="light">"Light"</option>
                        <option value="dark">"Dark"</option>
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
                            <form id="auth-form" data-mode=m.clone()>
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
                                                <input name="token" autocomplete="one-time-code" required />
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
                                                            <button type="button" class="link" data-nav="auth:forgot">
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
                                <button class="primary auth-submit">{cta}{icon("arrow")}</button>
                            </form>
                            <div class="auth-links">
                                {if m == "login" {
                                    view! {
                                        <span>
                                            "Have an invitation? "
                                            <button class="link" data-nav="auth:register">
                                                "Create account"
                                            </button>
                                        </span>
                                        <button class="link" data-nav="auth:verify">
                                            "Verify email"
                                        </button>
                                    }
                                        .into_any()
                                } else {
                                    view! {
                                        <button class="link" data-nav="auth:login">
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
