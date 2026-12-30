-- Keep body as the backward-readable Markdown projection. The document is
-- populated by the converter, including for legacy writes during rollout.
ALTER TABLE entries
    ADD COLUMN document jsonb,
    ADD COLUMN original_markdown text,
    ADD COLUMN favorite boolean NOT NULL DEFAULT false,
    ADD COLUMN locked boolean NOT NULL DEFAULT false,
    ADD COLUMN deleted_at timestamptz,
    ADD UNIQUE (user_id,id),
    DROP CONSTRAINT entries_body_check,
    ADD CHECK (CASE WHEN document IS NULL THEN length(body) BETWEEN 1 AND 100000
                    ELSE jsonb_typeof(document)='object' END);
CREATE INDEX journal_timeline ON entries (user_id,created_at DESC,id DESC) WHERE deleted_at IS NULL;
CREATE INDEX journal_deleted ON entries (deleted_at) WHERE deleted_at IS NOT NULL;
CREATE INDEX journal_tag_search ON entries USING gin(tags);

CREATE TABLE journal_revisions (
    id uuid PRIMARY KEY, user_id uuid NOT NULL, entry_id uuid NOT NULL,
    document jsonb NOT NULL, tags text[] NOT NULL, version bigint NOT NULL,
    favorite boolean NOT NULL, locked boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE(user_id,id), UNIQUE(entry_id,version),
    FOREIGN KEY (user_id,entry_id) REFERENCES entries(user_id,id) ON DELETE CASCADE
);
CREATE INDEX journal_revision_timeline ON journal_revisions (user_id,entry_id,id DESC);
CREATE INDEX journal_revision_expiry ON journal_revisions (created_at);

CREATE TABLE journal_templates (
    id uuid PRIMARY KEY, user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    name text NOT NULL CHECK(length(btrim(name)) BETWEEN 1 AND 150),
    document jsonb NOT NULL, tags text[] NOT NULL DEFAULT '{}',
    version bigint NOT NULL DEFAULT 1, updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE(user_id,id)
);
CREATE TRIGGER invalidate AFTER INSERT OR UPDATE OR DELETE ON journal_templates
    FOR EACH ROW EXECUTE FUNCTION notify_changes();

CREATE TABLE journal_links (
    user_id uuid NOT NULL, source_id uuid NOT NULL, target_id uuid NOT NULL,
    PRIMARY KEY (user_id,source_id,target_id),
    FOREIGN KEY (user_id,source_id) REFERENCES entries(user_id,id) ON DELETE CASCADE,
    FOREIGN KEY (user_id,target_id) REFERENCES entries(user_id,id) ON DELETE CASCADE
);
CREATE INDEX journal_backlinks ON journal_links (user_id,target_id);

CREATE TABLE journal_assets (
    id uuid PRIMARY KEY, user_id uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    object_key text NOT NULL UNIQUE CHECK (object_key LIKE 'journal/%'),
    width integer NOT NULL CHECK(width>0), height integer NOT NULL CHECK(height>0),
    created_at timestamptz NOT NULL DEFAULT now(),
    orphaned_at timestamptz DEFAULT now(),
    UNIQUE(user_id,id)
);
CREATE INDEX journal_pending_assets ON journal_assets (orphaned_at) WHERE orphaned_at IS NOT NULL;

-- A reference always belongs to the same owner as its source and its asset.
-- Preserve the underlying object through copies, revisions and soft deletion.
CREATE TABLE journal_asset_refs (
    user_id uuid NOT NULL, asset_id uuid NOT NULL,
    entry_id uuid, revision_id uuid, template_id uuid,
    CHECK (num_nonnulls(entry_id,revision_id,template_id)=1),
    UNIQUE NULLS NOT DISTINCT (user_id,asset_id,entry_id,revision_id,template_id),
    FOREIGN KEY (user_id,asset_id) REFERENCES journal_assets(user_id,id) ON DELETE CASCADE,
    FOREIGN KEY (user_id,entry_id) REFERENCES entries(user_id,id) ON DELETE CASCADE,
    FOREIGN KEY (user_id,revision_id) REFERENCES journal_revisions(user_id,id) ON DELETE CASCADE,
    FOREIGN KEY (user_id,template_id) REFERENCES journal_templates(user_id,id) ON DELETE CASCADE
);
CREATE INDEX journal_asset_page ON journal_asset_refs (entry_id);
CREATE INDEX journal_asset_revision ON journal_asset_refs (revision_id);
CREATE INDEX journal_asset_template ON journal_asset_refs (template_id);

-- Index images in the same transaction that writes the document. This also
-- covers revision restores, new templates, and backfilled documents.
CREATE FUNCTION journal_index_assets() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    page uuid; revision uuid; template uuid; item uuid;
BEGIN
    IF TG_TABLE_NAME='entries' THEN page:=NEW.id;
    ELSIF TG_TABLE_NAME='journal_templates' THEN template:=NEW.id;
    ELSE revision:=NEW.id; END IF;
    DELETE FROM journal_asset_refs WHERE user_id=NEW.user_id AND
        (entry_id=page OR revision_id=revision OR template_id=template);
    FOR item IN
        SELECT DISTINCT (v #>> '{}')::uuid FROM (
            SELECT NEW.document->'cover_id' AS v
            UNION ALL SELECT jsonb_path_query(NEW.document,'$.**.asset_id')
        ) images WHERE jsonb_typeof(v)='string' ORDER BY 1
    LOOP
        UPDATE journal_assets SET orphaned_at=NULL WHERE id=item AND user_id=NEW.user_id;
        INSERT INTO journal_asset_refs(user_id,asset_id,entry_id,revision_id,template_id)
        VALUES(NEW.user_id,item,page,revision,template);
    END LOOP;
    RETURN NULL;
END $$;
CREATE TRIGGER index_assets AFTER INSERT OR UPDATE OF document ON entries
    FOR EACH ROW EXECUTE FUNCTION journal_index_assets();
CREATE TRIGGER index_assets AFTER INSERT OR UPDATE OF document ON journal_templates
    FOR EACH ROW EXECUTE FUNCTION journal_index_assets();
CREATE TRIGGER index_assets AFTER INSERT ON journal_revisions
    FOR EACH ROW EXECUTE FUNCTION journal_index_assets();

CREATE FUNCTION journal_detach_asset() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    UPDATE journal_assets SET orphaned_at=now()
    WHERE user_id=OLD.user_id AND id=OLD.asset_id AND NOT EXISTS (
        SELECT FROM journal_asset_refs WHERE user_id=OLD.user_id AND asset_id=OLD.asset_id
    );
    RETURN NULL;
END $$;
CREATE TRIGGER detach_asset AFTER DELETE ON journal_asset_refs
    FOR EACH ROW EXECUTE FUNCTION journal_detach_asset();

-- Only the durable storage cleanup worker sees the internal object key.
CREATE FUNCTION journal_remove_asset() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO outbox(id,recipient,template,payload)
    VALUES(gen_random_uuid(),'','delete_journal_asset',jsonb_build_object('key',OLD.object_key));
    RETURN NULL;
END $$;
CREATE TRIGGER remove_asset AFTER DELETE ON journal_assets
    FOR EACH ROW EXECUTE FUNCTION journal_remove_asset();
