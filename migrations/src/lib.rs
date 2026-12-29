use sea_orm_migration::prelude::*;
pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(Foundation),
            Box::new(JournalPages),
            Box::new(JournalPreviews),
        ]
    }
}

struct JournalPreviews;
impl MigrationName for JournalPreviews {
    fn name(&self) -> &str {
        "m20261230_000003_journal_previews"
    }
}
#[async_trait::async_trait]
impl MigrationTrait for JournalPreviews {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!("journal_previews.sql"))
            .await?;
        Ok(())
    }
    async fn down(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection().execute_unprepared(
            "ALTER TABLE entries DROP COLUMN journal_preview; DROP FUNCTION journal_text(jsonb);"
        ).await?;
        Ok(())
    }
}

struct JournalPages;
impl MigrationName for JournalPages {
    fn name(&self) -> &str {
        "m20261230_000002_journal_pages"
    }
}
#[async_trait::async_trait]
impl MigrationTrait for JournalPages {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!("journal.sql"))
            .await?;
        Ok(())
    }
    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration("Reverting the journal schema would discard rich pages and private history. Restore a backup instead.".into()))
    }
}

struct Foundation;
impl MigrationName for Foundation {
    fn name(&self) -> &str {
        "m20261230_000001_foundation"
    }
}
#[async_trait::async_trait]
impl MigrationTrait for Foundation {
    async fn up(&self, m: &SchemaManager) -> Result<(), DbErr> {
        m.get_connection()
            .execute_unprepared(include_str!("foundation.sql"))
            .await?;
        Ok(())
    }
    async fn down(&self, _: &SchemaManager) -> Result<(), DbErr> {
        Err(DbErr::Migration("The foundation contains user data. Roll back the application or restore to a separate database.".into()))
    }
}
