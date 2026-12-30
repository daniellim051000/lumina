use super::*;

const ORIGINAL_REFLECTION: &str = "The best interview happened after I put the recorder down. Tomorrow I want to leave more room for those conversations.";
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
        // Upgrade only the previous, untouched demo library. Don't add samples
        // to a real journal or recreate examples a tester chose to remove.
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM users u WHERE u.email='demo@lumina.test'
             AND (SELECT count(*) FROM entries e WHERE e.user_id=u.id)=1
             AND EXISTS (SELECT FROM entries e WHERE e.user_id=u.id AND e.body=$1
                         AND e.version=1 AND e.deleted_at IS NULL)
             AND NOT EXISTS (SELECT FROM audit_log WHERE actor_id=u.id AND action='demo.journal')
             FOR UPDATE",
        )
        .bind(ORIGINAL_REFLECTION)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(user) = existing {
            journal_examples(&mut tx, user).await?;
        }
        // Only extend an account we seeded ourselves. Serialize repeated
        // seeds and never replace tasks a tester edited or removed.
        let demo: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM users u WHERE email='demo@lumina.test'
             AND EXISTS (SELECT FROM audit_log WHERE actor_id=u.id AND action='demo.journal')
             FOR UPDATE",
        )
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(user) = demo {
            task_examples(&mut tx, user).await?;
        }
        tx.commit().await?;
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
    sqlx::query("INSERT INTO entries(id,user_id,body,tags) VALUES($1,$2,$3,ARRAY['field-notes'])")
        .bind(new_id())
        .bind(id)
        .bind(ORIGINAL_REFLECTION)
        .execute(&mut *tx)
        .await?;
    journal_examples(&mut tx, id).await?;
    task_examples(&mut tx, id).await?;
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

async fn task_examples(db: &mut PgConnection, user: Uuid) -> ApiResult<()> {
    if sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM audit_log WHERE actor_id=$1 AND action='demo.tasks')",
    )
    .bind(user)
    .fetch_one(&mut *db)
    .await?
    {
        return Ok(());
    }
    let outline = new_id();
    sqlx::query(
        "WITH local_day AS (SELECT (now() AT TIME ZONE timezone)::date AS today FROM users WHERE id=$1)
         INSERT INTO tasks(id,created_by,title,labels,priority,scheduled_on,due_on,in_progress)
         SELECT $2::uuid,$1,'Outline the next audio walk',ARRAY['Writing'],2,today,today+2,true FROM local_day
         UNION ALL
         SELECT $3::uuid,$1,'Return the borrowed microphone',ARRAY['Errands'],3,NULL,today-1,false FROM local_day
         UNION ALL
         SELECT $4::uuid,$1,'Find a quieter route to the market',ARRAY['Outdoors'],0,NULL,NULL,false",
    )
    .bind(user)
    .bind(outline)
    .bind(new_id())
    .bind(new_id())
    .execute(&mut *db)
    .await?;
    audit(db, Some(user), "demo.tasks", outline).await
}

async fn journal_examples(db: &mut PgConnection, user: Uuid) -> ApiResult<()> {
    use lumina_domain::journal::{from_markdown, to_markdown, validate};
    let garden = new_id();
    let walk = new_id();
    let tape = new_id();
    let morning = new_id();
    let examples = [
        (
            garden,
            5,
            "🌱",
            "The garden after rain",
            vec!["outdoors"],
            "The basil near the gate has doubled in size. I thought the shady corner would need the most attention, but it’s the only bed that stayed damp.\n\n## For Saturday\n\n- [x] Mark the shady beds\n- [ ] Bring six seedlings and a ball of twine",
        ),
        (
            walk,
            2,
            "☕",
            "Saturday at the market",
            vec!["field-notes", "people"],
            "Maya keeps her father’s blue enamel cup on the top shelf. Every morning she takes it down before she lifts the shutter.\n\n> I still make his coffee first. It’s how I know the day has started.\n\nLeave the sound of the teaspoon in the edit.",
        ),
        (
            tape,
            1,
            "🎙️",
            "Listening log",
            vec!["recordings"],
            "Three sounds to listen for when I put on headphones tomorrow.\n\n| Time | Recording |\n| --- | --- |\n| 06:18 | The first ferry |\n| 06:34 | Cups in the coffee stall |\n| 07:02 | Shutters rolling up |",
        ),
        (
            morning,
            0,
            "🌊",
            "Before the market opens",
            vec!["morning", "field-notes"],
            "I took the first ferry across the strait. For a few minutes the only sounds were the engine and a pair of swallows following the boat. I left my headphones in my bag.\n\n## What I want to remember\n\n**The small sounds tell the story.** I keep coming back to that blue cup and the way Maya paused before she answered.\n\n## Next time\n\n- [x] Listen to the crossing again\n- [ ] Ask Maya about the first morning she opened the stall alone",
        ),
    ];
    for (id, days, emoji, title, tags, source) in examples {
        let mut doc = from_markdown(source);
        doc.title = title.into();
        doc.icon = Some(emoji.into());
        if id == morning {
            doc.blocks.insert(
                3,
                JournalBlock {
                    id: new_id().to_string(),
                    kind: "callout".into(),
                    icon: Some("💡".into()),
                    color: Some("amber".into()),
                    content: vec![
                        JournalSpan::plain("Listen alongside "),
                        JournalSpan {
                            text: "Saturday at the market".into(),
                            page_id: Some(walk.to_string()),
                            ..Default::default()
                        },
                        JournalSpan::plain(" and the "),
                        JournalSpan {
                            text: "Listening log".into(),
                            page_id: Some(tape.to_string()),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        let refs = validate(&doc).map_err(invalid)?;
        sqlx::query(
            "INSERT INTO entries(id,user_id,document,body,tags,favorite,created_at,updated_at)
            VALUES ($1,$2,$3,$4,$5,$6,now()-make_interval(days=>$7),now()-make_interval(days=>$7))",
        )
        .bind(id)
        .bind(user)
        .bind(DbJson(&doc))
        .bind(to_markdown(&doc))
        .bind(tags)
        .bind(id == morning)
        .bind(days)
        .execute(&mut *db)
        .await?;
        for link in refs.links {
            sqlx::query("INSERT INTO journal_links(user_id,source_id,target_id) VALUES ($1,$2,$3)")
                .bind(user)
                .bind(id)
                .bind(link)
                .execute(&mut *db)
                .await?;
        }
    }
    audit(db, Some(user), "demo.journal", morning).await
}
