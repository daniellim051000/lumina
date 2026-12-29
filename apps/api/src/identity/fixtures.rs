use super::*;
pub async fn seed(ctx: &AppContext) -> loco_rs::Result<()> {
    if !matches!(
        ctx.environment,
        loco_rs::environment::Environment::Development | loco_rs::environment::Environment::Test
    ) {
        return Err(loco_rs::Error::Message(
            "Demo fixtures require a local environment.".into(),
        ));
    }
    populate(ctx)
        .await
        .map_err(|_| loco_rs::Error::Message("Could not seed demo account.".into()))
}

async fn populate(ctx: &AppContext) -> ApiResult<()> {
    let mut tx = pool(ctx).begin().await?;
    let id = new_id();
    let inserted = sqlx::query(
        "INSERT INTO users(id,email,password_hash,name,timezone,verified_at,onboarded)
             VALUES($1,'demo@lumina.test',$2,'Alex Morgan','Asia/Kuala_Lumpur',now(),true)
             ON CONFLICT(email) DO NOTHING",
    )
    .bind(id)
    .bind(auth::hash("LuminaDemo!42".into()).await?)
    .execute(&mut *tx)
    .await?;
    if inserted.rows_affected() == 0 {
        return Ok(());
    }
    let studio = new_id();
    let garden = new_id();
    for (p, name, color) in [
        (studio, "Field Notes", "#007D73"),
        (garden, "Community garden", "#98651F"),
    ] {
        sqlx::query("INSERT INTO projects(id,owner_id,name,color) VALUES($1,$2,$3,$4)")
            .bind(p)
            .bind(id)
            .bind(name)
            .bind(color)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO project_members VALUES ($1,$2)")
            .bind(p)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let mut first = None;
    for (title, notes, label, p, priority, days, done) in [
        (
            "Edit the first three field recordings",
            "Trim the pauses and keep the street sounds between interviews.",
            "Studio",
            Some(studio),
            1,
            0,
            false,
        ),
        (
            "Sketch a watering plan for the herb beds",
            "Mark the shady beds before Saturday’s volunteer shift.",
            "Outdoors",
            Some(garden),
            2,
            0,
            false,
        ),
        (
            "Pick up the repaired bicycle",
            "Bring the claim ticket from the kitchen drawer.",
            "Errands",
            None,
            3,
            0,
            false,
        ),
        (
            "Send Maya the interview questions",
            "Ask about the morning market and the stall she inherited.",
            "Writing",
            Some(studio),
            2,
            0,
            true,
        ),
        (
            "Choose photographs for the listening guide",
            "Select one portrait and one market scene.",
            "Design",
            Some(studio),
            3,
            2,
            false,
        ),
        (
            "Collect basil seedlings from the nursery",
            "Six plants for the raised bed by the gate.",
            "Garden",
            Some(garden),
            4,
            4,
            false,
        ),
    ] {
        let task = new_id();
        first.get_or_insert(task);
        sqlx::query(
            "INSERT INTO tasks(id,created_by,project_id,title,notes,labels,priority,
                               due_on,scheduled_on,completed,completed_at)
             SELECT $1,$2,$3,$4,$5,ARRAY[$6::text],$7,day,day,$9,CASE WHEN $9 THEN now() END
             FROM (SELECT (now() AT TIME ZONE 'Asia/Kuala_Lumpur')::date+$8::int AS day) d",
        )
        .bind(task)
        .bind(id)
        .bind(p)
        .bind(title)
        .bind(notes)
        .bind(label)
        .bind(priority)
        .bind(days)
        .bind(done)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO entries(id,user_id,body,tags) VALUES($1,$2,$3,ARRAY['field-notes'])",
    )
    .bind(new_id())
    .bind(id)
    .bind("The best interview happened after I put the recorder down. Tomorrow I want to leave more room for those conversations.")
    .execute(&mut *tx)
    .await?;
    for days in [1, 2, 4] {
        sqlx::query(
            "INSERT INTO focus_sessions(id,user_id,task_id,kind,status,duration_seconds,
                                        remaining_seconds,started_at,completed_at)
             VALUES($1,$2,$3,'work','completed',1500,0,
                    now()-make_interval(days=>$4)-interval '25 minutes',
                    now()-make_interval(days=>$4))",
        )
        .bind(new_id())
        .bind(id)
        .bind(first)
        .bind(days)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO moods VALUES($1,(now() AT TIME ZONE 'Asia/Kuala_Lumpur')::date-$2::int,$3)",
        )
        .bind(id)
        .bind(days)
        .bind(9-days)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
