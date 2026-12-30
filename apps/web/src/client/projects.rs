use super::{api, forms::*, state::Client};
use leptos::{prelude::*, task::spawn_local};
use lumina_contracts::*;

fn project(c: Client, id: &str) -> Option<Project> {
    c.data
        .with_untracked(|data| data.projects.iter().find(|p| p.id == id).cloned())
}
fn missing() -> Content {
    content(
        "Project unavailable",
        "Refresh your planner to check access to this project.",
    )
}

pub fn editor(c: Client, id: Option<String>) -> Content {
    let current = id.as_ref().and_then(|id| project(c, id));
    if id.is_some() && current.is_none() {
        return missing();
    }
    let title = if current.is_some() {
        "Project details"
    } else {
        "Create project"
    };
    let submit = if current.is_some() {
        "Save changes"
    } else {
        "Create project"
    };
    let version = current.as_ref().map(|p| p.version);
    let fields = view! {
        <label>
            "Project name"
            <input
                name="name"
                required
                maxlength=100
                prop:value=current.as_ref().map(|p| p.name.clone()).unwrap_or_default()
            />
        </label>
        <label>
            "Project color"
            <input
                name="color"
                type="color"
                prop:value=current.map(|p| p.color).unwrap_or_else(|| "#38776c".into())
            />
        </label>
    };
    content(
        title,
        form(c, submit, fields, move |f| {
            let id = id.clone();
            async move {
                let (method, path) = match id {
                    Some(id) => ("PUT", format!("/projects/{id}")),
                    None => ("POST", "/projects".into()),
                };
                let saved: Project = api::send(
                    method,
                    &path,
                    &ProjectInput {
                        name: f.get("name"),
                        color: f.get("color"),
                        version,
                    },
                )
                .await?;
                c.refresh().await?;
                c.select_project(&saved.id);
                Ok(())
            }
        }),
    )
}
pub fn manage(c: Client, id: &str) -> Content {
    let Some(p) = project(c, id) else {
        return missing();
    };
    let owner = c.profile().is_some_and(|user| user.id == p.owner_id);
    let id = id.to_owned();
    content(
        p.name.clone(),
        view! {
            <div class="menu-list">
                {link(c, format!("Members ({})", p.members.len()), Panel::Members(id.clone()))}
                {owner
                    .then(|| {
                        view! {
                            {link(c, "Edit project", Panel::Project(Some(id.clone())))}
                            {link(c, "Invite a member", Panel::Invite(id.clone()))}
                            {link(c, "Sent invitations", Panel::Invitations(id.clone()))}
                            {delete(
                                c,
                                "Delete project",
                                format!("{} and its shared tasks will be deleted.", p.name),
                                format!("/projects/{id}?version={}", p.version),
                                None,
                            )}
                        }
                    })}
            </div>
        },
    )
}
pub fn members(c: Client, id: &str) -> Content {
    let Some(project) = project(c, id) else {
        return missing();
    };
    let owner = c.profile().is_some_and(|user| user.id == project.owner_id);
    let rows = project
        .members
        .into_iter()
        .map(|member| {
            let actions = if member.id == project.owner_id {
                "Owner".into_any()
            } else if owner {
                let transfer = Confirmation {
                    title: "Transfer ownership?".into(),
                    message: format!("{} will own {}.", member.name, project.name),
                    operation: Operation::Transfer {
                        project: id.to_owned(),
                        member: member.id.clone(),
                    },
                };
                view! {
                    {link(c, "Transfer ownership", Panel::Confirm(transfer))}
                    {delete(
                        c,
                        "Remove member",
                        format!("{} will lose access to this project.", member.name),
                        format!("/projects/{id}/members/{}", member.id),
                        None,
                    )}
                }
                .into_any()
            } else {
                ().into_any()
            };
            view! {
                <div class="history">
                    <strong>{member.name}</strong>
                    {actions}
                </div>
            }
        })
        .collect_view();
    content("Project members", rows)
}
pub fn invite(c: Client, id: String) -> Content {
    let Some(p) = project(c, &id) else {
        return missing();
    };
    let remaining = c.data.with_untracked(|s| s.invites_left);
    content(
        format!("Invite to {}", p.name),
        form(
            c,
            "Send invitation",
            view! {
                <label>"Email address"<input type="email" name="email" required /></label>
                <p>
                    <small>{format!("{remaining} new-account invitations available.")}</small>
                </p>
            },
            move |f| {
                let path = format!("/projects/{id}/invitations");
                async move {
                    let _: Invitation = api::send(
                        "POST",
                        &path,
                        &EmailInput {
                            email: f.get("email"),
                        },
                    )
                    .await?;
                    c.notify("Invitation requested.");
                    Ok(())
                }
            },
        ),
    )
}
pub fn invitations(c: Client, id: String) -> Content {
    let pending = RwSignal::new(None::<Vec<Invitation>>);
    spawn_local(async move {
        match api::get::<Invitations>("/invitations").await {
            Ok(result) => {
                pending.try_set(Some(
                    result
                        .items
                        .into_iter()
                        .filter(|item| item.project_id == id)
                        .collect(),
                ));
            }
            Err(e) => {
                if !pending.is_disposed() {
                    c.fail(e)
                }
            }
        }
    });
    content("Sent invitations", move || {
        let Some(items) = pending.get() else {
            return "Loading invitations…".into_any();
        };
        if items.is_empty() {
            return "No pending invitations.".into_any();
        }
        items
            .into_iter()
            .map(|item| {
                view! {
                    <div class="history">
                        <span>{item.email.clone()}</span>
                        {delete(
                            c,
                            "Revoke",
                            format!("Revoke the invitation for {}?", item.email),
                            format!("/invitations/{}", item.id),
                            None,
                        )}
                    </div>
                }
            })
            .collect_view()
            .into_any()
    })
}
