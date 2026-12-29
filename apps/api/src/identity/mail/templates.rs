use loco_rs::mailer::Email;
use serde_json::Value;

struct Copy {
    subject: &'static str,
    heading: &'static str,
    message: &'static str,
    action: &'static str,
    note: &'static str,
}

fn copy(template: &str) -> Option<Copy> {
    Some(match template {
        "invite" => Copy {
            subject: "Your Lumina invitation",
            heading: "You’re invited to Lumina",
            message: "Create your account or sign in with this email address. If you’re joining a project, keep this code to accept the invitation after you sign in.",
            action: "Open invitation",
            note: "This invitation expires in 7 days. If you weren’t expecting it, you can ignore this email.",
        },
        "verify" => Copy {
            subject: "Verify your Lumina email",
            heading: "Confirm your email address",
            message: "Verify this address to use it when you sign in to Lumina.",
            action: "Verify email address",
            note: "This link and code expire in 24 hours. If you didn’t request this, you can ignore this email.",
        },
        "reset" => Copy {
            subject: "Reset your Lumina password",
            heading: "Choose a new password",
            message: "We received a request to reset your password. Choosing a new one will sign you out on all devices.",
            action: "Reset password",
            note: "This link and code expire in 30 minutes. If you didn’t request a reset, ignore this email. Your password will stay the same.",
        },
        "email_changed" => Copy {
            subject: "Your Lumina sign-in email changed",
            heading: "Your sign-in email changed",
            message: "Your Lumina account now uses a different email address. We’ve signed you out on all devices. If you didn’t make this change, contact Lumina support right away.",
            action: "Open Lumina",
            note: "",
        },
        "reminder" => Copy {
            subject: "Lumina reminder",
            heading: "Task reminder",
            message: "Open Lumina to see your task.",
            action: "Open Lumina",
            note: "",
        },
        _ => return None,
    })
}

pub(super) fn render(template: &str, payload: &Value, from: String, to: &str) -> Option<Email> {
    let Copy {
        subject,
        heading,
        message,
        action,
        note,
    } = copy(template)?;
    let mut link = url::Url::parse(&crate::access::origin()).ok()?;
    if !matches!(link.scheme(), "https" | "http") || !link.has_host() {
        return None;
    }
    link.set_fragment(None);
    // Informational notifications never interpolate any part of the payload.
    let (fallback_text, fallback_html) = if matches!(template, "reminder" | "email_changed") {
        (String::new(), String::new())
    } else {
        let code = payload["code"].as_str()?;
        if code.is_empty()
            || !code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return None;
        }
        link.set_fragment(Some(&format!("{template}={code}")));
        (
            format!("\n\nOr copy this code into Lumina\n{code}\n\n{note}"),
            format!(
                r#"
              <p style="margin:28px 0 8px;font-size:15px;line-height:23px;">Or copy this code into Lumina</p>
              <code dir="ltr" style="display:block;padding:14px 16px;background:#F3F2ED;border-radius:8px;color:#1B302F;font:16px/24px Menlo,Consolas,monospace;word-break:break-all;overflow-wrap:anywhere;user-select:all;">{code}</code>
              <p style="margin:28px 0 0;padding-top:20px;border-top:1px solid #E3E6E0;color:#50635F;font-size:14px;line-height:22px;">{note}</p>"#
            ),
        )
    };
    let text = format!("{heading}\n\n{message}\n\n{action}\n{link}{fallback_text}");
    let href = link
        .as_str()
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{subject}</title>
</head>
<body style="margin:0;padding:0;background:#F3F2ED;color:#1B302F;">
  <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:#F3F2ED;">
    <tr><td align="center" style="padding:32px 12px;">
      <table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:552px;table-layout:fixed;background:#FCFBF8;border:1px solid #E3E6E0;border-radius:12px;">
        <tr><td align="left" style="padding:32px 28px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Arial,sans-serif;color:#1B302F;">
          <div style="color:#006D63;font-weight:700;font-size:21px;line-height:28px;">
            <span aria-hidden="true" style="display:inline-block;vertical-align:middle;width:28px;height:14px;border-radius:18px 18px 0 0;background:#F5C87F;border-bottom:3px solid #006D63;margin:0 5px 4px 0;"></span>
            Lumina
          </div>
          <h1 style="margin:32px 0 12px;font:normal 30px/38px Georgia,'Times New Roman',serif;color:#1B302F;">{heading}</h1>
          <p style="margin:0 0 24px;font-size:16px;line-height:25px;">{message}</p>
          <a href="{href}" style="display:inline-block;padding:13px 22px;border-radius:8px;background:#006D63;color:#FFFFFF;font-size:16px;line-height:22px;font-weight:600;text-decoration:none;">{action}</a>{fallback_html}
        </td></tr>
      </table>
    </td></tr>
  </table>
</body>
</html>"#
    );
    Some(Email {
        from: Some(from),
        to: to.into(),
        subject: subject.into(),
        text,
        html,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn message(template: &str, payload: Value) -> Option<Email> {
        render(
            template,
            &payload,
            "hello@lumina.test".into(),
            "user@lumina.test",
        )
    }

    #[test]
    fn links_codes_and_expiry_match_in_both_parts() {
        for (template, expiry) in [
            ("invite", "7 days"),
            ("verify", "24 hours"),
            ("reset", "30 minutes"),
        ] {
            let mail = message(template, json!({"code":"sample_code-42"})).unwrap();
            let fragment = format!("#{template}=sample_code-42");
            for part in [&mail.text, &mail.html] {
                assert!(part.contains(&fragment));
                assert!(part.contains(expiry));
                assert_eq!(part.matches("sample_code-42").count(), 2);
            }
            assert!(mail.html.contains(">sample_code-42</code>"));
            assert!(mail.html.contains("<h1 "));
            assert!(mail.html.contains("#006D63"));
            assert!(!mail.html.contains("<pre>"));
        }
    }

    #[test]
    fn invalid_codes_cannot_inject_markup() {
        for code in ["", "x\" onclick=\"run()", "<img>", "abc#reset=def"] {
            assert!(message("invite", json!({"code":code})).is_none());
        }
    }

    #[test]
    fn email_change_notice_contains_no_new_address_or_code() {
        let mail = message(
            "email_changed",
            json!({"email":"replacement@lumina.test","code":"private-code"}),
        )
        .unwrap();
        assert!(mail.subject.contains("email changed"));
        for part in [&mail.subject, &mail.html, &mail.text] {
            assert!(!part.contains("replacement@lumina.test"));
            assert!(!part.contains("private-code"));
            assert!(!part.contains("#verify="));
        }
        assert!(!mail.html.contains("<code"));
    }

    #[test]
    fn reminder_ignores_all_task_content() {
        let mail = message(
            "reminder",
            json!({"task_id":"private","title":"private","code":"private"}),
        )
        .unwrap();
        for part in [&mail.subject, &mail.html, &mail.text] {
            assert!(!part.contains("private"));
        }
        assert!(!mail.html.contains("<code"));
        assert!(mail.html.contains(">Open Lumina</a>"));
    }
}
